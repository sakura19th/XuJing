//! `/extract reverse` 种类（写 reverse 蓝本表，非世界 SSOT / 非 crafts_*）。

use serde::{Deserialize, Serialize};

/// 与 `run` 对齐的逆向 kind + 自定义。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReverseKind {
    #[default]
    WritingStyle,
    OutlineMaster,
    OutlineVolumeChapter,
    OutlineBeats,
    Character,
    Shuangdian,
    /// 自定义逆向笔记 → reverse_custom
    Custom,
}

impl ReverseKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WritingStyle => "writing_style",
            Self::OutlineMaster => "outline_master",
            Self::OutlineVolumeChapter => "outline_volume_chapter",
            Self::OutlineBeats => "outline_beats",
            Self::Character => "character",
            Self::Shuangdian => "shuangdian",
            Self::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::WritingStyle => "逆向文风",
            Self::OutlineMaster => "逆向总纲",
            Self::OutlineVolumeChapter => "逆向卷纲",
            Self::OutlineBeats => "逆向细纲",
            Self::Character => "逆向人物",
            Self::Shuangdian => "逆向爽点",
            Self::Custom => "自定义逆向",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "writing_style" | "style" | "ws" | "文风" => Some(Self::WritingStyle),
            "outline_master" | "master" | "总纲" => Some(Self::OutlineMaster),
            "outline_volume_chapter" | "volume_chapter" | "vc" | "卷章" | "卷纲" => {
                Some(Self::OutlineVolumeChapter)
            }
            "outline_beats" | "beats" | "细纲" => Some(Self::OutlineBeats),
            "character" | "char" | "chars" | "renwu" | "人物" => Some(Self::Character),
            "shuangdian" | "sd" | "爽点" => Some(Self::Shuangdian),
            "custom" | "adhoc" | "自由" | "自定义" => Some(Self::Custom),
            _ => None,
        }
    }

    /// Goal / 默认 reverse 队列（不含 custom）。
    pub fn default_queue() -> Vec<&'static str> {
        vec![
            "writing_style",
            "outline_master",
            "outline_volume_chapter",
            "outline_beats",
            "character",
            "shuangdian",
        ]
    }

    pub fn template_chunk(self) -> &'static str {
        match self {
            Self::WritingStyle => "extractor_reverse_writing_style_chunk.jinja",
            Self::OutlineMaster => "extractor_reverse_outline_master_chunk.jinja",
            Self::OutlineVolumeChapter => "extractor_reverse_outline_volume_chapter_chunk.jinja",
            Self::OutlineBeats => "extractor_reverse_outline_beats_chunk.jinja",
            Self::Character => "extractor_reverse_character_chunk.jinja",
            Self::Shuangdian => "extractor_reverse_shuangdian_chunk.jinja",
            Self::Custom => "extractor_reverse_custom_chunk.jinja",
        }
    }

    pub fn template_merge(self) -> &'static str {
        match self {
            Self::WritingStyle => "extractor_reverse_writing_style_merge.jinja",
            Self::OutlineMaster => "extractor_reverse_outline_master_merge.jinja",
            Self::OutlineVolumeChapter => "extractor_reverse_outline_volume_chapter_merge.jinja",
            Self::OutlineBeats => "extractor_reverse_outline_beats_merge.jinja",
            Self::Character => "extractor_reverse_character_merge.jinja",
            Self::Shuangdian => "extractor_reverse_shuangdian_merge.jinja",
            Self::Custom => "extractor_reverse_custom_merge.jinja",
        }
    }
}
