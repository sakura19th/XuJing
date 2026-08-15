use crate::DbError;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use xujing_core::{
    CraftExtractKind, CraftProfileRow, PendingWriteback, StateChange, ThreadGoal, WritebackError,
    WritebackResult, WritingStyleCraft,
};

pub(super) fn chrono_like_now() -> String {
    // SQLite datetime('now') 风格近似；导出时间戳仅供人类阅读
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| format!("unix:{}", d.as_secs()))
        .unwrap_or_default()
}

#[derive(Debug, Clone)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root_path: String,
}

#[derive(Debug, Clone)]
pub struct Scene {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub description: String,
    /// 一句话氛围锚（可写进正文的感官基调；空则不注入）。
    pub atmosphere: String,
    /// 场景时间锚（如「入夜」「卯时三刻」；空则不注入）。
    pub time: String,
    pub is_placeholder: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Character {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub role: String,
    pub description: String,
    pub is_placeholder: bool,
    pub role_type: String,
    pub age_span: String,
    pub surface_identity: String,
    pub hidden_identity: String,
    pub tag_identity: String,
    pub tag_personality: String,
    pub tag_ability: String,
    pub contrast_surface: String,
    pub contrast_truth: String,
    pub contrast_reveal: String,
    pub core_trauma: String,
    pub bottom_line: String,
    pub growth_arc: String,
    pub primary_drive: String,
    pub secondary_drive: String,
    pub function_type: String,
    pub antagonist_level: String,
    pub core_threat: String,
    pub appearance: String,
    pub voice_catchphrase: String,
    pub voice_samples: String,
    pub signature_gesture: String,
    pub signature_prop: String,
    pub image_notes: String,
    pub family_background: String,
    pub emotional_ties: String,
    pub bond_with_protagonist: String,
    pub debut_note: String,
    pub exit_note: String,
    pub reusable: bool,
    pub card_json: String,
    pub updated_at: String,
}

impl Character {
    /// 人眼摘要：标签 + 外貌 + 底线。
    pub fn summary_line(&self) -> String {
        let mut parts = Vec::new();
        if !self.role_type.is_empty() {
            parts.push(self.role_type.clone());
        } else if !self.role.is_empty() {
            parts.push(self.role.clone());
        }
        let tags = [&self.tag_identity, &self.tag_personality, &self.tag_ability]
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("/");
        if !tags.is_empty() {
            parts.push(tags);
        }
        if !self.appearance.is_empty() {
            parts.push(self.appearance.clone());
        } else if !self.description.is_empty() {
            let d = self.description.chars().take(40).collect::<String>();
            parts.push(d);
        }
        if !self.bottom_line.is_empty() {
            parts.push(format!("底线:{}", self.bottom_line.chars().take(20).collect::<String>()));
        }
        if parts.is_empty() {
            "-".into()
        } else {
            parts.join(" · ")
        }
    }

    pub fn format_card(&self) -> String {
        let mut lines = vec![
            format!("## {} 人物卡", self.name),
            format!("- 短标签 role：{}", if self.role.is_empty() { "-" } else { &self.role }),
            format!(
                "- 类型 role_type：{}",
                if self.role_type.is_empty() {
                    "-"
                } else {
                    &self.role_type
                }
            ),
            format!(
                "- 年龄跨度：{}",
                if self.age_span.is_empty() {
                    "-"
                } else {
                    &self.age_span
                }
            ),
            format!(
                "- 表面身份：{}",
                if self.surface_identity.is_empty() {
                    "-"
                } else {
                    &self.surface_identity
                }
            ),
            format!(
                "- 隐藏身份：{}",
                if self.hidden_identity.is_empty() {
                    "-"
                } else {
                    &self.hidden_identity
                }
            ),
            format!(
                "- 标签：{} / {} / {}",
                empty_dash(&self.tag_identity),
                empty_dash(&self.tag_personality),
                empty_dash(&self.tag_ability)
            ),
            format!(
                "- 反差：表面 {} → 真相 {}（揭示：{}）",
                empty_dash(&self.contrast_surface),
                empty_dash(&self.contrast_truth),
                empty_dash(&self.contrast_reveal)
            ),
            format!("- 核心创伤：{}", empty_dash(&self.core_trauma)),
            format!("- 底线禁忌：{}", empty_dash(&self.bottom_line)),
            format!("- 成长弧光：{}", empty_dash(&self.growth_arc)),
            format!(
                "- 驱动力：主 {}；次 {}",
                empty_dash(&self.primary_drive),
                empty_dash(&self.secondary_drive)
            ),
            format!(
                "- 功能/反派：{} / {} / 威胁 {}",
                empty_dash(&self.function_type),
                empty_dash(&self.antagonist_level),
                empty_dash(&self.core_threat)
            ),
            format!("- 外貌：{}", empty_dash(&self.appearance)),
            format!("- 口头禅：{}", empty_dash(&self.voice_catchphrase)),
            format!("- 小动作：{}", empty_dash(&self.signature_gesture)),
            format!("- 配饰：{}", empty_dash(&self.signature_prop)),
            format!("- 形象备注：{}", empty_dash(&self.image_notes)),
            format!("- 家庭背景：{}", empty_dash(&self.family_background)),
            format!("- 情感联系：{}", empty_dash(&self.emotional_ties)),
            format!(
                "- 与主角联系：{}",
                empty_dash(&self.bond_with_protagonist)
            ),
            format!("- 出场：{}", empty_dash(&self.debut_note)),
            format!("- 退场：{}", empty_dash(&self.exit_note)),
            format!("- 可复用：{}", if self.reusable { "是" } else { "否" }),
            format!("- 描述：{}", empty_dash(&self.description)),
        ];
        if self.card_json != "{}" && !self.card_json.is_empty() {
            lines.push(format!("- card_json：{}", self.card_json));
        }
        lines.join("\n")
    }
}

pub(super) fn empty_dash(s: &str) -> &str {
    if s.is_empty() {
        "-"
    } else {
        s
    }
}

pub(super) const CHARACTER_SELECT_COLS: &str = "id, project_id, name, role, description, COALESCE(is_placeholder, 0),
 COALESCE(role_type,''), COALESCE(age_span,''), COALESCE(surface_identity,''), COALESCE(hidden_identity,''),
 COALESCE(tag_identity,''), COALESCE(tag_personality,''), COALESCE(tag_ability,''),
 COALESCE(contrast_surface,''), COALESCE(contrast_truth,''), COALESCE(contrast_reveal,''),
 COALESCE(core_trauma,''), COALESCE(bottom_line,''), COALESCE(growth_arc,''),
 COALESCE(primary_drive,''), COALESCE(secondary_drive,''), COALESCE(function_type,''),
 COALESCE(antagonist_level,''), COALESCE(core_threat,''),
 COALESCE(appearance,''), COALESCE(voice_catchphrase,''), COALESCE(voice_samples,''), COALESCE(signature_gesture,''),
 COALESCE(signature_prop,''), COALESCE(image_notes,''),
 COALESCE(family_background,''), COALESCE(emotional_ties,''), COALESCE(bond_with_protagonist,''),
 COALESCE(debut_note,''), COALESCE(exit_note,''), COALESCE(reusable, 0),
 COALESCE(card_json,'{}'), COALESCE(updated_at,'')";

pub(super) fn map_character_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Character> {
    Ok(Character {
        id: row.get(0)?,
        project_id: row.get(1)?,
        name: row.get(2)?,
        role: row.get(3)?,
        description: row.get(4)?,
        is_placeholder: row.get::<_, i64>(5)? != 0,
        role_type: row.get(6)?,
        age_span: row.get(7)?,
        surface_identity: row.get(8)?,
        hidden_identity: row.get(9)?,
        tag_identity: row.get(10)?,
        tag_personality: row.get(11)?,
        tag_ability: row.get(12)?,
        contrast_surface: row.get(13)?,
        contrast_truth: row.get(14)?,
        contrast_reveal: row.get(15)?,
        core_trauma: row.get(16)?,
        bottom_line: row.get(17)?,
        growth_arc: row.get(18)?,
        primary_drive: row.get(19)?,
        secondary_drive: row.get(20)?,
        function_type: row.get(21)?,
        antagonist_level: row.get(22)?,
        core_threat: row.get(23)?,
        appearance: row.get(24)?,
        voice_catchphrase: row.get(25)?,
        voice_samples: row.get(26)?,
        signature_gesture: row.get(27)?,
        signature_prop: row.get(28)?,
        image_notes: row.get(29)?,
        family_background: row.get(30)?,
        emotional_ties: row.get(31)?,
        bond_with_protagonist: row.get(32)?,
        debut_note: row.get(33)?,
        exit_note: row.get(34)?,
        reusable: row.get::<_, i64>(35)? != 0,
        card_json: row.get(36)?,
        updated_at: row.get(37)?,
    })
}

#[derive(Debug, Clone)]
pub struct LoreEntry {
    pub id: String,
    pub project_id: String,
    pub entry_type: String,
    pub title: String,
    pub content: String,
    pub meta_json: String,
}

#[derive(Debug, Clone)]
pub struct WorldbuildState {
    pub project_id: String,
    pub status: String,
    pub progress_json: String,
}

#[derive(Debug, Clone)]
pub struct EventRow {
    pub id: String,
    pub project_id: String,
    pub scene_id: Option<String>,
    pub timestamp: String,
    pub description: String,
}

#[derive(Debug, Clone)]
pub struct CraftSnippet {
    pub craft_id: String,
    /// 种类标签：writing_style / shuangdian / character / foreshadowing
    pub craft_type: String,
    pub title: String,
    pub content: String,
    pub version: i64,
    pub source_path: String,
}

#[derive(Debug, Clone)]
pub struct CraftRow {
    pub id: String,
    pub project_id: String,
    pub craft_type: String,
    pub title: String,
    pub source_path: String,
    pub one_liner: String,
    pub style_path: String,
    pub prompt_block: String,
    pub profile_json: String,
    /// 样本文本（匿名化范文片段；crafts_custom 无此列，恒为空）。
    pub sample: String,
    pub sample_anchor: String,
    pub version: i64,
}

/// 技法包一行（四表同构）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CraftBundleRow {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub project_id: String,
    pub title: String,
    pub source_path: String,
    #[serde(default)]
    pub one_liner: String,
    #[serde(default)]
    pub style_path: String,
    #[serde(default)]
    pub prompt_block: String,
    #[serde(default)]
    pub profile_json: String,
    #[serde(default)]
    pub sample: String,
    #[serde(default)]
    pub sample_anchor: String,
    #[serde(default = "default_version_one")]
    pub version: i64,
}

pub(super) fn default_version_one() -> i64 {
    1
}

/// 技法包（Web 导入导出 + 快照保留）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct CraftsBundle {
    #[serde(default = "crafts_format_v1")]
    pub format: String,
    #[serde(default)]
    pub exported_at: String,
    #[serde(default)]
    pub writing_styles: Vec<CraftBundleRow>,
    #[serde(default)]
    pub shuangdian: Vec<CraftBundleRow>,
    #[serde(default)]
    pub character: Vec<CraftBundleRow>,
    #[serde(default)]
    pub foreshadowing: Vec<CraftBundleRow>,
    #[serde(default)]
    pub outline_master: Vec<CraftBundleRow>,
    #[serde(default)]
    pub outline_volume_chapter: Vec<CraftBundleRow>,
    #[serde(default)]
    pub outline_beats: Vec<CraftBundleRow>,
}

pub(super) fn crafts_format_v1() -> String {
    "xujing.crafts.v1".into()
}

pub const CRAFT_TABLES: &[(&str, &str)] = &[
    ("writing_styles", "crafts_writing_styles"),
    ("shuangdian", "crafts_shuangdian"),
    ("character", "crafts_character"),
    ("foreshadowing", "crafts_foreshadowing"),
    ("outline_master", "crafts_outline_master"),
    ("outline_volume_chapter", "crafts_outline_volume_chapter"),
    ("outline_beats", "crafts_outline_beats"),
];

/// 当前 agent 是否为该技法种类的「主人」（主人注入完整 profile_json）。
/// body 生成侧一律简述（prompt_block）；完整 Profile 由 body_audit 单独注入。
/// polish 吃文风/细纲完整 Profile（润色对齐技法）。
pub fn agent_owns_craft(agent_id: &str, craft_type: &str) -> bool {
    match craft_type {
        "character" => agent_id == "character",
        "shuangdian" => agent_id == "shuangdian",
        "outline_master" | "outline_volume_chapter" => agent_id == "outline",
        "writing_styles" | "outline_beats" => agent_id == "polish",
        _ => false,
    }
}

/// profile_json 是否有可注入的实质内容（空/`{}`/`null` 不算）。
pub fn profile_json_substantial(profile_json: &str) -> bool {
    let t = profile_json.trim();
    if t.is_empty() || t == "{}" || t == "null" {
        return false;
    }
    match serde_json::from_str::<serde_json::Value>(t) {
        Ok(serde_json::Value::Object(o)) => !o.is_empty(),
        Ok(serde_json::Value::Array(a)) => !a.is_empty(),
        Ok(serde_json::Value::String(s)) => !s.trim().is_empty(),
        Ok(serde_json::Value::Null) => false,
        Ok(_) => true,
        Err(_) => true,
    }
}

/// 按 agent 选择注入正文：主人且有实质 profile → 完整 profile；否则 prompt_block / one_liner。
pub fn craft_body_for_agent(
    agent_id: &str,
    craft_type: &str,
    prompt_block: &str,
    profile_json: &str,
    one_liner: &str,
) -> String {
    if agent_owns_craft(agent_id, craft_type) && profile_json_substantial(profile_json) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(profile_json) {
            return serde_json::to_string_pretty(&v).unwrap_or_else(|_| profile_json.to_string());
        }
        return profile_json.to_string();
    }
    let brief = prompt_block.trim();
    if !brief.is_empty() {
        brief.to_string()
    } else {
        one_liner.trim().to_string()
    }
}

/// 跨线程简述（永远不用完整 profile）。
pub fn craft_brief(prompt_block: &str, one_liner: &str) -> String {
    craft_body_for_agent("", "writing_styles", prompt_block, "", one_liner)
}

/// 样本非空时追加「〔样本〕」段（锚备注可选）；空样本原样返回。
/// 技法卡 sample 为匿名化范文片段，注入时始终随行（无论 owner 与否）。
pub fn append_craft_sample(body: &str, sample: &str, sample_anchor: &str) -> String {
    let s = sample.trim();
    if s.is_empty() {
        return body.to_string();
    }
    let anchor = sample_anchor.trim();
    if anchor.is_empty() {
        format!("{body}\n〔样本〕\n{s}")
    } else {
        format!("{body}\n〔样本 · {anchor}〕\n{s}")
    }
}

/// 审计用完整档案：有实质 profile 则 pretty JSON，否则 prompt_block / one_liner。
pub fn craft_full_for_audit(prompt_block: &str, profile_json: &str, one_liner: &str) -> String {
    if profile_json_substantial(profile_json) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(profile_json) {
            return serde_json::to_string_pretty(&v).unwrap_or_else(|_| profile_json.to_string());
        }
        return profile_json.to_string();
    }
    craft_brief(prompt_block, one_liner)
}

#[derive(Debug, Clone)]
pub struct OutputRow {
    pub id: String,
    pub project_id: String,
    pub scene_id: Option<String>,
    pub narrative: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct UsageRow {
    pub id: String,
    pub model: String,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct UsageSummary {
    pub call_count: usize,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
}

#[derive(Debug, Clone)]
pub struct CharacterWithState {
    pub character: Character,
    pub current_state: String,
    pub scene_id: Option<String>,
    pub label: String,
    pub source_chapter_no: Option<i64>,
}

pub struct ProjectRepo<'a> {
    pub(crate) conn: &'a Connection,
}


mod project_scene;
mod character;
mod lore;
mod crafts;
mod outputs;
mod commit;

pub(super) fn resolve_character_id(
    repo: &ProjectRepo<'_>,
    project_id: &str,
    payload: &serde_json::Value,
) -> Result<String, DbError> {
    // 兼容 id / character_id（模型常照搬表列名）
    if let Some(id) = payload
        .get("id")
        .or_else(|| payload.get("character_id"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        return Ok(id.to_string());
    }
    if let Some(name) = payload
        .get("name")
        .or_else(|| payload.get("character"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        // name 里塞 UUID 时直接当 id（模板曾写「角色名或 id」）
        if Uuid::parse_str(name).is_ok() {
            return Ok(name.to_string());
        }
        return repo
            .find_character_by_name(project_id, name)?
            .map(|c| c.id)
            .ok_or_else(|| DbError::NotFound(format!("character {name}")));
    }
    Err(DbError::NotFound("character id/name".into()))
}

/// 建设定详实入库：正文去空白后至少 80 字，否则跳过并记 warning。
pub(super) const MIN_WORLDBUILD_BODY_CHARS: usize = 80;

pub(super) fn count_non_ws_chars(s: &str) -> usize {
    s.chars().filter(|c| !c.is_whitespace()).count()
}

/// 建设定写回专用：lore/character/scene upsert 正文过短则拒绝。
pub(super) fn worldbuild_body_guard(change: &StateChange) -> Result<(), String> {
    let entity = change.entity.to_ascii_lowercase();
    let action = change.action.to_ascii_lowercase();
    match (entity.as_str(), action.as_str()) {
        ("lore_entry", "upsert") => {
            let content = change
                .payload
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let n = count_non_ws_chars(content);
            if n < MIN_WORLDBUILD_BODY_CHARS {
                return Err(format!(
                    "lore_entry.content 过短（有效 {n} 字，至少 {MIN_WORLDBUILD_BODY_CHARS} 字），已跳过以免一句话入库"
                ));
            }
        }
        ("character", "upsert") => {
            crate::character_card::character_body_substantial(
                &change.payload,
                MIN_WORLDBUILD_BODY_CHARS,
            )?;
        }
        ("scene", "upsert") | ("scene", "update_description") => {
            let desc = change
                .payload
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or(change.summary.as_str());
            let n = count_non_ws_chars(desc);
            if n < MIN_WORLDBUILD_BODY_CHARS {
                return Err(format!(
                    "scene.description 过短（有效 {n} 字，至少 {MIN_WORLDBUILD_BODY_CHARS} 字），已跳过以免一句话入库"
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_db;
    use tempfile::tempdir;
    use xujing_core::{StateChange, StateChanges};

    #[test]
    fn create_project_with_scene_and_character() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("p.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试作", dir.path().to_str().unwrap())
            .unwrap();
        let s = repo
            .insert_scene(&p.id, "开场", "破晓的酒馆")
            .unwrap();
        let c = repo
            .insert_character(&p.id, "艾伦", "主角", "流浪剑客")
            .unwrap();
        assert!(!s.id.is_empty());
        assert_eq!(c.name, "艾伦");
        assert_eq!(repo.list_scenes(&p.id).unwrap().len(), 1);
    }

    #[test]
    fn commit_pending_applies_whitelist() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("p.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试作", dir.path().to_str().unwrap())
            .unwrap();
        let s = repo.insert_scene(&p.id, "酒馆", "嘈杂的厅堂").unwrap();
        let _c = repo
            .insert_character(&p.id, "艾伦", "主角", "")
            .unwrap();

        let mut pending = PendingWriteback::new(
            "艾伦推门而入。",
            StateChanges {
                changes: vec![
                    StateChange {
                        entity: "event".into(),
                        action: "append".into(),
                        summary: "艾伦进入酒馆".into(),
                        payload: serde_json::json!({"description": "艾伦进入酒馆"}),
                    },
                    StateChange {
                        entity: "character".into(),
                        action: "update_state".into(),
                        summary: "艾伦在酒馆".into(),
                        payload: serde_json::json!({"name": "艾伦", "state": "坐在角落"}),
                    },
                    StateChange {
                        entity: "unknown".into(),
                        action: "noop".into(),
                        summary: "应跳过".into(),
                        payload: serde_json::json!({}),
                    },
                ],
                warnings: Vec::new(),
            },
        );

        let result = repo
            .commit_pending(&p.id, &mut pending, Some(&s.id))
            .unwrap();
        assert!(pending.committed);
        assert_eq!(result.applied, 2);
        assert_eq!(result.skipped, 1);
        assert_eq!(repo.count_outputs(&p.id).unwrap(), 1);
        assert_eq!(repo.list_recent_events(&p.id, 10).unwrap().len(), 1);
        let with_state = repo.list_characters_with_state(&p.id).unwrap();
        assert_eq!(with_state[0].current_state, "坐在角落");
    }

    #[test]
    fn craft_upsert_and_lookup() {
        use xujing_core::WritingStyleCraft;

        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("p.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试作", dir.path().to_str().unwrap())
            .unwrap();

        let n = repo
            .commit_craft_updates(
                &p.id,
                &WritingStyleCraft {
                    title: "夜色".into(),
                    source_path: "extractor/night.txt".into(),
                    one_liner: "克制感官".into(),
                    style_path: "克制留白型".into(),
                    prompt_block: "v1 内容".into(),
                    profile_json: "{}".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(n, 1);

        let n2 = repo
            .commit_craft_updates(
                &p.id,
                &WritingStyleCraft {
                    title: "夜色".into(),
                    source_path: "extractor/night.txt".into(),
                    one_liner: "克制感官".into(),
                    style_path: "克制留白型".into(),
                    prompt_block: "v2 最新".into(),
                    profile_json: "{}".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(n2, 1);

        let crafts = repo.list_crafts(&p.id).unwrap();
        assert_eq!(crafts.len(), 1);
        assert_eq!(crafts[0].prompt_block, "v2 最新");
        assert_eq!(crafts[0].version, 2);

        repo.commit_craft_updates(
            &p.id,
            &WritingStyleCraft {
                title: "短句对切".into(),
                source_path: "extractor/other.txt".into(),
                one_liner: "".into(),
                style_path: "".into(),
                prompt_block: "两人对答宜短促。".into(),
                profile_json: "{}".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let found = repo.lookup_crafts(&p.id, "短句").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "短句对切");
    }

    #[test]
    fn crafts_custom_upsert_by_source_title() {
        use xujing_core::{CraftExtractKind, CraftProfileRow};

        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("p.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试作", dir.path().to_str().unwrap())
            .unwrap();

        let row = CraftProfileRow {
            title: "对话节奏".into(),
            source_path: "extractor/a.txt".into(),
            one_liner: r#"{"max_chapters":3}"#.into(),
            style_path: "分析前三章对话节奏".into(),
            prompt_block: "冲突升级靠对白断句".into(),
            profile_json: r#"{"summary":"节奏紧"}"#.into(),
            ..Default::default()
        };
        assert_eq!(
            repo.commit_craft_kind(CraftExtractKind::Custom, &p.id, &row)
                .unwrap(),
            1
        );
        let again = CraftProfileRow {
            prompt_block: "覆盖后的简述".into(),
            ..row.clone()
        };
        assert_eq!(
            repo.commit_craft_kind(CraftExtractKind::Custom, &p.id, &again)
                .unwrap(),
            1
        );
        let list = repo.list_crafts_custom(&p.id, 10).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(
            list[0].get("prompt_block").and_then(|v| v.as_str()),
            Some("覆盖后的简述")
        );
        let found = repo.lookup_crafts(&p.id, "custom").unwrap();
        assert!(found.iter().any(|c| c.craft_type == "custom"));
    }

    #[test]
    fn purge_placeholders_keeps_real_rows() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("p.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试作", dir.path().to_str().unwrap())
            .unwrap();
        repo.insert_scene_ex(&p.id, "开场", "故事开始的地方", true)
            .unwrap();
        repo.insert_character_ex(&p.id, "主角", "protagonist", "待塑造", true)
            .unwrap();
        repo.insert_scene(&p.id, "酒馆", "真实场景").unwrap();
        repo.insert_character(&p.id, "艾伦", "剑客", "正式角色")
            .unwrap();
        let (sc, ch) = repo.purge_placeholders(&p.id).unwrap();
        assert_eq!(sc, 1);
        assert_eq!(ch, 1);
        let scenes = repo.list_scenes(&p.id).unwrap();
        let chars = repo.list_characters(&p.id).unwrap();
        assert_eq!(scenes.len(), 1);
        assert_eq!(scenes[0].name, "酒馆");
        assert_eq!(chars.len(), 1);
        assert_eq!(chars[0].name, "艾伦");
    }

    #[test]
    fn purge_example_crafts_and_bundle_roundtrip() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("p.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试作", dir.path().to_str().unwrap())
            .unwrap();
        repo.commit_craft_updates(
            &p.id,
            &xujing_core::WritingStyleCraft {
                title: "示例·开场定调".into(),
                source_path: "extractor/ex.txt".into(),
                one_liner: "".into(),
                style_path: "".into(),
                prompt_block: "示例内容".into(),
                profile_json: "{}".into(),
                ..Default::default()
            },
        )
        .unwrap();
        repo.commit_craft_updates(
            &p.id,
            &xujing_core::WritingStyleCraft {
                title: "真·短句对切".into(),
                source_path: "extractor/real.txt".into(),
                one_liner: "".into(),
                style_path: "".into(),
                prompt_block: "真内容".into(),
                profile_json: "{}".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let n = repo.purge_example_crafts(&p.id).unwrap();
        assert_eq!(n, 1);
        let crafts = repo.list_crafts(&p.id).unwrap();
        assert_eq!(crafts.len(), 1);
        assert_eq!(crafts[0].title, "真·短句对切");

        let bundle = repo.export_all_crafts().unwrap();
        assert_eq!(bundle.writing_styles.len(), 1);
        // 模拟快照带回示例：再插入一条示例
        repo.commit_craft_updates(
            &p.id,
            &xujing_core::WritingStyleCraft {
                title: "示例·开场定调".into(),
                source_path: "extractor/ex2.txt".into(),
                one_liner: "".into(),
                style_path: "".into(),
                prompt_block: "又回来了".into(),
                profile_json: "{}".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(repo.list_crafts(&p.id).unwrap().len(), 2);
        repo.replace_all_crafts(&bundle).unwrap();
        let after = repo.list_crafts(&p.id).unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].title, "真·短句对切");
        assert_eq!(after[0].prompt_block, "真内容");
    }

    #[test]
    fn commit_worldbuild_pending_no_output() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("p.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试作", dir.path().to_str().unwrap())
            .unwrap();
        repo.insert_scene_ex(&p.id, "开场", "占位", true).unwrap();

        let mut pending = PendingWriteback::new(
            "设定对话（不应写入 outputs）",
            StateChanges {
                changes: vec![
                    StateChange {
                        entity: "lore_entry".into(),
                        action: "upsert".into(),
                        summary: "世界规则".into(),
                        payload: serde_json::json!({
                            "entry_type": "world_rule",
                            "title": "魔法守恒",
                            "content": "魔力总量守恒：施法只能转移或转化既有魔力，不可凭空创造。破例者会触发反噬，按越权量折损寿命或灵根。此规则限制主角开局刷资源，迫使其争夺存量与通道，制造外部冲突。"
                        }),
                    },
                    StateChange {
                        entity: "scene".into(),
                        action: "upsert".into(),
                        summary: "开场".into(),
                        payload: serde_json::json!({
                            "name": "开场",
                            "description": "破晓的要塞外墙下，征召鼓声催促难民入城。主角在验灵关口被当场识破假身份，守军拔刀逼近；若不交出证件就会被押入地牢。激励事件由此触发，不是风景说明，而是把主角立刻推入与守城秩序的冲突。"
                        }),
                    },
                ],
                warnings: Vec::new(),
            },
        );

        let result = repo
            .commit_worldbuild_pending(&p.id, &mut pending, None)
            .unwrap();
        assert!(pending.committed);
        assert_eq!(result.applied, 2);
        assert_eq!(repo.count_outputs(&p.id).unwrap(), 0);
        assert_eq!(repo.count_lore_entries(&p.id, Some("world_rule")).unwrap(), 1);
        let scenes = repo.list_scenes(&p.id).unwrap();
        assert!(!scenes[0].is_placeholder);
        assert!(scenes[0].description.contains("要塞"));
    }

    #[test]
    fn commit_worldbuild_skips_short_body() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("p.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试作", dir.path().to_str().unwrap())
            .unwrap();

        let long_rule = "魔力总量守恒：施法只能转移或转化既有魔力，不可凭空创造。破例者会触发反噬，按越权量折损寿命或灵根。此规则限制主角开局刷资源，迫使其争夺存量与通道，制造外部冲突。";
        let mut pending = PendingWriteback::new(
            "确认写入",
            StateChanges {
                changes: vec![
                    StateChange {
                        entity: "lore_entry".into(),
                        action: "upsert".into(),
                        summary: "太短".into(),
                        payload: serde_json::json!({
                            "entry_type": "world_rule",
                            "title": "短规则",
                            "content": "魔力不灭"
                        }),
                    },
                    StateChange {
                        entity: "character".into(),
                        action: "upsert".into(),
                        summary: "短角色".into(),
                        payload: serde_json::json!({
                            "name": "艾伦",
                            "role": "主角",
                            "description": "少年"
                        }),
                    },
                    StateChange {
                        entity: "lore_entry".into(),
                        action: "upsert".into(),
                        summary: "够长".into(),
                        payload: serde_json::json!({
                            "entry_type": "world_rule",
                            "title": "魔法守恒",
                            "content": long_rule
                        }),
                    },
                ],
                warnings: Vec::new(),
            },
        );

        let result = repo
            .commit_worldbuild_pending(&p.id, &mut pending, None)
            .unwrap();
        assert!(pending.committed);
        assert_eq!(result.applied, 1);
        assert_eq!(result.skipped, 2);
        assert!(result.warnings.iter().any(|w| w.contains("过短")));
        assert_eq!(repo.count_lore_entries(&p.id, Some("world_rule")).unwrap(), 1);
        assert!(repo.find_character_by_name(&p.id, "艾伦").unwrap().is_none());
    }

    #[test]
    fn craft_body_for_agent_owns_full_profile() {
        let profile = r#"{"dimensions":["打脸"],"density":3}"#;
        let prompt = "简述：打脸节奏";
        let full = craft_body_for_agent("character", "character", prompt, profile, "一行");
        assert!(full.contains("dimensions"), "主人应拿到完整 profile: {full}");
        assert!(full.contains("打脸"));

        let brief = craft_body_for_agent("outline", "character", prompt, profile, "一行");
        assert_eq!(brief, prompt);

        let empty_profile = craft_body_for_agent("character", "character", prompt, "{}", "一行");
        assert_eq!(empty_profile, prompt);

        let style_full = craft_body_for_agent(
            "body",
            "writing_styles",
            "文风简述",
            r#"{"tone":"cold","anti_ai_markers":["断句长"]}"#,
            "",
        );
        assert_eq!(
            style_full, "文风简述",
            "body 生成侧只拿文风简述: {style_full}"
        );

        let style_polish = craft_body_for_agent(
            "polish",
            "writing_styles",
            "文风简述",
            r#"{"tone":"cold","anti_ai_markers":["断句长"]}"#,
            "",
        );
        assert!(
            style_polish.contains("anti_ai_markers"),
            "polish 应拿文风完整 Profile: {style_polish}"
        );

        let beats_polish = craft_body_for_agent(
            "polish",
            "outline_beats",
            "细纲简述",
            r#"{"beat_density":"紧"}"#,
            "",
        );
        assert!(
            beats_polish.contains("beat_density"),
            "polish 应拿细纲完整 Profile: {beats_polish}"
        );

        let style_brief = craft_body_for_agent(
            "outline",
            "writing_styles",
            "文风简述",
            r#"{"tone":"cold"}"#,
            "",
        );
        assert_eq!(style_brief, "文风简述");

        let sd_body = craft_body_for_agent("body", "shuangdian", prompt, profile, "一行");
        assert_eq!(sd_body, prompt, "body 生成侧只拿爽点简述: {sd_body}");
        let sd_owner = craft_body_for_agent("shuangdian", "shuangdian", prompt, profile, "一行");
        assert!(
            sd_owner.contains("dimensions"),
            "shuangdian 线程应拿到完整 profile: {sd_owner}"
        );
        let sd_outline = craft_body_for_agent("outline", "shuangdian", prompt, profile, "一行");
        assert_eq!(sd_outline, prompt);
    }

    #[test]
    fn list_craft_snippets_depth_by_agent() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("p.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试作", dir.path().to_str().unwrap())
            .unwrap();

        repo.commit_craft_kind(
            CraftExtractKind::Character,
            &p.id,
            &CraftProfileRow {
                title: "人设技法".into(),
                source_path: "extractor/char.txt".into(),
                one_liner: "一行人设".into(),
                style_path: "".into(),
                prompt_block: "人物简述块".into(),
                profile_json: r#"{"support_archetypes":["军师"],"trait_stability":"稳"}"#.into(),
                ..Default::default()
            },
        )
        .unwrap();

        let for_char = repo
            .list_craft_snippets_for_agent(&p.id, "character", 10)
            .unwrap();
        assert_eq!(for_char.len(), 1);
        assert!(
            for_char[0].content.contains("support_archetypes"),
            "character 线程应注入 profile: {}",
            for_char[0].content
        );

        let for_outline = repo
            .list_craft_snippets_for_agent(&p.id, "outline", 10)
            .unwrap();
        assert_eq!(for_outline.len(), 1);
        assert_eq!(for_outline[0].content, "人物简述块");

        let row = repo
            .latest_craft_row(CraftExtractKind::Character, &p.id)
            .unwrap()
            .expect("row");
        let dedicated = craft_body_for_agent(
            "character",
            "character",
            &row.prompt_block,
            &row.profile_json,
            &row.one_liner,
        );
        assert!(dedicated.contains("support_archetypes"));
        assert_eq!(
            craft_brief(&row.prompt_block, &row.one_liner),
            "人物简述块"
        );

        repo.commit_craft_kind(
            CraftExtractKind::WritingStyle,
            &p.id,
            &CraftProfileRow {
                title: "文风技法".into(),
                source_path: "extractor/style.txt".into(),
                one_liner: "一行文风".into(),
                style_path: "".into(),
                prompt_block: "文风简述块".into(),
                profile_json: r#"{"tone":"cold","anti_ai_markers":["断句长"]}"#.into(),
                ..Default::default()
            },
        )
        .unwrap();
        repo.commit_craft_kind(
            CraftExtractKind::Shuangdian,
            &p.id,
            &CraftProfileRow {
                title: "爽点技法".into(),
                source_path: "extractor/sd.txt".into(),
                one_liner: "一行爽点".into(),
                style_path: "".into(),
                prompt_block: "爽点简述块".into(),
                profile_json: r#"{"dimensions":["打脸"],"density_rules":{}}"#.into(),
                ..Default::default()
            },
        )
        .unwrap();

        let for_body = repo
            .list_craft_snippets_for_agent(&p.id, "body", 10)
            .unwrap();
        assert!(
            for_body
                .iter()
                .any(|c| c.craft_type == "writing_styles" && c.content == "文风简述块"),
            "body crafts_block 应仅含文风简述: {:?}",
            for_body
                .iter()
                .map(|c| (&c.craft_type, c.content.chars().take(40).collect::<String>()))
                .collect::<Vec<_>>()
        );
        assert!(
            for_body.iter().all(|c| c.craft_type != "shuangdian"),
            "body crafts_block 不应含爽点（走专用槽）: {:?}",
            for_body.iter().map(|c| &c.craft_type).collect::<Vec<_>>()
        );
        let sd_for_body = craft_body_for_agent(
            "body",
            "shuangdian",
            "爽点简述块",
            r#"{"dimensions":["打脸"],"density_rules":{}}"#,
            "一行爽点",
        );
        assert_eq!(
            sd_for_body, "爽点简述块",
            "body 专用槽应拿爽点简述: {sd_for_body}"
        );

        let for_polish = repo
            .list_craft_snippets_for_agent(&p.id, "polish", 10)
            .unwrap();
        assert!(
            for_polish
                .iter()
                .any(|c| c.craft_type == "writing_styles" && c.content.contains("anti_ai_markers")),
            "polish 应拿文风完整 Profile: {:?}",
            for_polish
                .iter()
                .map(|c| (&c.craft_type, c.content.chars().take(60).collect::<String>()))
                .collect::<Vec<_>>()
        );
        assert!(
            for_polish.iter().all(|c| matches!(
                c.craft_type.as_str(),
                "writing_styles" | "outline_beats"
            )),
            "polish 技法仅文风+细纲: {:?}",
            for_polish.iter().map(|c| &c.craft_type).collect::<Vec<_>>()
        );
        assert!(
            for_polish.iter().all(|c| c.craft_type != "shuangdian"
                && c.craft_type != "character"),
            "polish 不应含人物/爽点技法"
        );
    }

    /// sample/sample_anchor：upsert 写入 → latest/audit 读回含样本；空样本不注入。
    #[test]
    fn craft_sample_roundtrip() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("p.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试作", dir.path().to_str().unwrap())
            .unwrap();
        let row = xujing_core::CraftProfileRow {
            title: "文风卡".into(),
            source_path: "extractor/ref.txt".into(),
            one_liner: "短句冷峻".into(),
            prompt_block: "节奏快，对白短。".into(),
            sample: "他数到三，门外没了声。".into(),
            sample_anchor: "原作第2章".into(),
            ..Default::default()
        };
        repo.upsert_craft_profile(
            xujing_core::CraftExtractKind::WritingStyle,
            &p.id,
            &row,
        )
        .unwrap();
        let latest = repo
            .latest_craft_row(xujing_core::CraftExtractKind::WritingStyle, &p.id)
            .unwrap()
            .expect("应有技法行");
        assert_eq!(latest.sample, "他数到三，门外没了声。");
        assert_eq!(latest.sample_anchor, "原作第2章");
        let with_sample =
            append_craft_sample(&latest.prompt_block, &latest.sample, &latest.sample_anchor);
        assert!(with_sample.contains("〔样本 · 原作第2章〕"), "got {with_sample}");
        assert!(with_sample.contains("他数到三"));
        // 空样本原样返回
        assert_eq!(append_craft_sample("正文", "", ""), "正文");
        // 审计完整块也带样本
        let audit_block = repo.render_body_audit_crafts_full(&p.id).unwrap();
        assert!(audit_block.contains("〔样本 · 原作第2章〕"), "got {audit_block}");
    }

    /// atmosphere/time：upsert_scene_full 写入 → list_scenes 读回；空锚不报错。
    #[test]
    fn scene_atmosphere_time_roundtrip() {
        let dir = tempdir().unwrap();
        let conn = open_db(&dir.path().join("p.db")).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("试作", dir.path().to_str().unwrap())
            .unwrap();
        repo.upsert_scene_full(&p.id, "开场", "城南旧当铺", "雨后青苔味，柜台灯昏黄", "入夜", None)
            .unwrap();
        let scenes = repo.list_scenes(&p.id).unwrap();
        assert_eq!(scenes.len(), 1);
        assert_eq!(scenes[0].atmosphere, "雨后青苔味，柜台灯昏黄");
        assert_eq!(scenes[0].time, "入夜");
        // 覆盖更新（同名 upsert）改氛围
        repo.upsert_scene_full(&p.id, "开场", "城南旧当铺", "灯灭了一半", "子时", None)
            .unwrap();
        let after = repo.list_scenes(&p.id).unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].atmosphere, "灯灭了一半");
        assert_eq!(after[0].time, "子时");
        // 旧 upsert_scene 不清锚
        repo.upsert_scene(&p.id, "开场", "城南旧当铺改", None).unwrap();
        let kept = repo.list_scenes(&p.id).unwrap();
        assert_eq!(kept[0].atmosphere, "灯灭了一半", "旧 upsert 不应清空锚");
    }
}
