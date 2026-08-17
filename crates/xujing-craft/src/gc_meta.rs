//! `/gc` 提取 run 元数据（断点续跑恢复切片与 extract_unit）。

use crate::chunk::ExtractSlice;
use crate::strategy::{EvolutionError, EvolutionInput, ExtractUnitMode};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcRunMeta {
    pub source_path: String,
    #[serde(default)]
    pub max_chapters: Option<ExtractSlice>,
    #[serde(default)]
    pub max_chunks: Option<ExtractSlice>,
    #[serde(default)]
    pub extract_unit: ExtractUnitMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunk_tokens: Option<u32>,
    /// 人物案例聚焦角色（断点续跑恢复）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_character: Option<String>,
    /// 单元内切窗阈值（token；0=不切窗；断点续跑恢复）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_tokens: Option<u32>,
    /// pe/co 入选单元下标（0-based；全量优秀案例筛选）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_indices: Option<Vec<usize>>,
}

impl GcRunMeta {
    pub fn from_input(source_path: impl Into<String>, input: &EvolutionInput) -> Self {
        // `/gc all` 按箱调度的 unit_indices 是 ephemeral，禁止写入 run_meta；
        // 否则 finalize / 续跑会被「最后一箱」卡住。
        let unit_indices = if input.gc_all_defer_finalize || input.gc_all_prefix_cache {
            None
        } else {
            input.unit_indices.clone()
        };
        Self {
            source_path: source_path.into(),
            max_chapters: input.max_chapters,
            max_chunks: input.max_chunks,
            extract_unit: input.extract_unit,
            chunk_tokens: input.chunk_tokens,
            focus_character: input.focus_character.clone(),
            window_tokens: input.window_tokens,
            unit_indices,
        }
    }

    /// 把 meta 填回 input（仅填充尚空的切片 / 默认章模式时覆盖 unit）。
    pub fn apply_to_input(&self, input: &mut EvolutionInput) {
        if input.max_chapters.is_none() {
            input.max_chapters = self.max_chapters;
        }
        if input.max_chunks.is_none() {
            input.max_chunks = self.max_chunks;
        }
        // 旧 run 缺字段时 serde 默认 Chapter；有显式 token_chunk 则恢复
        input.extract_unit = self.extract_unit;
        if input.chunk_tokens.is_none() {
            input.chunk_tokens = self.chunk_tokens;
        }
        if input.focus_character.is_none() {
            input.focus_character = self.focus_character.clone();
        }
        if input.window_tokens.is_none() {
            input.window_tokens = self.window_tokens;
        }
        // 全量前缀缓存路径自管 unit_indices；勿从可能被污染的 meta 恢复。
        if input.unit_indices.is_none() && !input.gc_all_prefix_cache {
            input.unit_indices = self.unit_indices.clone();
        }
    }
}

pub fn write_gc_run_meta(run_dir: &Path, meta: &GcRunMeta) -> Result<(), EvolutionError> {
    let text = serde_json::to_string_pretty(meta)
        .map_err(|e| EvolutionError::Message(format!("run_meta 序列化失败：{e}")))?;
    std::fs::write(run_dir.join("run_meta.json"), text)
        .map_err(|e| EvolutionError::Message(format!("写 run_meta 失败：{e}")))
}

pub fn load_gc_run_meta(run_dir: &Path) -> Option<GcRunMeta> {
    let text = std::fs::read_to_string(run_dir.join("run_meta.json")).ok()?;
    serde_json::from_str(&text).ok()
}

/// 无 `unit_indices` 时全书；有则只跑列出的 0-based 下标（旧 scout 续跑）。
pub fn unit_index_included(unit_indices: &Option<Vec<usize>>, ci: usize) -> bool {
    unit_indices
        .as_ref()
        .map(|idxs| idxs.contains(&ci))
        .unwrap_or(true)
}

/// 分析单元起始序号（1-based）：装箱用 max_chunks，按章用 max_chapters。
pub fn gc_unit_base(input: &EvolutionInput) -> usize {
    match input.extract_unit {
        ExtractUnitMode::TokenChunk => input.max_chunks.map(|s| s.from).unwrap_or(1),
        ExtractUnitMode::Chapter => input.max_chapters.map(|s| s.from).unwrap_or(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::ExtractSlice;
    use crate::strategy::EvolutionInput;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn gc_run_meta_roundtrip_extract_unit() {
        let dir = std::env::temp_dir().join(format!(
            "xujing_gc_meta_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let meta = GcRunMeta {
            source_path: "extractor/书.txt".into(),
            max_chapters: None,
            max_chunks: Some(ExtractSlice::first(3)),
            extract_unit: ExtractUnitMode::TokenChunk,
            chunk_tokens: Some(50_000),
            focus_character: None,
            unit_indices: None,
            window_tokens: None,
        };
        write_gc_run_meta(&dir, &meta).unwrap();
        let loaded = load_gc_run_meta(&dir).unwrap();
        assert_eq!(loaded.extract_unit, ExtractUnitMode::TokenChunk);
        assert_eq!(loaded.max_chunks, Some(ExtractSlice::first(3)));
        assert_eq!(loaded.chunk_tokens, Some(50_000));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_meta_without_extract_unit_defaults_chapter() {
        let dir = std::env::temp_dir().join(format!(
            "xujing_gc_meta_old_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("run_meta.json"),
            r#"{"source_path":"a.txt","max_chapters":{"from":1,"to":2}}"#,
        )
        .unwrap();
        let loaded = load_gc_run_meta(&dir).unwrap();
        assert_eq!(loaded.extract_unit, ExtractUnitMode::Chapter);
        assert_eq!(loaded.max_chapters.unwrap().to, Some(2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unit_index_included_none_means_all() {
        assert!(unit_index_included(&None, 0));
        assert!(unit_index_included(&None, 99));
        let idxs = Some(vec![0, 2]);
        assert!(unit_index_included(&idxs, 0));
        assert!(!unit_index_included(&idxs, 1));
        assert!(unit_index_included(&idxs, 2));
    }

    fn sample_input() -> EvolutionInput {
        EvolutionInput {
            path: Some("a.txt".into()),
            project_id: "p".into(),
            craft_types: vec![],
            text_excerpt: None,
            model: "stub".into(),
            temperature: None,
            extra_body: None,
            merge_llm: None,
            audit_llm: None,
            revise_llm: None,
            chunk_tokens: Some(50_000),
            window_tokens: Some(0),
            overlap_tokens: None,
            prefer_chapter_boundary: None,
            project_root: None,
            cancel: None,
            progress: None,
            extract_unit: ExtractUnitMode::TokenChunk,
            max_chunks: None,
            max_chapters: None,
            brief: None,
            existing_global_effects_summary: None,
            focus_character: None,
            unit_indices: Some(vec![3]),
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
        }
    }

    #[test]
    fn from_input_skips_ephemeral_unit_indices_for_gc_all() {
        let mut input = sample_input();
        input.gc_all_defer_finalize = true;
        input.gc_all_prefix_cache = true;
        let meta = GcRunMeta::from_input("a.txt", &input);
        assert!(meta.unit_indices.is_none());

        input.gc_all_defer_finalize = false;
        let meta2 = GcRunMeta::from_input("a.txt", &input);
        assert!(meta2.unit_indices.is_none());
    }

    #[test]
    fn from_input_keeps_unit_indices_for_single_domain() {
        let input = sample_input();
        let meta = GcRunMeta::from_input("a.txt", &input);
        assert_eq!(meta.unit_indices, Some(vec![3]));
    }

    #[test]
    fn apply_to_input_does_not_restore_unit_indices_under_prefix_cache() {
        let meta = GcRunMeta {
            source_path: "a.txt".into(),
            max_chapters: None,
            max_chunks: None,
            extract_unit: ExtractUnitMode::TokenChunk,
            chunk_tokens: Some(50_000),
            focus_character: None,
            window_tokens: Some(0),
            unit_indices: Some(vec![7]),
        };
        let mut input = sample_input();
        input.unit_indices = None;
        input.gc_all_prefix_cache = true;
        meta.apply_to_input(&mut input);
        assert!(input.unit_indices.is_none());

        input.gc_all_prefix_cache = false;
        meta.apply_to_input(&mut input);
        assert_eq!(input.unit_indices, Some(vec![7]));
    }
}
