//! extract_legacy
use super::*;


/// 建设定 Phase2 提取提示（模板保留；生产路径改为确定性 `parse_worldbuild_write_block`）。
#[allow(dead_code)]
pub(super) fn render_worldbuild_extract(
    user_message: &str,
    assistant_narrative: &str,
    recent_dialogue: &str,
) -> String {
    let recent = if recent_dialogue.trim().is_empty() {
        "（无）"
    } else {
        recent_dialogue
    };
    let ctx = serde_json::json!({
        "user_message": user_message,
        "assistant_narrative": assistant_narrative,
        "recent_dialogue": recent,
    });
    if let Some(templates_dir) = resolve_templates_dir() {
        if let Ok(eng) = xujing_templates::TemplateEngine::from_dir_cached(&templates_dir) {
            if let Ok(rendered) = eng.render("worldbuild_extract.jinja", &ctx) {
                return rendered;
            }
        }
    }
    format!(
        "根据以下建设定对话，提取用户已确认的世界状态变更；若本轮仅为讨论/整理且未确认，输出空 changes。\n\
         只输出 JSON：\n\
         {{\"changes\":[{{\"entity\":\"lore_entry|scene|character|event\",\"action\":\"upsert|append|update_state|update_description\",\"summary\":\"≤40字标题式摘要\",\"payload\":{{}}}}]}}\n\n\
         lore_entry.payload 需含 entry_type(premise|power_system|world_rule|society|geography|faction|conflict_seed|background|timeline)、title、content。\n\
         scene/character upsert 的 payload 含 name、description（角色可加 role）。\n\
         content/description 必须详实完整，禁止一句话摘要或留空；summary 仅作短标签。\n\
         唯一白名单：只解析本轮助手正文中【本轮拟写入】与【拟写入结束】之间的条目；无完整起止块则空数组。\n\
         块外正文一律忽略；禁止根据下一维话术或进度缺口提取未列入块内的类型。\n\
         近期对话仅按同 entry_type+title/name 补全块内正文，不得新增条目。\n\n\
         本轮用户消息：\n{user_message}\n\n本轮助手正文：\n{assistant_narrative}\n\n近期对话（仅供补全正文）：\n{recent}"
    )
}

#[allow(dead_code)]
pub(super) fn render_outline_extract(
    user_message: &str,
    assistant_narrative: &str,
    recent_dialogue: &str,
) -> String {
    let recent = if recent_dialogue.trim().is_empty() {
        "（无）"
    } else {
        recent_dialogue
    };
    let ctx = serde_json::json!({
        "user_message": user_message,
        "assistant_narrative": assistant_narrative,
        "recent_dialogue": recent,
    });
    if let Some(templates_dir) = resolve_templates_dir() {
        if let Ok(eng) = xujing_templates::TemplateEngine::from_dir_cached(&templates_dir) {
            if let Ok(rendered) = eng.render("outline_extract.jinja", &ctx) {
                return rendered;
            }
        }
    }
    format!(
        "根据以下大纲对话，提取用户已确认的大纲状态变更；若本轮仅为讨论且未确认，输出空 changes。\n\
         只输出 JSON：\n\
         {{\"changes\":[{{\"entity\":\"outline_doc|outline_master|outline_volume|outline_chapter|outline_beat|outline_ref|outline_state\",\"action\":\"upsert|sync\",\"summary\":\"≤40字\",\"payload\":{{}}}}]}}\n\
         唯一白名单：只解析【本轮拟写入】…【拟写入结束】块。\n\n\
         本轮用户消息：\n{user_message}\n\n本轮助手正文：\n{assistant_narrative}\n\n近期对话：\n{recent}"
    )
}

#[allow(dead_code)]
pub(super) fn render_body_extract(
    user_message: &str,
    assistant_narrative: &str,
    recent_dialogue: &str,
) -> String {
    let recent = if recent_dialogue.trim().is_empty() {
        "（无）"
    } else {
        recent_dialogue
    };
    let ctx = serde_json::json!({
        "user_message": user_message,
        "assistant_narrative": assistant_narrative,
        "recent_dialogue": recent,
    });
    if let Some(templates_dir) = resolve_templates_dir() {
        if let Ok(eng) = xujing_templates::TemplateEngine::from_dir_cached(&templates_dir) {
            if let Ok(rendered) = eng.render("body_extract.jinja", &ctx) {
                return rendered;
            }
        }
    }
    format!(
        "根据以下正文确认对话，提取用户已确认的章节正文与世界增量；若本轮仅为讨论/审计且未确认，输出空 changes。\n\
         只输出 JSON：\n\
         {{\"changes\":[{{\"entity\":\"chapter_body|character|character_state|item|item_state|faction_state|relationship|event|scene|writing_state\",\"action\":\"upsert|append|update_description\",\"summary\":\"≤40字\",\"payload\":{{}}}}]}}\n\
         唯一白名单：只解析【本轮拟写入】…【拟写入结束】块。\n\n\
         本轮用户消息：\n{user_message}\n\n本轮助手正文：\n{assistant_narrative}\n\n近期对话：\n{recent}"
    )
}

pub(super) fn resolve_templates_dir() -> Option<std::path::PathBuf> {
    let from_manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("templates");
    if from_manifest.is_dir() {
        return Some(from_manifest);
    }
    std::env::current_dir()
        .ok()
        .map(|c| c.join("templates"))
        .filter(|p| p.is_dir())
        .or_else(xujing_assets::templates_dir)
}

