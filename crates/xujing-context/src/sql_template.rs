//! 从 SQLite 装载世界状态并拼装上下文块。

use crate::{
    apply_token_budget_for, AssembleRequest, AssembledContext, ContextAssembler, ContextError,
};
use async_trait::async_trait;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use xujing_core::CraftExtractKind;
use xujing_db::{
    append_craft_sample, craft_body_for_agent, craft_brief, LoreEntry, ProjectRepo,
};
use xujing_templates::{render_reference_block, render_style_guidance_block, style_seed_from_premise};

pub struct SqlTemplateAssembler {
    conn: Arc<Mutex<Connection>>,
    /// 项目根（用于注入 reference/ 目录清单）；None 时跳过注入。
    project_root: Option<PathBuf>,
}

/// 从 premise 条目探测题材并加载文风种子（生成侧与审计侧共用）。
/// 命中题材关键词且种子文件存在才返回 Some。
pub fn premise_style_seed(
    repo: &ProjectRepo,
    project_id: &str,
    root: Option<&Path>,
) -> Option<String> {
    let lore = repo.list_lore_entries(project_id, Some("premise"), 5).ok()?;
    style_seed_from_lore(&lore, root)
}

/// 已持有 lore 列表时直接探测（避免重复查询）。
pub fn style_seed_from_lore(lore: &[LoreEntry], root: Option<&Path>) -> Option<String> {
    let premise_text = lore
        .iter()
        .find(|e| e.entry_type == "premise")
        .map(|e| format!("{} {}", e.title, e.content));
    premise_text
        .as_deref()
        .and_then(|t| style_seed_from_premise(root, t))
}

impl SqlTemplateAssembler {
    pub fn new(conn: Arc<Mutex<Connection>>) -> Self {
        Self::new_with_root(conn, None)
    }

    /// 带项目根：注入项目参考文档目录清单（reference/）。
    pub fn new_with_root(conn: Arc<Mutex<Connection>>, project_root: Option<PathBuf>) -> Self {
        Self { conn, project_root }
    }
}

#[async_trait]
impl ContextAssembler for SqlTemplateAssembler {
    fn name(&self) -> &str {
        "sql_template"
    }

    async fn assemble(&self, req: AssembleRequest) -> Result<AssembledContext, ContextError> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| ContextError::Message(format!("db lock: {e}")))?;
        let repo = ProjectRepo::new(&conn);
        let project_id = req.project_id.as_str();
        // body/drive / 对照台：按目标章截断世界状态，避免重写第N章时把 N 章及后续更新泄漏给 LLM。
        let target_chapter_no = req.chapter_no.or_else(|| {
            if req.agent_id == "body" || req.agent_id == "drive" {
                repo.ensure_writing_state(project_id)
                    .ok()
                    .map(|s| s.current_chapter_no)
            } else {
                None
            }
        });
        let as_of_before = match (req.agent_id.as_str(), target_chapter_no) {
            ("body" | "drive", Some(n)) if n >= 1 => Some(n),
            (_, Some(n)) if req.chapter_no.is_some() && n >= 1 => Some(n),
            _ => None,
        };

        let scenes = repo
            .list_scenes(project_id)
            .map_err(|e| ContextError::Message(e.to_string()))?;
        let scene_description = if scenes.is_empty() {
            "（无场景）".into()
        } else {
            scenes
                .iter()
                .map(|s| {
                    let mut line = format!("- {}：{}", s.name, s.description);
                    if !s.atmosphere.trim().is_empty() {
                        line.push_str(&format!("｜氛围:{}", s.atmosphere.trim()));
                    }
                    if !s.time.trim().is_empty() {
                        line.push_str(&format!("｜时间:{}", s.time.trim()));
                    }
                    line
                })
                .collect::<Vec<_>>()
                .join("\n")
        };

        let chars = repo
            .list_characters_with_state_before(project_id, as_of_before)
            .map_err(|e| ContextError::Message(e.to_string()))?;
        let characters_block = if chars.is_empty() {
            "（无角色）".into()
        } else {
            chars
                .iter()
                .map(|c| {
                    let state = if c.current_state.is_empty() {
                        "初始（本章前无状态记录；开场处境见「当前场景」）"
                    } else {
                        c.current_state.as_str()
                    };
                    let rt = if c.character.role_type.is_empty() {
                        c.character.role.as_str()
                    } else {
                        c.character.role_type.as_str()
                    };
                    format!(
                        "- {}（{}）\n  摘要：{}\n  状态：{}",
                        c.character.name,
                        rt,
                        c.character.summary_line(),
                        state
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        };

        let rels = repo
            .list_relationships_before(project_id, as_of_before)
            .map_err(|e| ContextError::Message(e.to_string()))?;
        let relationships_block = if rels.is_empty() {
            "（无关系）".into()
        } else {
            rels.iter()
                .map(|r| {
                    let label = if r.label.is_empty() {
                        format!("{}→{} · {}", r.from_character_id, r.to_character_id, r.relation_type)
                    } else {
                        r.label.clone()
                    };
                    format!(
                        "- {label}\n  {}: {}",
                        r.status,
                        if r.description.is_empty() {
                            "（无描述）"
                        } else {
                            r.description.as_str()
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        };

        let events = repo
            .list_recent_events_before(project_id, as_of_before, 12)
            .map_err(|e| ContextError::Message(e.to_string()))?;
        let events_block = if events.is_empty() {
            "（无近期事件）".into()
        } else {
            events
                .iter()
                .map(|e| {
                    let ts = if e.timestamp.is_empty() {
                        "—"
                    } else {
                        e.timestamp.as_str()
                    };
                    format!("- [{ts}] {}", e.description)
                })
                .collect::<Vec<_>>()
                .join("\n")
        };

        let crafts = repo
            .list_craft_snippets_for_agent(project_id, &req.agent_id, 8)
            .map_err(|e| ContextError::Message(e.to_string()))?;
        let crafts_block = if crafts.is_empty() {
            "（无技法）".into()
        } else {
            crafts
                .iter()
                .map(|c| {
                    format!(
                        "[{}] {} (v{} · {})：\n{}",
                        c.craft_type, c.title, c.version, c.source_path, c.content
                    )
                })
                .collect::<Vec<_>>()
                .join("\n\n")
        };

        let char_row = repo
            .latest_craft_row(CraftExtractKind::Character, project_id)
            .map_err(|e| ContextError::Message(e.to_string()))?;
        let character_bible = match &char_row {
            Some(r) => {
                let body = append_craft_sample(
                    &craft_body_for_agent(
                        &req.agent_id,
                        "character",
                        &r.prompt_block,
                        &r.profile_json,
                        &r.one_liner,
                    ),
                    &r.sample,
                    &r.sample_anchor,
                );
                if body.trim().is_empty() {
                    "（未注入：请 /extract run character 从参考小说提取人物塑造技法）".into()
                } else {
                    format!("【{}】\n{body}", r.title)
                }
            }
            None => "（未注入：请 /extract run character 从参考小说提取人物塑造技法）".into(),
        };

        let shuang_row = repo
            .latest_craft_row(CraftExtractKind::Shuangdian, project_id)
            .map_err(|e| ContextError::Message(e.to_string()))?;
        let shuangdian = match &shuang_row {
            Some(r) => {
                let body = append_craft_sample(
                    &craft_body_for_agent(
                        &req.agent_id,
                        "shuangdian",
                        &r.prompt_block,
                        &r.profile_json,
                        &r.one_liner,
                    ),
                    &r.sample,
                    &r.sample_anchor,
                );
                if body.trim().is_empty() {
                    "（未注入：请 /extract run shuangdian 提取爽点技法，或 /agent shuangdian 设计书内爽点）"
                        .into()
                } else {
                    format!("【{}】\n{body}", r.title)
                }
            }
            None => {
                "（未注入：请 /extract run shuangdian 提取爽点技法，或 /agent shuangdian 设计书内爽点）"
                    .into()
            }
        };

        let lore_block = if req.agent_id == "body" || req.agent_id == "drive" {
            let ref_ids = resolve_chapter_lore_ref_ids(&repo, project_id, target_chapter_no);
            let referenced: Vec<LoreEntry> = match &ref_ids {
                Some(ids) if !ids.is_empty() => {
                    let id_refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
                    repo.list_lore_entries_by_ids(project_id, &id_refs)
                        .map_err(|e| ContextError::Message(e.to_string()))?
                }
                _ => Vec::new(),
            };
            if referenced.is_empty() {
                // 首章（从零开书）无 lore_refs：注入关键设定全文，避免「无米下锅」；其余章仍只注标题清单收敛体积。
                let is_first = target_chapter_no == Some(1);
                let key = ["premise", "power_system", "conflict_seed"];
                if is_first {
                    let lore = repo
                        .list_lore_entries(project_id, None, 200)
                        .map_err(|e| ContextError::Message(e.to_string()))?;
                    if lore.iter().any(|e| key.contains(&e.entry_type.as_str())) {
                        let mut out = String::from(
                            "（首章注入关键设定全文；其余条目仅标题，详情请 db_query scope=lore）\n",
                        );
                        for e in lore.iter().filter(|e| key.contains(&e.entry_type.as_str())) {
                            out.push_str(&format!("[{}] {}\n{}\n", e.entry_type, e.title, e.content));
                        }
                        for e in lore
                            .iter()
                            .filter(|e| !key.contains(&e.entry_type.as_str()))
                        {
                            out.push_str(&format!("[{}] {}\n", e.entry_type, e.title));
                        }
                        out
                    } else {
                        let titles = repo
                            .list_lore_entry_titles(project_id, 200)
                            .map_err(|e| ContextError::Message(e.to_string()))?;
                        let mut out = String::from(
                            "（正文阶段仅注入条目标题清单；设定详情请 db_query scope=lore）\n",
                        );
                        if titles.is_empty() {
                            out.push_str("（无设定条目）\n");
                        } else {
                            for (_id, ty, title) in &titles {
                                out.push_str(&format!("[{ty}] {title}\n"));
                            }
                        }
                        out
                    }
                } else {
                    let titles = repo
                        .list_lore_entry_titles(project_id, 200)
                        .map_err(|e| ContextError::Message(e.to_string()))?;
                    let mut out = String::from(
                        "（正文阶段仅注入条目标题清单；设定详情请 db_query scope=lore）\n",
                    );
                    if titles.is_empty() {
                        out.push_str("（无设定条目）\n");
                    } else {
                        for (_id, ty, title) in &titles {
                            out.push_str(&format!("[{ty}] {title}\n"));
                        }
                    }
                    out
                }
            } else {
                referenced
                    .iter()
                    .map(|e| format!("[{}] {}\n{}\n", e.entry_type, e.title, e.content))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        } else {
            let lore = repo
                .list_lore_entries(project_id, None, 200)
                .map_err(|e| ContextError::Message(e.to_string()))?;
            if lore.is_empty() {
                "（无设定条目）".into()
            } else {
                lore.iter()
                    .map(|e| format!("[{}] {}\n{}\n", e.entry_type, e.title, e.content))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        };

        // 逆向蓝本不被动注入；用户要求参考蓝本时由 Agent 调 db_query scope=reverse。
        let reverse_block =
            "（不注入；参考蓝本请 db_query scope=reverse）".to_string();

        let wb_state = repo
            .get_worldbuild_state(project_id)
            .map_err(|e| ContextError::Message(e.to_string()))?;
        let worldbuild_block = match wb_state {
            Some(s) => format!("状态：{}；进度：{}", s.status, s.progress_json),
            None => "（无建设定状态）".into(),
        };

        let progress = repo
            .render_outline_progress_block(project_id)
            .map_err(|e| ContextError::Message(e.to_string()))?;
        // 正文生成近端模式：只注入 文档头+总纲+卷纲+当前章（含细纲），收敛大纲体积。
        let outline_block = if req.outline_near {
            let near = match target_chapter_no {
                Some(n) if n >= 1 => repo
                    .render_outline_full_block_near(project_id, &[n])
                    .map_err(|e| ContextError::Message(e.to_string()))?,
                _ => repo
                    .render_outline_full_block(project_id)
                    .map_err(|e| ContextError::Message(e.to_string()))?,
            };
            format!("{progress}\n---\n{near}")
        } else {
            let full = repo
                .render_outline_full_block(project_id)
                .map_err(|e| ContextError::Message(e.to_string()))?;
            format!("{progress}\n---\n{full}")
        };

        let style_row = repo
            .latest_craft_row(CraftExtractKind::WritingStyle, project_id)
            .map_err(|e| ContextError::Message(e.to_string()))?;
        let has_craft_style = style_row
            .as_ref()
            .map(|r| {
                !craft_brief(&r.prompt_block, &r.one_liner).trim().is_empty()
                    || xujing_db::profile_json_substantial(&r.profile_json)
            })
            .unwrap_or(false);
        let project_root = repo
            .get_project(project_id)
            .ok()
            .map(|p| p.root_path)
            .filter(|s| !s.trim().is_empty());
        let root_path = project_root.as_deref().map(Path::new);
        // 题材文风种子：从 premise 条目探测 genre 并加载种子（style_reference 之下、技法/默认之上）。
        let style_seed = premise_style_seed(&repo, project_id, root_path);
        let style_reference_block = render_style_guidance_block(
            root_path,
            has_craft_style,
            // polish 保留抗AI兜底，其余生成侧文风优先级为 参考 > 题材种子 > 技法
            req.agent_id == "polish",
            style_seed.as_deref(),
        );

        // optional_slots 四个槽一律简述，避免与专用槽在 character/shuangdian/body 线程重复塞完整 Profile。
        // body 生成侧 crafts / shuangdian 亦为 prompt_block 简述；完整 Profile 仅 body_audit 注入。
        let style_slot = match &style_row {
            Some(r) => {
                let brief = craft_brief(&r.prompt_block, &r.one_liner);
                if brief.trim().is_empty() {
                    "style_profile：默认中国网文（库内技法空，见文风参考块）".to_string()
                } else {
                    format!(
                        "style_profile：已注入（摘要·技法为辅，冲突听 style_reference）\n【{}】\n{brief}",
                        r.title
                    )
                }
            }
            None => "style_profile：默认中国网文（无库内技法，见文风参考块）".to_string(),
        };
        let shuang_slot = match &shuang_row {
            Some(r) => {
                let brief = craft_brief(&r.prompt_block, &r.one_liner);
                if brief.trim().is_empty() {
                    "shuangdian_plan：未注入".to_string()
                } else {
                    format!("shuangdian_plan：已注入（摘要）\n【{}】\n{brief}", r.title)
                }
            }
            None => "shuangdian_plan：未注入".to_string(),
        };
        let foreshadow_slot = "foreshadow_plan：未注入";
        let char_slot = match &char_row {
            Some(r) => {
                let brief = craft_brief(&r.prompt_block, &r.one_liner);
                if brief.trim().is_empty() {
                    "character_bible：未注入".to_string()
                } else {
                    format!("character_bible：已注入（摘要）\n【{}】\n{brief}", r.title)
                }
            }
            None => "character_bible：未注入".to_string(),
        };
        let optional_slots_block = format!(
            "{style_slot}\n{shuang_slot}\n{char_slot}\n{foreshadow_slot}\n（可选槽仅为 prompt 摘要；完整 Profile 只在对应 Agent 专用槽 / crafts_block 归属注入。）"
        );

        let writing_block = if req.agent_id == "polish" {
            repo.render_polish_writing_block(project_id)
                .map_err(|e| ContextError::Message(e.to_string()))?
        } else if let Some(ch) = req.chapter_no {
            repo.render_writing_progress_block_at(project_id, ch)
                .map_err(|e| ContextError::Message(e.to_string()))?
        } else {
            repo.render_writing_progress_block(project_id)
                .map_err(|e| ContextError::Message(e.to_string()))?
        };
        let mut current_chapter_block = if req.agent_id == "polish" {
            repo.render_polish_chapter_block(project_id)
                .map_err(|e| ContextError::Message(e.to_string()))?
        } else if let Some(ch) = req.chapter_no {
            repo.render_current_chapter_block_at(project_id, ch)
                .map_err(|e| ContextError::Message(e.to_string()))?
        } else {
            repo.render_current_chapter_block(project_id)
                .map_err(|e| ContextError::Message(e.to_string()))?
        };
        if req.agent_id == "drive"
            && (current_chapter_block.contains("未找到")
                || current_chapter_block.contains("无 active")
                || current_chapter_block.contains("尚无大纲"))
        {
            current_chapter_block = format!(
                "{current_chapter_block}\n（drive：允许无章纲开写——按用户 brief 与库状态直接出本章细纲/正文；采纳时自动建最小章纲 stub。）"
            );
        }
        let prev_n = req.prev_chapters.clamp(1, 50);
        let prev_chapters_block = if let Some(ch) = req.chapter_no {
            repo.render_prev_chapters_block_at(project_id, ch, prev_n)
                .map_err(|e| ContextError::Message(e.to_string()))?
        } else {
            repo.render_prev_chapters_block(project_id, prev_n)
                .map_err(|e| ContextError::Message(e.to_string()))?
        };
        let world_delta_block = if req.inject_full_world_delta {
            match as_of_before {
                Some(ch) => repo
                    .render_world_delta_block_before(project_id, ch)
                    .map_err(|e| ContextError::Message(e.to_string()))?,
                None => repo
                    .render_world_delta_block(project_id)
                    .map_err(|e| ContextError::Message(e.to_string()))?,
            }
        } else {
            "（世界增量注入已关闭；见 xujing.toml [writing] inject_full_world_delta）".into()
        };

        let maintain_scan_block = if req.agent_id == "maintain" || req.agent_id == "editor" {
            repo.render_maintain_scan_block(project_id, xujing_db::DEFAULT_SHORT_LORE_CHARS)
                .map_err(|e| ContextError::Message(e.to_string()))?
        } else {
            String::new()
        };

        let body_mode = req.agent_id == "body" || req.agent_id == "drive";
        let polish_mode = req.agent_id == "polish";
        let none_slot = "（本线程不注入）";
        let mut ctx = AssembledContext {
            system_prompt: "你是虚静的叙事引擎：陶钧文思，贵在虚静。只依据所给世界状态与技法推进叙事。".into(),
            scene_description: if polish_mode {
                none_slot.into()
            } else {
                scene_description
            },
            characters_block: if polish_mode {
                none_slot.into()
            } else {
                characters_block
            },
            events_block: if polish_mode {
                none_slot.into()
            } else {
                events_block
            },
            crafts_block,
            style_reference_block,
            reference_block: render_reference_block(self.project_root.as_deref()),
            lore_block: if polish_mode {
                none_slot.into()
            } else {
                lore_block
            },
            reverse_block: if polish_mode {
                none_slot.into()
            } else {
                reverse_block
            },
            worldbuild_block: if polish_mode {
                none_slot.into()
            } else {
                worldbuild_block
            },
            outline_block: if polish_mode {
                none_slot.into()
            } else {
                outline_block
            },
            optional_slots_block: if polish_mode {
                none_slot.into()
            } else {
                optional_slots_block
            },
            writing_block,
            current_chapter_block,
            prev_chapters_block: if polish_mode {
                none_slot.into()
            } else {
                prev_chapters_block
            },
            world_delta_block: if polish_mode {
                none_slot.into()
            } else {
                world_delta_block
            },
            maintain_scan_block,
            relationships_block: if polish_mode {
                none_slot.into()
            } else {
                relationships_block
            },
            character_bible: if polish_mode {
                none_slot.into()
            } else {
                character_bible
            },
            shuangdian: if polish_mode {
                none_slot.into()
            } else {
                shuangdian
            },
            schema_card: xujing_db::schema_card_for_agent(&req.agent_id),
            project_instructions: if polish_mode {
                String::new()
            } else {
                req.project_instructions.clone()
            },
            truncated: false,
            trimmed_note: String::new(),
        };
        apply_token_budget_for(&mut ctx, req.budget_tokens(), body_mode);
        Ok(ctx)
    }
}

/// 解析目标章章纲的 `lore_ref_ids_json`；无章纲/无引用/解析失败返回 None。
/// 活跃文档 id：优先 writing_state.active_doc_id，再回退 outline_state.active_doc_id（与 render_current_chapter_block 一致）。
fn resolve_chapter_lore_ref_ids(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    chapter_no: Option<i64>,
) -> Option<Vec<String>> {
    let chapter_no = chapter_no?;
    if chapter_no < 1 {
        return None;
    }
    let doc_id = repo
        .ensure_writing_state(project_id)
        .ok()
        .map(|s| s.active_doc_id.clone())
        .flatten()
        .or_else(|| {
            repo.get_outline_state(project_id)
                .ok()
                .flatten()
                .and_then(|s| s.active_doc_id)
        })?;
    let ch = repo
        .find_outline_chapter_by_no(&doc_id, chapter_no)
        .ok()
        .flatten()?;
    let raw = ch.lore_ref_ids_json.trim();
    if raw.is_empty() || raw == "[]" {
        return None;
    }
    serde_json::from_str::<Vec<String>>(raw)
        .ok()
        .filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use xujing_db::{open_db, ProjectRepo};

    #[tokio::test]
    async fn sql_assembler_loads_scene_and_character() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试", dir.path().to_str().unwrap())
            .unwrap();
        repo.insert_scene(&p.id, "开场", "破晓的酒馆").unwrap();
        repo.insert_character(&p.id, "艾伦", "主角", "剑客")
            .unwrap();
        drop(repo);

        let assembler = SqlTemplateAssembler::new(Arc::new(Mutex::new(conn)));
        let ctx = assembler
            .assemble(AssembleRequest {
                project_instructions: "保持平静".into(),
                project_id: p.id,
                window_tokens: 128_000,
                budget_ratio: 0.55,
                prev_chapters: 10,
                inject_full_world_delta: true,
                agent_id: "narrative".into(),
                chapter_no: None,
                outline_near: false,
            })
            .await
            .unwrap();
        assert!(ctx.scene_description.contains("破晓的酒馆"));
        assert!(ctx.characters_block.contains("艾伦"));
        assert!(!ctx.scene_description.contains("stub"));
        assert!(
            ctx.style_reference_block.contains("中国网文")
                || ctx.style_reference_block.contains("文风"),
            "无技法时应注入默认文风参考块: {}",
            ctx.style_reference_block
        );
    }

    #[tokio::test]
    async fn style_reference_file_loaded_into_block() {
        let dir = tempdir().unwrap();
        std::fs::write(
            dir.path().join("style_reference.txt"),
            "冷峻金属雨夜，短句落锤。",
        )
        .unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试", dir.path().to_str().unwrap())
            .unwrap();
        drop(repo);

        let assembler = SqlTemplateAssembler::new(Arc::new(Mutex::new(conn)));
        let ctx = assembler
            .assemble(AssembleRequest {
                project_instructions: String::new(),
                project_id: p.id,
                window_tokens: 128_000,
                budget_ratio: 0.55,
                prev_chapters: 10,
                inject_full_world_delta: true,
                agent_id: "body".into(),
                chapter_no: None,
                outline_near: false,
            })
            .await
            .unwrap();
        assert!(
            ctx.style_reference_block.contains("冷峻金属雨夜"),
            "应硬加载 style_reference.txt: {}",
            ctx.style_reference_block
        );
    }

    #[tokio::test]
    async fn reference_block_injects_catalog_with_root() {
        let dir = tempdir().unwrap();
        let ref_dir = dir.path().join("reference");
        std::fs::create_dir_all(&ref_dir).unwrap();
        std::fs::write(ref_dir.join("势力.md"), "# 势力\n天渊帝国。")
            .unwrap();
        std::fs::write(ref_dir.join("README.txt"), "说明").unwrap();
        let path = dir.path().join("w.db");
        let conn = Arc::new(Mutex::new(open_db(&path).unwrap()));
        let guard = conn.lock().unwrap();
        let repo = ProjectRepo::new(&guard);
        let p = repo
            .create_project("试", dir.path().to_str().unwrap())
            .unwrap();
        drop(repo);
        drop(guard);
        let pid = p.id.clone();

        let assembler = SqlTemplateAssembler::new_with_root(conn.clone(), Some(dir.path().to_path_buf()));
        let ctx = assembler
            .assemble(AssembleRequest {
                project_instructions: String::new(),
                project_id: pid.clone(),
                window_tokens: 128_000,
                budget_ratio: 0.55,
                prev_chapters: 10,
                inject_full_world_delta: true,
                agent_id: "narrative".into(),
                chapter_no: None,
                outline_near: false,
            })
            .await
            .unwrap();
        assert!(
            ctx.reference_block.contains("势力.md"),
            "应注入 reference/ 目录清单: {}",
            ctx.reference_block
        );
        assert!(ctx.reference_block.contains("reference_read"));
        assert!(!ctx.reference_block.contains("README.txt"));

        // 无项目根时不注入清单（仍保留空占位）
        let assembler2 = SqlTemplateAssembler::new(conn.clone());
        let ctx2 = assembler2
            .assemble(AssembleRequest {
                project_instructions: String::new(),
                project_id: pid,
                window_tokens: 128_000,
                budget_ratio: 0.55,
                prev_chapters: 10,
                inject_full_world_delta: true,
                agent_id: "narrative".into(),
                chapter_no: None,
                outline_near: false,
            })
            .await
            .unwrap();
        assert!(ctx2.reference_block.contains("reference/"));
    }

    #[tokio::test]
    async fn polish_assembler_strips_world_context() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试", dir.path().to_str().unwrap())
            .unwrap();
        repo.insert_scene(&p.id, "开场", "破晓的酒馆").unwrap();
        repo.insert_character(&p.id, "艾伦", "主角", "剑客")
            .unwrap();
        drop(repo);

        let assembler = SqlTemplateAssembler::new(Arc::new(Mutex::new(conn)));
        let ctx = assembler
            .assemble(AssembleRequest {
                project_instructions: "保持平静".into(),
                project_id: p.id,
                window_tokens: 128_000,
                budget_ratio: 0.55,
                prev_chapters: 10,
                inject_full_world_delta: true,
                agent_id: "polish".into(),
                chapter_no: None,
                outline_near: false,
            })
            .await
            .unwrap();
        assert_eq!(ctx.scene_description, "（本线程不注入）");
        assert_eq!(ctx.characters_block, "（本线程不注入）");
        assert_eq!(ctx.outline_block, "（本线程不注入）");
        assert_eq!(ctx.world_delta_block, "（本线程不注入）");
        assert_eq!(ctx.lore_block, "（本线程不注入）");
        assert!(ctx.project_instructions.is_empty());
        assert!(ctx.schema_card.contains("chapter_body"));
        assert!(!ctx.schema_card.contains("character_state"));
    }

    /// body：章纲 lore_refs 有引用时，世界观设定只注入引用条目内容。
    #[tokio::test]
    async fn body_lore_injects_only_chapter_refs() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试", dir.path().to_str().unwrap())
            .unwrap();
        let a = repo
            .upsert_lore_entry(&p.id, "power_system", "灵气", "灵气浓度决定修行上限。", "{}")
            .unwrap();
        repo.upsert_lore_entry(&p.id, "world_rule", "禁空令", "城内禁止飞行。", "{}")
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(
                &p.id,
                &serde_json::json!({ "title": "doc", "kind": "full" }),
            )
            .unwrap();
        repo.set_writing_chapter(&p.id, 1, None, Some(&doc_id))
            .unwrap();
        repo.upsert_outline_chapter(
            &doc_id,
            &serde_json::json!({
                "chapter_no": 1,
                "core_event": "第一章事件",
                "lore_ref_ids": format!(r#"["{}"]"#, a.id),
            }),
        )
        .unwrap();
        drop(repo);

        let assembler = SqlTemplateAssembler::new(Arc::new(Mutex::new(conn)));
        let ctx = assembler
            .assemble(AssembleRequest {
                project_instructions: String::new(),
                project_id: p.id,
                window_tokens: 128_000,
                budget_ratio: 0.55,
                prev_chapters: 10,
                inject_full_world_delta: true,
                agent_id: "body".into(),
                chapter_no: None,
                outline_near: false,
            })
            .await
            .unwrap();
        assert!(ctx.lore_block.contains("灵气浓度决定修行上限"));
        assert!(!ctx.lore_block.contains("禁空令"), "未引用条目不应注入: {}", ctx.lore_block);
    }

    /// body：非首章、章纲无引用时，世界观设定注入全库条目标题清单（不含 content）。
    #[tokio::test]
    async fn body_lore_falls_back_to_title_list() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试", dir.path().to_str().unwrap())
            .unwrap();
        repo.upsert_lore_entry(&p.id, "power_system", "灵气", "灵气浓度决定修行上限。", "{}")
            .unwrap();
        repo.upsert_lore_entry(&p.id, "world_rule", "禁空令", "城内禁止飞行。", "{}")
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(
                &p.id,
                &serde_json::json!({ "title": "doc", "kind": "full" }),
            )
            .unwrap();
        repo.set_writing_chapter(&p.id, 2, None, Some(&doc_id))
            .unwrap();
        repo.upsert_outline_chapter(
            &doc_id,
            &serde_json::json!({
                "chapter_no": 2,
                "core_event": "第二章事件",
            }),
        )
        .unwrap();
        drop(repo);

        let assembler = SqlTemplateAssembler::new(Arc::new(Mutex::new(conn)));
        let ctx = assembler
            .assemble(AssembleRequest {
                project_instructions: String::new(),
                project_id: p.id,
                window_tokens: 128_000,
                budget_ratio: 0.55,
                prev_chapters: 10,
                inject_full_world_delta: true,
                agent_id: "body".into(),
                chapter_no: None,
                outline_near: false,
            })
            .await
            .unwrap();
        assert!(ctx.lore_block.contains("[power_system] 灵气"));
        assert!(ctx.lore_block.contains("[world_rule] 禁空令"));
        assert!(
            !ctx.lore_block.contains("灵气浓度决定修行上限"),
            "非首章无引用时不应注入 content: {}",
            ctx.lore_block
        );
    }

    /// body：首章无 lore_refs 时，注入 premise/power_system/conflict_seed 全文（其余条目仅标题）。
    #[tokio::test]
    async fn body_lore_first_chapter_injects_key_content() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试", dir.path().to_str().unwrap())
            .unwrap();
        repo.upsert_lore_entry(&p.id, "power_system", "灵气", "灵气浓度决定修行上限。", "{}")
            .unwrap();
        repo.upsert_lore_entry(&p.id, "world_rule", "禁空令", "城内禁止飞行。", "{}")
            .unwrap();
        repo.upsert_lore_entry(&p.id, "premise", "核心卖点", "类型仙侠；卖点复制道种", "{}")
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(
                &p.id,
                &serde_json::json!({ "title": "doc", "kind": "full" }),
            )
            .unwrap();
        repo.set_writing_chapter(&p.id, 1, None, Some(&doc_id))
            .unwrap();
        repo.upsert_outline_chapter(
            &doc_id,
            &serde_json::json!({
                "chapter_no": 1,
                "core_event": "第一章事件",
            }),
        )
        .unwrap();
        drop(repo);

        let assembler = SqlTemplateAssembler::new(Arc::new(Mutex::new(conn)));
        let ctx = assembler
            .assemble(AssembleRequest {
                project_instructions: String::new(),
                project_id: p.id,
                window_tokens: 128_000,
                budget_ratio: 0.55,
                prev_chapters: 10,
                inject_full_world_delta: true,
                agent_id: "body".into(),
                chapter_no: None,
                outline_near: false,
            })
            .await
            .unwrap();
        assert!(ctx.lore_block.contains("灵气浓度决定修行上限"), "首章应注入关键设定全文: {}", ctx.lore_block);
        assert!(ctx.lore_block.contains("类型仙侠"), "首章应注入 premise 全文: {}", ctx.lore_block);
        assert!(
            !ctx.lore_block.contains("城内禁止飞行"),
            "首章非关键条目（world_rule）应仅标题: {}",
            ctx.lore_block
        );
        assert!(ctx.lore_block.contains("[world_rule] 禁空令"));
    }

    /// drive：outline_near=true 时大纲仅含当前章（含细纲），不含其它章。
    #[tokio::test]
    async fn drive_outline_near_omits_other_chapters() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("w.db");
        let conn = open_db(&path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试", dir.path().to_str().unwrap())
            .unwrap();
        let doc_id = repo
            .upsert_outline_doc(
                &p.id,
                &serde_json::json!({ "title": "doc", "kind": "full" }),
            )
            .unwrap();
        repo.set_writing_chapter(&p.id, 1, None, Some(&doc_id))
            .unwrap();
        repo.upsert_outline_chapter(
            &doc_id,
            &serde_json::json!({
                "chapter_no": 1,
                "core_event": "第一章事件",
                "ending_hook": "债主上门",
            }),
        )
        .unwrap();
        repo.upsert_outline_chapter(
            &doc_id,
            &serde_json::json!({
                "chapter_no": 2,
                "core_event": "第二章事件",
                "ending_hook": "灵源耗尽",
            }),
        )
        .unwrap();
        drop(repo);

        let assembler = SqlTemplateAssembler::new(Arc::new(Mutex::new(conn)));
        let ctx = assembler
            .assemble(AssembleRequest {
                project_instructions: String::new(),
                project_id: p.id,
                window_tokens: 128_000,
                budget_ratio: 0.55,
                prev_chapters: 10,
                inject_full_world_delta: true,
                agent_id: "drive".into(),
                chapter_no: None,
                outline_near: true,
            })
            .await
            .unwrap();
        assert!(ctx.outline_block.contains("第一章事件"));
        assert!(
            !ctx.outline_block.contains("第二章事件"),
            "近端大纲不应含其它章: {}",
            ctx.outline_block
        );
    }
}
