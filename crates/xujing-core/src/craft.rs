//! 叙事技法人库候选（对齐 PendingWriteback UX）。

use serde::{Deserialize, Serialize};

/// 技法提取种类（与 crafts_* 表 / extract strategy 一一对应）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CraftExtractKind {
    #[default]
    WritingStyle,
    OutlineMaster,
    OutlineVolumeChapter,
    OutlineBeats,
    Character,
    Shuangdian,
    /// 自定义技法笔记 → crafts_custom（无强制 schema）
    Custom,
    /// 段落效果 → 本机全局库 `~/.xujing/global_crafts.db`（不写项目 crafts_*）
    ParagraphEffect,
    /// 章纲技法（章主旨/内容类型）→ 全局库 domain=chapter_outline
    ChapterOutline,
    /// 世界观骨架（一书一卡）→ 全局库 domain=worldview
    Worldview,
    /// 人物案例（类型化角色卡，去专名）→ 全局库 domain=character_case
    CharacterCase,
    /// 爽点技法（按类型归并的去专名爽点卡）→ 全局库 domain=shuangdian
    ShuangdianCase,
    /// 卷纲技法（卷结构/节奏/冲突/铺垫钩子等）→ 全局库 domain=volume_outline
    VolumeOutline,
    /// 文风技法（一书一文风指纹卡）→ 全局库 domain=writing_style（≠ 项目 `/extract writing_style`）
    WritingStyleCase,
    /// 伏笔节奏技法（同族并卡）→ 全局库 domain=foreshadowing
    Foreshadowing,
    /// 剧情循环技法（循环单元/螺旋上升/噱头看点翻新）→ 全局库 domain=plot_loop
    PlotLoop,
}

impl CraftExtractKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WritingStyle => "writing_style",
            Self::OutlineMaster => "outline_master",
            Self::OutlineVolumeChapter => "outline_volume_chapter",
            Self::OutlineBeats => "outline_beats",
            Self::Character => "character",
            Self::Shuangdian => "shuangdian",
            Self::Custom => "custom",
            Self::ParagraphEffect => "paragraph_effect",
            Self::ChapterOutline => "chapter_outline",
            Self::Worldview => "worldview",
            Self::CharacterCase => "character_case",
            Self::ShuangdianCase => "shuangdian_case",
            Self::VolumeOutline => "volume_outline",
            Self::WritingStyleCase => "writing_style_case",
            Self::Foreshadowing => "foreshadowing",
            Self::PlotLoop => "plot_loop",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::WritingStyle => "文风",
            Self::OutlineMaster => "总纲技法",
            Self::OutlineVolumeChapter => "卷章大纲技法",
            Self::OutlineBeats => "细纲技法",
            Self::Character => "人物塑造",
            Self::Shuangdian => "爽点",
            Self::Custom => "自定义技法",
            Self::ParagraphEffect => "段落效果",
            Self::ChapterOutline => "章纲技法",
            Self::Worldview => "世界观",
            Self::CharacterCase => "人物案例",
            Self::ShuangdianCase => "爽点技法",
            Self::VolumeOutline => "卷纲技法",
            Self::WritingStyleCase => "文风技法",
            Self::Foreshadowing => "伏笔技法",
            Self::PlotLoop => "剧情循环技法",
        }
    }

    pub fn table(self) -> &'static str {
        match self {
            Self::WritingStyle => "crafts_writing_styles",
            Self::OutlineMaster => "crafts_outline_master",
            Self::OutlineVolumeChapter => "crafts_outline_volume_chapter",
            Self::OutlineBeats => "crafts_outline_beats",
            Self::Character => "crafts_character",
            Self::Shuangdian => "crafts_shuangdian",
            Self::Custom => "crafts_custom",
            // 全局库，无项目表
            Self::ParagraphEffect
            | Self::ChapterOutline
            | Self::Worldview
            | Self::CharacterCase
            | Self::ShuangdianCase
            | Self::VolumeOutline
            | Self::WritingStyleCase
            | Self::Foreshadowing
            | Self::PlotLoop => {
                ""
            }
        }
    }

    /// 是否写入项目 `world.db` 的 crafts_*（全局品类返回 false）。
    pub fn writes_project_craft(self) -> bool {
        !matches!(
            self,
            Self::ParagraphEffect
                | Self::ChapterOutline
                | Self::Worldview
                | Self::CharacterCase
                | Self::ShuangdianCase
                | Self::VolumeOutline
                | Self::WritingStyleCase
                | Self::Foreshadowing
                | Self::PlotLoop
        )
    }

    /// 是否写入本机 `global_crafts.db`。
    pub fn writes_global_craft(self) -> bool {
        matches!(
            self,
            Self::ParagraphEffect
                | Self::ChapterOutline
                | Self::Worldview
                | Self::CharacterCase
                | Self::ShuangdianCase
                | Self::VolumeOutline
                | Self::WritingStyleCase
                | Self::Foreshadowing
                | Self::PlotLoop
        )
    }

    pub fn strategy_name(self) -> &'static str {
        match self {
            Self::WritingStyle => "extractor_writing_style",
            Self::OutlineMaster => "extractor_outline_master",
            Self::OutlineVolumeChapter => "extractor_outline_volume_chapter",
            Self::OutlineBeats => "extractor_outline_beats",
            Self::Character => "extractor_character",
            Self::Shuangdian => "extractor_shuangdian",
            Self::Custom => "extractor_custom",
            Self::ParagraphEffect => "extractor_paragraph_effect",
            Self::ChapterOutline => "extractor_chapter_outline",
            Self::Worldview => "extractor_worldview",
            Self::CharacterCase => "extractor_character_case",
            Self::ShuangdianCase => "extractor_shuangdian_case",
            Self::VolumeOutline => "extractor_volume_outline",
            Self::WritingStyleCase => "extractor_writing_style_case",
            Self::Foreshadowing => "extractor_foreshadowing",
            Self::PlotLoop => "extractor_plot_loop",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "" | "writing_style" | "style" | "ws" => Some(Self::WritingStyle),
            "outline_master" | "master" => Some(Self::OutlineMaster),
            "outline_volume_chapter" | "volume_chapter" | "vc" => {
                Some(Self::OutlineVolumeChapter)
            }
            "outline_beats" | "beats" => Some(Self::OutlineBeats),
            "character" | "char" | "chars" | "renwu" => Some(Self::Character),
            "shuangdian" | "sd" | "爽点" => Some(Self::Shuangdian),
            "custom" | "adhoc" | "自由" | "自定义" => Some(Self::Custom),
            "paragraph_effect" | "pe" | "段效" | "段落效果" => Some(Self::ParagraphEffect),
            "chapter_outline" | "co" | "章纲" | "章纲技法" => Some(Self::ChapterOutline),
            "worldview" | "wv" | "世界观" => Some(Self::Worldview),
            "character_case" | "cc" | "角色案例" | "人物案例" => Some(Self::CharacterCase),
            "shuangdian_case" | "sdc" | "爽点技法" => Some(Self::ShuangdianCase),
            "volume_outline" | "vo" | "卷纲" | "卷纲技法" => Some(Self::VolumeOutline),
            "writing_style_case" | "wsg" | "文风技法" => Some(Self::WritingStyleCase),
            "foreshadowing" | "fh" | "伏笔" | "伏笔技法" => Some(Self::Foreshadowing),
            "plot_loop" | "pl" | "循环" | "剧情循环" | "循环技法" => Some(Self::PlotLoop),
            _ => None,
        }
    }

    /// 人物/爽点/卷纲等「纯技法档案」：去专名只严排 Profile，确认摘要不展示抽样原作。
    pub fn is_pure_technique_profile(self) -> bool {
        matches!(
            self,
            Self::Character
                | Self::Shuangdian
                | Self::ShuangdianCase
                | Self::VolumeOutline
                | Self::Foreshadowing
                | Self::PlotLoop
        )
    }
}

/// 技法档案一行（各 crafts_* 表同构；一源一行）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct CraftProfileRow {
    pub title: String,
    pub source_path: String,
    #[serde(default)]
    pub one_liner: String,
    #[serde(default)]
    pub style_path: String,
    #[serde(default)]
    pub prompt_block: String,
    /// 完整 Profile JSON 字符串。
    #[serde(default)]
    pub profile_json: String,
    /// 样本文本（匿名化范文片段；空则不注入）。
    #[serde(default)]
    pub sample: String,
    /// 样本来源锚（原作名/章节定位等备注）。
    #[serde(default)]
    pub sample_anchor: String,
}

/// 兼容旧名。
pub type WritingStyleCraft = CraftProfileRow;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PendingCraftUpdate {
    #[serde(default)]
    pub kind: CraftExtractKind,
    /// 待写入档案；兼容旧字段名 `writing_style`。
    #[serde(default, alias = "writing_style")]
    pub row: Option<CraftProfileRow>,
    pub source_path: String,
    #[serde(default)]
    pub committed: bool,
}

impl Default for PendingCraftUpdate {
    fn default() -> Self {
        Self {
            kind: CraftExtractKind::WritingStyle,
            row: None,
            source_path: String::new(),
            committed: false,
        }
    }
}

impl PendingCraftUpdate {
    pub fn new(
        kind: CraftExtractKind,
        row: CraftProfileRow,
        source_path: impl Into<String>,
    ) -> Self {
        let source_path = source_path.into();
        Self {
            kind,
            row: Some(row),
            source_path,
            committed: false,
        }
    }

    /// 文风快捷构造（兼容旧调用）。
    pub fn writing_style(row: CraftProfileRow, source_path: impl Into<String>) -> Self {
        Self::new(CraftExtractKind::WritingStyle, row, source_path)
    }

    pub fn is_empty(&self) -> bool {
        self.row
            .as_ref()
            .map(|w| w.prompt_block.trim().is_empty() && w.profile_json.trim().is_empty())
            .unwrap_or(true)
    }

    /// 兼容旧代码读 `writing_style`。
    pub fn writing_style_row(&self) -> Option<&CraftProfileRow> {
        self.row.as_ref()
    }
}

/// 自然语言摘要，供 TUI 确认技法人库。
pub fn craft_diff_summary(pending: &PendingCraftUpdate) -> String {
    let mut lines = Vec::new();
    lines.push("══ 技法人库确认 ══".into());
    lines.push(format!("种类：{}", pending.kind.label()));
    lines.push(format!("表：{}", pending.kind.table()));
    lines.push(format!("来源：{}", pending.source_path));
    lines.push(String::new());
    match &pending.row {
        None => lines.push("候选技法：（无）".into()),
        Some(w) => {
            lines.push(format!("候选：{}档案（1 行）", pending.kind.label()));
            lines.push(String::new());
            lines.push(format!("标题：{}", w.title));
            lines.push(format!("source_path：{}", w.source_path));
            if !w.one_liner.is_empty() {
                lines.push(format!("一句话：{}", w.one_liner));
            }
            if !w.style_path.is_empty() {
                lines.push(format!("路径：{}", w.style_path));
            }
            lines.push(String::new());
            lines.push("【写作指令 prompt_block】".into());
            let preview: String = w.prompt_block.chars().take(400).collect();
            let ellipsis = if w.prompt_block.chars().count() > 400 {
                "…"
            } else {
                ""
            };
            lines.push(format!("{preview}{ellipsis}"));
        }
    }
    lines.push(String::new());
    lines.push("操作：y/Enter 确认入库（同 source_path 将覆盖）· n/Esc 丢弃".into());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_lists_writing_style() {
        let p = PendingCraftUpdate::writing_style(
            CraftProfileRow {
                title: "文风·克制留白".into(),
                source_path: "extractor/sample.txt".into(),
                one_liner: "短句感官".into(),
                style_path: "克制留白型".into(),
                prompt_block: "用光影与静默暗示张力。".into(),
                profile_json: "{}".into(),
                sample: String::new(),
                sample_anchor: String::new(),
            },
            "extractor/sample.txt",
        );
        let s = craft_diff_summary(&p);
        assert!(s.contains("文风·克制留白"));
        assert!(s.contains("extractor/sample.txt"));
        assert!(s.contains("y/Enter"));
    }

    #[test]
    fn parse_kind_aliases() {
        assert_eq!(
            CraftExtractKind::parse("master"),
            Some(CraftExtractKind::OutlineMaster)
        );
        assert_eq!(
            CraftExtractKind::parse("vc"),
            Some(CraftExtractKind::OutlineVolumeChapter)
        );
        assert_eq!(
            CraftExtractKind::parse("beats"),
            Some(CraftExtractKind::OutlineBeats)
        );
        assert_eq!(
            CraftExtractKind::parse("character"),
            Some(CraftExtractKind::Character)
        );
        assert_eq!(
            CraftExtractKind::parse("char"),
            Some(CraftExtractKind::Character)
        );
        assert_eq!(
            CraftExtractKind::parse("shuangdian"),
            Some(CraftExtractKind::Shuangdian)
        );
        assert_eq!(
            CraftExtractKind::parse("sd"),
            Some(CraftExtractKind::Shuangdian)
        );
        assert_eq!(
            CraftExtractKind::parse("custom"),
            Some(CraftExtractKind::Custom)
        );
        assert_eq!(
            CraftExtractKind::parse("自定义"),
            Some(CraftExtractKind::Custom)
        );
assert_eq!(
            CraftExtractKind::parse("adhoc"),
            Some(CraftExtractKind::Custom)
        );
        assert_eq!(
            CraftExtractKind::parse("pe"),
            Some(CraftExtractKind::ParagraphEffect)
        );
        assert_eq!(
            CraftExtractKind::parse("段效"),
            Some(CraftExtractKind::ParagraphEffect)
        );
        assert_eq!(
            CraftExtractKind::parse("co"),
            Some(CraftExtractKind::ChapterOutline)
        );
        assert_eq!(
            CraftExtractKind::parse("世界观"),
            Some(CraftExtractKind::Worldview)
        );
        assert_eq!(
            CraftExtractKind::parse("cc"),
            Some(CraftExtractKind::CharacterCase)
        );
        assert_eq!(
            CraftExtractKind::parse("sdc"),
            Some(CraftExtractKind::ShuangdianCase)
        );
        assert_eq!(
            CraftExtractKind::parse("爽点技法"),
            Some(CraftExtractKind::ShuangdianCase)
        );
        assert_eq!(
            CraftExtractKind::parse("vo"),
            Some(CraftExtractKind::VolumeOutline)
        );
        assert_eq!(
            CraftExtractKind::parse("卷纲"),
            Some(CraftExtractKind::VolumeOutline)
        );
        assert_eq!(
            CraftExtractKind::parse("wsg"),
            Some(CraftExtractKind::WritingStyleCase)
        );
        assert_eq!(
            CraftExtractKind::parse("文风技法"),
            Some(CraftExtractKind::WritingStyleCase)
        );
        assert_eq!(
            CraftExtractKind::parse("fh"),
            Some(CraftExtractKind::Foreshadowing)
        );
        assert_eq!(
            CraftExtractKind::parse("伏笔"),
            Some(CraftExtractKind::Foreshadowing)
        );
        assert_eq!(
            CraftExtractKind::parse("pl"),
            Some(CraftExtractKind::PlotLoop)
        );
        assert_eq!(
            CraftExtractKind::parse("剧情循环"),
            Some(CraftExtractKind::PlotLoop)
        );
        assert!(!CraftExtractKind::ParagraphEffect.writes_project_craft());
        assert!(CraftExtractKind::ChapterOutline.writes_global_craft());
        assert!(CraftExtractKind::Worldview.writes_global_craft());
        assert!(CraftExtractKind::CharacterCase.writes_global_craft());
        assert!(!CraftExtractKind::CharacterCase.writes_project_craft());
        assert!(CraftExtractKind::ShuangdianCase.writes_global_craft());
        assert!(!CraftExtractKind::ShuangdianCase.writes_project_craft());
        assert!(CraftExtractKind::ShuangdianCase.is_pure_technique_profile());
        assert!(CraftExtractKind::VolumeOutline.writes_global_craft());
        assert!(!CraftExtractKind::VolumeOutline.writes_project_craft());
        assert!(CraftExtractKind::VolumeOutline.is_pure_technique_profile());
        assert!(CraftExtractKind::WritingStyleCase.writes_global_craft());
        assert!(!CraftExtractKind::WritingStyleCase.writes_project_craft());
        assert!(CraftExtractKind::Foreshadowing.writes_global_craft());
        assert!(!CraftExtractKind::Foreshadowing.writes_project_craft());
        assert!(CraftExtractKind::Foreshadowing.is_pure_technique_profile());
        assert!(CraftExtractKind::PlotLoop.writes_global_craft());
        assert!(!CraftExtractKind::PlotLoop.writes_project_craft());
        assert!(CraftExtractKind::PlotLoop.is_pure_technique_profile());
        assert!(CraftExtractKind::Shuangdian.writes_project_craft());
        assert!(!CraftExtractKind::WritingStyle.writes_global_craft());
    }
}
