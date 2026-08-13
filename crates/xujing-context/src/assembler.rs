use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ContextError {
    #[error("{0}")]
    Message(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AssembledContext {
    pub system_prompt: String,
    pub scene_description: String,
    pub characters_block: String,
    pub events_block: String,
    pub crafts_block: String,
    /// 文风参考硬加载块（style_reference.txt + 默认中国网文 / 技法辅说明）。
    #[serde(default)]
    pub style_reference_block: String,
    /// 项目参考文档目录清单（reference/，按需 reference_read 读全文）。
    #[serde(default)]
    pub reference_block: String,
    #[serde(default)]
    pub lore_block: String,
    #[serde(default)]
    pub reverse_block: String,
    #[serde(default)]
    pub worldbuild_block: String,
    #[serde(default)]
    pub outline_block: String,
    #[serde(default)]
    pub optional_slots_block: String,
    #[serde(default)]
    pub writing_block: String,
    #[serde(default)]
    pub current_chapter_block: String,
    #[serde(default)]
    pub prev_chapters_block: String,
    #[serde(default)]
    pub world_delta_block: String,
    /// Maintain 线程：确定性库体检摘要。
    #[serde(default)]
    pub maintain_scan_block: String,
    /// 人物关系当前快照（character / outline 用）。
    #[serde(default)]
    pub relationships_block: String,
    /// 人物塑造技法（归属 Agent 为完整 profile_json，否则 prompt 简述）。
    #[serde(default)]
    pub character_bible: String,
    /// 爽点技法（归属 Agent 为完整 profile_json，否则 prompt 简述）。
    #[serde(default)]
    pub shuangdian: String,
    /// 本线程可写 entity/字段卡片（由 schema_card_for_agent 生成）。
    #[serde(default)]
    pub schema_card: String,
    pub project_instructions: String,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub trimmed_note: String,
}

impl AssembledContext {
    pub fn estimate_tokens(&self) -> usize {
        estimate_tokens(
            &[
                self.system_prompt.as_str(),
                self.scene_description.as_str(),
                self.characters_block.as_str(),
                self.events_block.as_str(),
                self.crafts_block.as_str(),
                self.style_reference_block.as_str(),
                self.reference_block.as_str(),
                self.lore_block.as_str(),
                self.reverse_block.as_str(),
                self.worldbuild_block.as_str(),
                self.outline_block.as_str(),
                self.optional_slots_block.as_str(),
                self.writing_block.as_str(),
                self.current_chapter_block.as_str(),
                self.prev_chapters_block.as_str(),
                self.world_delta_block.as_str(),
                self.maintain_scan_block.as_str(),
                self.relationships_block.as_str(),
                self.character_bible.as_str(),
                self.shuangdian.as_str(),
                self.schema_card.as_str(),
                self.project_instructions.as_str(),
            ]
            .concat(),
        )
    }
}

/// 组装请求：指令 + 项目 + Token 预算。
#[derive(Debug, Clone)]
pub struct AssembleRequest {
    pub project_instructions: String,
    pub project_id: String,
    pub window_tokens: u32,
    pub budget_ratio: f64,
    /// 前文注入章数（body 线程用）；默认 10。
    pub prev_chapters: u32,
    /// 是否注入世界增量块。
    pub inject_full_world_delta: bool,
    /// 当前 agent_id，影响裁剪优先级（body 优先保留章纲/世界状态）。
    pub agent_id: String,
    /// 若有：写作进度/本章章纲/前文/世界状态按此章号取（不改 writing_state）。对照台用；body 未设时跟 writing_state。
    /// 世界增量只含 `source_chapter_no < chapter_no`，避免后续章更新泄漏。
    pub chapter_no: Option<i64>,
    /// 大纲注入模式：true 时仅注入 文档头+总纲+卷纲+当前章（含细纲）近端块（正文生成收敛体积）。
    pub outline_near: bool,
}

impl Default for AssembleRequest {
    fn default() -> Self {
        Self {
            project_instructions: String::new(),
            project_id: String::new(),
            window_tokens: 128_000,
            budget_ratio: 0.55,
            prev_chapters: 10,
            inject_full_world_delta: true,
            agent_id: "narrative".into(),
            chapter_no: None,
            outline_near: false,
        }
    }
}

impl AssembleRequest {
    pub fn budget_tokens(&self) -> usize {
        ((self.window_tokens as f64) * self.budget_ratio).floor() as usize
    }
}

/// chars/4 粗估 token。
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4).max(1)
}

/// 按计划顺序裁剪。body 线程：先 crafts/events，再更早前文；不裁本章纲/世界状态/写作进度。
pub fn apply_token_budget(ctx: &mut AssembledContext, budget: usize) {
    apply_token_budget_for(ctx, budget, false);
}

pub fn apply_token_budget_for(ctx: &mut AssembledContext, budget: usize, body_mode: bool) {
    if ctx.estimate_tokens() <= budget {
        return;
    }
    ctx.truncated = true;
    // style_reference 靠后裁剪，尽量保留文风硬参考
    let order: &[&str] = if body_mode {
        &[
            "crafts",
            "events",
            "optional_slots",
            "character_bible",
            "shuangdian",
            "worldbuild",
            "scene",
            "prev_chapters", // 先裁前文（更早部分靠 trim_half 从末尾砍半）
            "outline",
            "lore",
            "reverse",
            "characters",
            "instructions",
            "style_reference",
            "reference",
            // 保留：writing / current_chapter / world_delta
        ]
    } else {
        &[
            "crafts",
            "events",
            "characters",
            "scene",
            "worldbuild",
            "optional_slots",
            "character_bible",
            "shuangdian",
            "prev_chapters",
            "writing",
            "current_chapter",
            "world_delta",
            "maintain_scan",
            "lore",
            "reverse",
            "outline",
            "instructions",
            "style_reference",
            "reference",
        ]
    };
    for key in order {
        while ctx.estimate_tokens() > budget {
            let trimmed = match *key {
                "crafts" => trim_half(&mut ctx.crafts_block),
                "style_reference" => trim_half(&mut ctx.style_reference_block),
                "reference" => trim_half(&mut ctx.reference_block),
                "lore" => trim_half(&mut ctx.lore_block),
                "reverse" => trim_half(&mut ctx.reverse_block),
                "events" => trim_half(&mut ctx.events_block),
                "characters" => trim_half(&mut ctx.characters_block),
                "scene" => trim_half(&mut ctx.scene_description),
                "worldbuild" => trim_half(&mut ctx.worldbuild_block),
                "outline" => trim_half(&mut ctx.outline_block),
                "optional_slots" => trim_half(&mut ctx.optional_slots_block),
                "writing" => trim_half(&mut ctx.writing_block),
                "current_chapter" => trim_half(&mut ctx.current_chapter_block),
                "prev_chapters" => trim_half_from_start(&mut ctx.prev_chapters_block),
                "world_delta" => trim_half(&mut ctx.world_delta_block),
                "maintain_scan" => trim_half(&mut ctx.maintain_scan_block),
                "relationships" => trim_half(&mut ctx.relationships_block),
                "character_bible" => trim_half(&mut ctx.character_bible),
                "shuangdian" => trim_half(&mut ctx.shuangdian),
                "instructions" => trim_half(&mut ctx.project_instructions),
                _ => false,
            };
            if !trimmed {
                break;
            }
        }
        if ctx.estimate_tokens() <= budget {
            break;
        }
    }
    if ctx.estimate_tokens() > budget {
        let max_chars = budget.saturating_mul(4);
        let combined_other = ctx.estimate_tokens().saturating_mul(4)
            .saturating_sub(ctx.project_instructions.chars().count());
        let allow = max_chars.saturating_sub(combined_other);
        if ctx.project_instructions.chars().count() > allow {
            ctx.project_instructions = ctx
                .project_instructions
                .chars()
                .take(allow)
                .collect::<String>()
                + "…";
        }
    }
    ctx.trimmed_note = format!("上下文已按 Token 预算（约 {budget}）裁剪");
}

fn trim_half(s: &mut String) -> bool {
    if s.is_empty() {
        return false;
    }
    let before = s.chars().count();
    if before <= 2 {
        s.clear();
        return true;
    }
    let keep = before / 2;
    *s = s.chars().take(keep).collect::<String>() + "…";
    true
}

/// 从前文块头部裁掉（保留较近章节）。
fn trim_half_from_start(s: &mut String) -> bool {
    if s.is_empty() {
        return false;
    }
    let before = s.chars().count();
    if before <= 2 {
        s.clear();
        return true;
    }
    let drop_n = before / 2;
    *s = "…".to_string() + &s.chars().skip(drop_n).collect::<String>();
    true
}

#[async_trait]
pub trait ContextAssembler: Send + Sync {
    fn name(&self) -> &str;

    async fn assemble(&self, req: AssembleRequest) -> Result<AssembledContext, ContextError>;
}

#[cfg(test)]
mod budget_tests {
    use super::*;

    #[test]
    fn budget_trims_crafts_first() {
        let mut ctx = AssembledContext {
            crafts_block: "技".repeat(10_000),
            events_block: "事".repeat(10_000),
            characters_block: "角".repeat(100),
            scene_description: "景".repeat(100),
            project_instructions: "令".repeat(100),
            system_prompt: "sys".into(),
            ..Default::default()
        };
        let before = ctx.estimate_tokens();
        apply_token_budget(&mut ctx, 500);
        assert!(ctx.truncated);
        assert!(ctx.estimate_tokens() <= 500);
        assert!(ctx.estimate_tokens() < before);
        assert!(ctx.crafts_block.len() < 10_000 * 3);
    }

    #[test]
    fn body_mode_keeps_current_chapter() {
        let mut ctx = AssembledContext {
            crafts_block: "技".repeat(20_000),
            events_block: "事".repeat(20_000),
            prev_chapters_block: "前".repeat(20_000),
            current_chapter_block: "本章纲必须保留".into(),
            world_delta_block: "世界状态必须保留".into(),
            writing_block: "写作进度".into(),
            system_prompt: "sys".into(),
            ..Default::default()
        };
        apply_token_budget_for(&mut ctx, 800, true);
        assert!(ctx.current_chapter_block.contains("本章纲"));
        assert!(ctx.world_delta_block.contains("世界状态"));
        assert!(ctx.writing_block.contains("写作"));
    }
}
