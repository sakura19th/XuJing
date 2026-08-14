//! 模型对照台：复用各域 Agent 的 system + DB 上下文，不跑 Tool Loop。

use crate::config::AgentConfig;
use crate::narrative::{render_system_prompt, BODY_STYLE_NEAR_NUDGE};
use rusqlite::Connection;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use thiserror::Error;
use xujing_context::{AssembleRequest, ContextAssembler, SqlTemplateAssembler};
use xujing_core::{
    ensure_global_dir, global_dir, load_config, INSTRUCTION_BYTE_LIMIT,
};

/// 对照台支持的域 Agent（不含 free）。
pub const COMPARE_AGENT_IDS: &[&str] = &[
    "body",
    "polish",
    "drive",
    "outline",
    "worldbuild",
    "character",
    "shuangdian",
    "maintain",
    "editor",
    "narrative",
];

#[derive(Debug, Clone, Serialize)]
pub struct CompareModeMeta {
    pub id: &'static str,
    pub label: &'static str,
    /// body / polish：必须有章号。
    pub needs_chapter: bool,
    /// 其它域：章号可选（有则注入 AssembleRequest）。
    pub chapter_optional: bool,
    /// 非 body/polish：任务说明必填。
    pub needs_task: bool,
}

/// 供 Web profiles API 列出的模式（含 free）。
pub fn compare_mode_catalog() -> Vec<CompareModeMeta> {
    let mut modes: Vec<CompareModeMeta> = COMPARE_AGENT_IDS
        .iter()
        .map(|id| mode_meta(id).expect("whitelist"))
        .collect();
    modes.push(CompareModeMeta {
        id: "free",
        label: "自由提示词",
        needs_chapter: false,
        chapter_optional: false,
        needs_task: true,
    });
    modes
}

fn mode_meta(agent_id: &str) -> Option<CompareModeMeta> {
    let (label, needs_chapter, chapter_optional, needs_task) = match agent_id {
        "body" => ("正文 Body", true, false, false),
        "polish" => ("润色 Polish", true, false, false),
        "drive" => ("Drive 闭环", true, false, false),
        "outline" => ("大纲 Outline", false, true, true),
        "worldbuild" => ("世界建设", false, true, true),
        "character" => ("人物 Character", false, true, true),
        "shuangdian" => ("爽点", false, true, true),
        "maintain" => ("维护 Maintain", false, true, true),
        "editor" => ("审定 Editor", false, true, true),
        "narrative" => ("叙事主线程", false, true, true),
        _ => return None,
    };
    Some(CompareModeMeta {
        id: match agent_id {
            "body" => "body",
            "polish" => "polish",
            "drive" => "drive",
            "outline" => "outline",
            "worldbuild" => "worldbuild",
            "character" => "character",
            "shuangdian" => "shuangdian",
            "maintain" => "maintain",
            "editor" => "editor",
            "narrative" => "narrative",
            _ => return None,
        },
        label,
        needs_chapter,
        chapter_optional,
        needs_task,
    })
}

pub fn is_compare_agent(agent_id: &str) -> bool {
    COMPARE_AGENT_IDS.contains(&agent_id)
}

#[derive(Debug, Error)]
pub enum AgentCompareError {
    #[error("{0}")]
    Message(String),
}

#[derive(Debug, Clone)]
pub struct AgentComparePrompt {
    pub agent_id: String,
    pub system: String,
    pub user: String,
    pub chapter_no: Option<u32>,
}

/// 加载项目指令（全局 AGENTS + PROJECT/WORLD/NARRATIVE），与 CLI 一致。
pub fn load_project_instructions(project_root: &Path) -> String {
    let _ = ensure_global_dir();
    let mut parts = Vec::new();
    let global = global_dir().join("AGENTS.md");
    if global.exists() {
        if let Ok(t) = std::fs::read_to_string(&global) {
            parts.push(format!("## 全局指令\n{t}"));
        }
    }
    for (label, file) in [
        ("项目设定", "PROJECT.md"),
        ("世界观", "WORLD.md"),
        ("叙事约束", "NARRATIVE.md"),
    ] {
        let p = project_root.join(file);
        if p.exists() {
            if let Ok(t) = std::fs::read_to_string(&p) {
                parts.push(format!("## {label}\n{t}"));
            }
        }
    }
    let mut combined = parts.join("\n\n");
    if combined.len() > INSTRUCTION_BYTE_LIMIT {
        // truncate 在非 UTF-8 字符边界会 panic；回退到最近的边界。
        let mut end = INSTRUCTION_BYTE_LIMIT;
        while end > 0 && !combined.is_char_boundary(end) {
            end -= 1;
        }
        combined.truncate(end);
        combined.push_str("\n\n…（指令已截断至 32KiB）");
    }
    combined
}

fn agent_config_candidates(project_root: &Path, agent_id: &str) -> Vec<PathBuf> {
    let file = format!("{agent_id}_agent.json");
    let repo_cfg = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("config")
        .join(&file);
    vec![project_root.join("config").join(&file), repo_cfg]
}

fn templates_dir() -> Option<PathBuf> {
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("templates");
    if from_manifest.is_dir() {
        return Some(from_manifest);
    }
    std::env::current_dir()
        .ok()
        .map(|c| c.join("templates"))
        .filter(|p| p.is_dir())
}

fn compare_mode_override(agent_id: &str, chapter_no: Option<u32>) -> String {
    let chap = chapter_no
        .map(|n| format!("第{n}章"))
        .unwrap_or_else(|| "当前任务".into());
    match agent_id {
        "body" => format!(
            "【模型对照模式】\n\
             本轮为多模型横评生成，**无工具**、**不拟写入**、**不审计**。\n\
             请严格按上文 body 上下文写{chap}。\n\
             情节可发挥；细纲规则数值/专名/因果须原值，未写明处禁止自造。\n\
             输出格式：短名 title 一行，单独一行 ---，然后正文。\n\
             不要输出【技法】【审计】【本轮拟写入】【修改】等块；不要解释、不要元评论。"
        ),
        "polish" => format!(
            "【模型对照模式】\n\
             本轮为多模型横评润色，**无工具**、**不拟写入**、**不审计**。\n\
             请按上文 polish 上下文润色{chap}已有正文。\n\
             输出格式：短名 title 一行，单独一行 ---，然后润色后全文。\n\
             不要输出【技法】【审计】【本轮拟写入】【修改】等块；不要解释。"
        ),
        "drive" => format!(
            "【模型对照模式】\n\
             本轮为多模型横评 Drive，**无工具**、**不拟写入**、**不审计**。\n\
             请为{chap}输出细纲稿（【细纲】…【细纲结束】）或按任务说明输出。\n\
             新规则写清数值或标未知；转折写前置因；ending_hook 具体对象；禁止编造数值。\n\
             不要输出【本轮拟写入】；不要解释。"
        ),
        "outline" => "【模型对照模式】\n本轮为多模型横评，**无工具**、**不拟写入**、**不审计**。\n请按大纲域惯例输出纲领草案（总纲/卷纲/章纲相关），直接写可读文本。\n不要输出【本轮拟写入】【审计】；不要工具调用；不要解释。".into(),
        "worldbuild" => "【模型对照模式】\n本轮为多模型横评，**无工具**、**不拟写入**、**不审计**。\n请按世界建设域惯例输出设定草案正文。\n不要输出【本轮拟写入】【审计】；不要工具调用；不要解释。".into(),
        "character" => "【模型对照模式】\n本轮为多模型横评，**无工具**、**不拟写入**、**不审计**。\n请输出人物卡/关系草案正文。\n不要输出【本轮拟写入】【审计】；不要工具调用；不要解释。".into(),
        "shuangdian" => "【模型对照模式】\n本轮为多模型横评，**无工具**、**不拟写入**、**不审计**。\n请输出爽点节点草案正文。\n不要输出【本轮拟写入】【审计】；不要工具调用；不要解释。".into(),
        "maintain" => "【模型对照模式】\n本轮为多模型横评，**无工具**、**不拟写入**、**不审计**。\n请根据上下文给出维护诊断与修复建议草案（文本即可）。\n不要输出【本轮拟写入】【审计】；不要工具调用；不要解释。".into(),
        "editor" => "【模型对照模式】\n本轮为多模型横评，**无工具**、**不拟写入**、**不审计**。\n请给出审定意见或统一修订草案（文本即可）。\n不要输出【本轮拟写入】【审计】；不要工具调用；不要解释。".into(),
        "narrative" => "【模型对照模式】\n本轮为多模型横评，**无工具**、**不拟写入**、**不审计**。\n请按叙事主线程角色直接回答任务，输出可读正文。\n不要输出【本轮拟写入】【审计】；不要工具调用；不要解释。".into(),
        _ => "【模型对照模式】\n本轮为多模型横评，**无工具**、**不拟写入**、**不审计**。\n直接输出可读结果；不要拟写入块与工具调用。".into(),
    }
}

fn render_body_user(chapter_no: u32, extra: &str) -> String {
    let base = templates_dir().and_then(|dir| {
        xujing_templates::TemplateEngine::from_dir(&dir)
            .ok()
            .and_then(|eng| {
                eng.render(
                    "model_compare_body_user.jinja",
                    &serde_json::json!({
                        "chapter_no": chapter_no,
                        "extra": extra,
                    }),
                )
                .ok()
            })
    });
    base.unwrap_or_else(|| {
        let mut s = format!(
            "请写第{chapter_no}章正文。正文主导：情节方向可发挥；细纲规则数值/专名/因果须原值，未写明处禁止自造。\n\
             输出：短名 title 一行，---，然后正文。不要工具、拟写入或审计。"
        );
        if !extra.trim().is_empty() {
            s.push_str("\n\n补充要求：\n");
            s.push_str(extra.trim());
        }
        s
    })
}

fn render_agent_user(agent_id: &str, chapter_no: Option<u32>, task: &str) -> String {
    let base = templates_dir().and_then(|dir| {
        xujing_templates::TemplateEngine::from_dir(&dir)
            .ok()
            .and_then(|eng| {
                eng.render(
                    "model_compare_agent_user.jinja",
                    &serde_json::json!({
                        "agent_id": agent_id,
                        "chapter_no": chapter_no,
                        "task": task,
                    }),
                )
                .ok()
            })
    });
    base.unwrap_or_else(|| {
        let mut s = format!("【对照任务 · {agent_id}】\n");
        if let Some(n) = chapter_no {
            s.push_str(&format!("关联章号：第{n}章\n"));
        }
        s.push_str("请按上文 system 与上下文完成下列任务；无工具、不拟写入、不审计。\n\n");
        s.push_str(task.trim());
        s
    })
}

/// 组装域 Agent 等价 system + 对照 user（不写 writing_state、不跑 Agent）。
pub async fn build_agent_compare_prompt(
    conn: Arc<Mutex<Connection>>,
    project_root: &Path,
    project_id: &str,
    agent_id: &str,
    chapter_no: Option<u32>,
    task: Option<&str>,
) -> Result<AgentComparePrompt, AgentCompareError> {
    let agent_id = agent_id.trim();
    if !is_compare_agent(agent_id) {
        return Err(AgentCompareError::Message(format!(
            "不支持的对照模式「{agent_id}」"
        )));
    }
    let meta = mode_meta(agent_id).expect("whitelist");
    let task = task.unwrap_or("").trim();

    let chapter_no = if meta.needs_chapter {
        let n = chapter_no.unwrap_or(0);
        if n == 0 {
            return Err(AgentCompareError::Message(format!(
                "模式「{agent_id}」须指定章号（≥1）"
            )));
        }
        Some(n)
    } else {
        chapter_no.filter(|n| *n >= 1)
    };

    if meta.needs_task && task.is_empty() {
        return Err(AgentCompareError::Message(format!(
            "模式「{agent_id}」须填写本轮任务说明"
        )));
    }

    let cfg = load_config(project_root).map_err(|e| AgentCompareError::Message(e.to_string()))?;
    let mut agent_cfg = AgentConfig::load_first(&agent_config_candidates(project_root, agent_id));
    agent_cfg.agent_id = agent_id.into();
    agent_cfg.tools.clear();

    let assemble_req = AssembleRequest {
        project_instructions: load_project_instructions(project_root),
        project_id: project_id.to_string(),
        window_tokens: cfg.context.window_tokens,
        budget_ratio: cfg.context.budget_ratio,
        prev_chapters: cfg.writing.clamped_prev_chapters(),
        inject_full_world_delta: cfg.writing.inject_full_world_delta,
        agent_id: agent_id.into(),
        chapter_no: chapter_no.map(i64::from),
        outline_near: false,
    };

    let assembler = SqlTemplateAssembler::new(conn);
    let ctx = assembler
        .assemble(assemble_req)
        .await
        .map_err(|e| AgentCompareError::Message(e.to_string()))?;

    let mut system = render_system_prompt(&ctx, &agent_cfg, Some(project_root));
    // polish 保留完整抗AI兜底；body/drive 生成侧只注入「按参考写、抗AI由审计把关」的写作提示。
    if agent_id == "polish" {
        let iron = xujing_templates::render_deai_iron_nudge(Some(project_root));
        if !iron.trim().is_empty() {
            system.push_str("\n\n");
            system.push_str(&iron);
        }
    } else if agent_id == "body" || agent_id == "drive" {
        system.push_str("\n\n");
        system.push_str(BODY_STYLE_NEAR_NUDGE);
    }
    system.push_str("\n\n");
    system.push_str(&compare_mode_override(agent_id, chapter_no));

    let user = if agent_id == "body" {
        render_body_user(chapter_no.unwrap_or(1), task)
    } else {
        render_agent_user(agent_id, chapter_no, task)
    };

    Ok(AgentComparePrompt {
        agent_id: agent_id.into(),
        system,
        user,
        chapter_no,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use xujing_db::migrate;

    fn temp_project() -> (tempfile::TempDir, String, Arc<Mutex<Connection>>) {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        let project_id = {
            let repo = xujing_db::ProjectRepo::new(&conn);
            repo.create_project("compare-test", ".").unwrap().id
        };
        (dir, project_id, Arc::new(Mutex::new(conn)))
    }

    #[tokio::test]
    async fn outline_compare_builds_system() {
        let (dir, project_id, conn) = temp_project();
        let built = build_agent_compare_prompt(
            conn,
            dir.path(),
            &project_id,
            "outline",
            None,
            Some("补写第1卷卷纲主冲突"),
        )
        .await
        .expect("outline");
        assert!(!built.system.is_empty());
        assert!(built.system.contains("模型对照模式"));
        assert!(built.user.contains("补写第1卷卷纲主冲突"));
        assert!(built.system.contains("无工具"));
    }

    #[tokio::test]
    async fn polish_requires_chapter() {
        let (dir, project_id, conn) = temp_project();
        let err = build_agent_compare_prompt(conn, dir.path(), &project_id, "polish", None, None)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("章号"));
    }

    #[tokio::test]
    async fn invalid_agent_rejected() {
        let (dir, project_id, conn) = temp_project();
        let err = build_agent_compare_prompt(
            conn,
            dir.path(),
            &project_id,
            "nope",
            Some(1),
            Some("x"),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("不支持"));
    }

    #[test]
    fn catalog_includes_free_and_body() {
        let modes = compare_mode_catalog();
        assert!(modes.iter().any(|m| m.id == "body" && m.needs_chapter));
        assert!(modes.iter().any(|m| m.id == "free" && m.needs_task));
        assert!(modes.iter().any(|m| m.id == "outline" && m.needs_task));
        assert_eq!(modes.len(), COMPARE_AGENT_IDS.len() + 1);
    }

    #[test]
    fn compare_user_outline_injects_novel_reader_block() {
        let user = render_agent_user("outline", None, "生成第一卷卷纲");
        assert!(user.contains("网文读者服务"), "outline 应注入网文读者服务块");
        assert!(user.contains("失得配平"), "outline 应含失得配平");
        assert!(user.contains("输出结构"), "outline 应含输出结构清单");
        assert!(user.contains("爽点布局"), "outline 应含爽点布局板块");
        assert!(user.contains("情绪弧"), "outline 应含每章情绪弧板块");
    }

    #[test]
    fn compare_user_maintain_omits_novel_reader_block() {
        let user = render_agent_user("maintain", None, "维护检查");
        assert!(
            !user.contains("网文读者服务"),
            "maintain 不应注入网文读者服务块"
        );
        assert!(
            !user.contains("失得配平"),
            "maintain 不应含失得配平"
        );
        assert!(user.contains("输出结构"), "maintain 仍应含输出结构清单");
    }
}
