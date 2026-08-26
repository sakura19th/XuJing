//! `/gc run all`：点名角色 + 九域顺序/并行编排（全书同款切窗，无优例筛选）。

mod domains;
pub(crate) mod prompt;
mod roster;
mod chunk_run;

use crate::chapter_outline::{default_templates_dir, prepare_run_dir, ChapterOutlineExtractor};
use crate::character_case::CharacterCaseExtractor;
use crate::checkpoint::{write_checkpoint, ExtractCheckpoint, ExtractStage};
use crate::chunk::{build_gc_analysis_units, ChapterSpan, ChunkOptions};
use crate::foreshadowing::ForeshadowingExtractor;
use crate::plot_loop::PlotLoopExtractor;
use crate::paragraph_effect::ParagraphEffectExtractor;
use crate::shuangdian_case::ShuangdianGcExtractor;
use crate::volume_outline::VolumeOutlineExtractor;
use crate::worldview::WorldviewExtractor;
use crate::writing_style::read_novel_file;
use crate::writing_style_case::WritingStyleGcExtractor;
use crate::{
    emit_progress, EvolutionError, EvolutionInput, ExtractProgress, ExtractUnitMode,
};
use domains::run_domains;
use roster::{pick_character_roster, roster_focus_string};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use xujing_core::CraftExtractKind;
use xujing_db::{
    open_global_crafts_db, GlobalCraftsRepo, DOMAIN_CHAPTER_OUTLINE, DOMAIN_CHARACTER_CASE,
    DOMAIN_FORESHADOWING, DOMAIN_PARAGRAPH_EFFECT, DOMAIN_PLOT_LOOP, DOMAIN_SHUANGDIAN,
    DOMAIN_VOLUME_OUTLINE, DOMAIN_WORLDVIEW, DOMAIN_WRITING_STYLE, GLOBAL_CATALOG_FULL_LIMIT,
};
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;

pub use roster::CharacterRoster;

/// 全量提取固定域序。
pub const GC_ALL_DOMAIN_ORDER: &[CraftExtractKind] = &[
    CraftExtractKind::ParagraphEffect,
    CraftExtractKind::ChapterOutline,
    CraftExtractKind::Worldview,
    CraftExtractKind::CharacterCase,
    CraftExtractKind::ShuangdianCase,
    CraftExtractKind::VolumeOutline,
    CraftExtractKind::WritingStyleCase,
    CraftExtractKind::Foreshadowing,
    CraftExtractKind::PlotLoop,
];

pub struct GcAllExtractors {
    pub pe: Arc<ParagraphEffectExtractor>,
    pub co: Arc<ChapterOutlineExtractor>,
    pub wv: Arc<WorldviewExtractor>,
    pub cc: Arc<CharacterCaseExtractor>,
    pub sdc: Arc<ShuangdianGcExtractor>,
    pub vo: Arc<VolumeOutlineExtractor>,
    pub wsg: Arc<WritingStyleGcExtractor>,
    pub fh: Arc<ForeshadowingExtractor>,
    pub pl: Arc<PlotLoopExtractor>,
}

impl GcAllExtractors {
    pub fn from_provider(provider: Arc<dyn LlmProvider>) -> Self {
        Self {
            pe: Arc::new(ParagraphEffectExtractor::new(provider.clone())),
            co: Arc::new(ChapterOutlineExtractor::new(provider.clone())),
            wv: Arc::new(WorldviewExtractor::new(provider.clone())),
            cc: Arc::new(CharacterCaseExtractor::new(provider.clone())),
            sdc: Arc::new(ShuangdianGcExtractor::new(provider.clone())),
            vo: Arc::new(VolumeOutlineExtractor::new(provider.clone())),
            wsg: Arc::new(WritingStyleGcExtractor::new(provider.clone())),
            fh: Arc::new(ForeshadowingExtractor::new(provider.clone())),
            pl: Arc::new(PlotLoopExtractor::new(provider)),
        }
    }
}

#[derive(Debug, Clone)]
pub struct GcAllOpts {
    pub parallel: bool,
    pub max_parallel: u32,
    /// 用户显式 `--character`：跳过点名，名单退化成这一人。
    pub focus_override: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GcAllDomainStatus {
    Pending,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcAllDomainState {
    pub status: GcAllDomainStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub effects: usize,
    #[serde(default)]
    pub variants: usize,
    #[serde(default)]
    pub units: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcAllCheckpoint {
    pub kind: String,
    pub source_path: String,
    pub mode: String,
    pub stage: String,
    #[serde(default)]
    pub roster: Vec<String>,
    #[serde(default)]
    pub pe_units: Vec<usize>,
    #[serde(default)]
    pub co_units: Vec<usize>,
    #[serde(default)]
    pub domains: HashMap<String, GcAllDomainState>,
    #[serde(default)]
    pub extract_unit: ExtractUnitMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_chunks: Option<crate::ExtractSlice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_chapters: Option<crate::ExtractSlice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunk_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_tokens: Option<u32>,
    #[serde(default)]
    pub parallel: bool,
    #[serde(default)]
    pub max_parallel: u32,
}

#[derive(Debug, Clone)]
pub struct GcAllDomainResult {
    pub kind: CraftExtractKind,
    pub domain: String,
    pub ok: bool,
    pub error: Option<String>,
    pub run_id: Option<String>,
    pub effects: usize,
    pub variants: usize,
    /// 该域分析单元数（`chapters_analyzed`）。
    pub units: usize,
}

#[derive(Debug, Clone)]
pub struct GcAllResult {
    pub parent_run_dir: Option<PathBuf>,
    pub roster: Vec<String>,
    pub pe_units: Vec<usize>,
    pub co_units: Vec<usize>,
    pub parallel: bool,
    pub domains: Vec<GcAllDomainResult>,
}

impl GcAllResult {
    pub fn summary_line(&self) -> String {
        let ok_n = self.domains.iter().filter(|d| d.ok).count();
        let fail_n = self.domains.len().saturating_sub(ok_n);
        let mode = if self.parallel { "并行" } else { "顺序" };
        let roster = if self.roster.is_empty() {
            "（未点名）".into()
        } else {
            self.roster.join("、")
        };
        let mut lines = vec![format!(
            "全量提取完成（{mode}）· 成功 {ok_n}/{} · 失败 {fail_n} · 人物：{roster}",
            self.domains.len(),
        )];
        for d in &self.domains {
            if d.ok {
                lines.push(format!(
                    "  ✓ {} · 效果卡 {} · variants {}",
                    d.kind.label(),
                    d.effects,
                    d.variants
                ));
            } else {
                lines.push(format!(
                    "  ✗ {} · {}",
                    d.kind.label(),
                    d.error.as_deref().unwrap_or("失败")
                ));
            }
        }
        lines.join("\n")
    }

    pub fn all_ok(&self) -> bool {
        !self.domains.is_empty() && self.domains.iter().all(|d| d.ok)
    }
}

fn domain_key(kind: CraftExtractKind) -> &'static str {
    match kind {
        CraftExtractKind::ParagraphEffect => DOMAIN_PARAGRAPH_EFFECT,
        CraftExtractKind::ChapterOutline => DOMAIN_CHAPTER_OUTLINE,
        CraftExtractKind::Worldview => DOMAIN_WORLDVIEW,
        CraftExtractKind::CharacterCase => DOMAIN_CHARACTER_CASE,
        CraftExtractKind::ShuangdianCase => DOMAIN_SHUANGDIAN,
        CraftExtractKind::VolumeOutline => DOMAIN_VOLUME_OUTLINE,
        CraftExtractKind::WritingStyleCase => DOMAIN_WRITING_STYLE,
        CraftExtractKind::Foreshadowing => DOMAIN_FORESHADOWING,
        CraftExtractKind::PlotLoop => DOMAIN_PLOT_LOOP,
        _ => DOMAIN_PARAGRAPH_EFFECT,
    }
}

fn catalog_for(domain: &str) -> String {
    match open_global_crafts_db() {
        Ok(conn) => {
            let repo = GlobalCraftsRepo::new(&conn);
            repo.effects_catalog_summary(domain, GLOBAL_CATALOG_FULL_LIMIT)
                .unwrap_or_else(|_| "（全局技法库为空）".into())
        }
        Err(_) => "（全局技法库为空）".into(),
    }
}

/// 一次 `run_global_all` 内按 domain 预取 catalog，避免每箱每域重复开库。
pub(super) fn catalog_map_for_kinds(kinds: &[CraftExtractKind]) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for k in kinds {
        let d = domain_key(*k).to_string();
        m.entry(d.clone()).or_insert_with(|| catalog_for(&d));
    }
    m
}

fn domains_all_done(cp: &GcAllCheckpoint) -> bool {
    GC_ALL_DOMAIN_ORDER.iter().all(|k| {
        matches!(
            cp.domains.get(domain_key(*k)).map(|s| &s.status),
            Some(GcAllDomainStatus::Done)
        )
    })
}

/// 九域是否都已 Done。`load_all_checkpoint` 会先给旧账补槽，故升级前的八域完成账在此为 false。
pub fn all_checkpoint_is_complete(cp: &GcAllCheckpoint) -> bool {
    domains_all_done(cp)
}

fn apply_parent_stage(cp: &mut GcAllCheckpoint) {
    cp.stage = if domains_all_done(cp) {
        "done".into()
    } else {
        "domains".into()
    };
}

fn write_all_checkpoint(dir: &Path, cp: &GcAllCheckpoint) -> Result<(), EvolutionError> {
    let text = serde_json::to_string_pretty(cp)
        .map_err(|e| EvolutionError::Message(format!("all checkpoint 序列化失败：{e}")))?;
    std::fs::write(dir.join("all_checkpoint.json"), text)
        .map_err(|e| EvolutionError::Message(format!("写 all checkpoint 失败：{e}")))?;
    // 通用 ExtractCheckpoint 供 list/resume 识别 stage（勿覆盖 all_checkpoint）
    let stage = if cp.stage == "done" && domains_all_done(cp) {
        ExtractStage::Done
    } else {
        ExtractStage::Analyzing
    };
    let generic = ExtractCheckpoint {
        kind: "all".into(),
        source_path: cp.source_path.clone(),
        stage,
        next_chunk_index: 0,
        round: 0,
        updated_at: chrono_like_now(),
    };
    write_checkpoint(dir, &generic)?;
    Ok(())
}

fn chrono_like_now() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn load_all_checkpoint(dir: &Path) -> Option<GcAllCheckpoint> {
    // 优先新路径；兼容误写到 checkpoint.json 的旧尝试
    for name in ["all_checkpoint.json", "checkpoint.json"] {
        let Ok(text) = std::fs::read_to_string(dir.join(name)) else {
            continue;
        };
        if let Ok(mut cp) = serde_json::from_str::<GcAllCheckpoint>(&text) {
            if cp.kind == "all" && !cp.domains.is_empty() {
                // 旧八域父账没有 plot_loop 槽：内存里补齐，便于列表显示与续跑收口
                domains::ensure_domain_slots(&mut cp, dir);
                return Some(cp);
            }
        }
    }
    None
}

fn cancelled(flag: &Option<Arc<AtomicBool>>) -> bool {
    flag.as_ref()
        .map(|c| c.load(Ordering::SeqCst))
        .unwrap_or(false)
}

fn blank_domain_state() -> GcAllDomainState {
    GcAllDomainState {
        status: GcAllDomainStatus::Pending,
        run_id: None,
        error: None,
        effects: 0,
        variants: 0,
        units: 0,
    }
}

fn empty_domain_map() -> HashMap<String, GcAllDomainState> {
    let mut m = HashMap::new();
    for kind in GC_ALL_DOMAIN_ORDER {
        m.insert(domain_key(*kind).to_string(), blank_domain_state());
    }
    m
}

/// 全量提取入口（新跑）。`input` 须含 path / project_root / extract_unit / LLM / cancel / progress。
pub async fn run_global_all(
    provider: Arc<dyn LlmProvider>,
    extractors: &GcAllExtractors,
    input: EvolutionInput,
    opts: GcAllOpts,
) -> Result<GcAllResult, EvolutionError> {
    run_global_all_in_dir(provider, extractors, input, opts, None).await
}

fn analysis_units(
    text: &str,
    input: &EvolutionInput,
) -> Result<Vec<ChapterSpan>, EvolutionError> {
    let opts_chunk = ChunkOptions {
        chunk_tokens: input.chunk_tokens.unwrap_or(100_000).clamp(10_000, 500_000),
        overlap_tokens: input.overlap_tokens.unwrap_or(2_000),
        prefer_chapter_boundary: input.prefer_chapter_boundary.unwrap_or(true),
    };
    let (units, _) = build_gc_analysis_units(
        text,
        input.extract_unit,
        input.max_chapters,
        input.max_chunks,
        &opts_chunk,
    )
    .map_err(EvolutionError::Message)?;
    Ok(units)
}

fn resume_opts(cp: &GcAllCheckpoint) -> GcAllOpts {
    GcAllOpts {
        parallel: cp.parallel,
        max_parallel: cp.max_parallel.clamp(1, 8),
        focus_override: None,
    }
}

/// `reuse_parent=Some` 时在原 `all_*` 目录重跑点名（续跑用，禁止再 `prepare_run_dir`）。
async fn run_global_all_in_dir(
    provider: Arc<dyn LlmProvider>,
    extractors: &GcAllExtractors,
    input: EvolutionInput,
    opts: GcAllOpts,
    reuse_parent: Option<PathBuf>,
) -> Result<GcAllResult, EvolutionError> {
    let path_str = input
        .path
        .clone()
        .ok_or_else(|| EvolutionError::Message("缺少小说路径".into()))?;
    let text = if let Some(ref excerpt) = input.text_excerpt {
        excerpt.clone()
    } else {
        read_novel_file(Path::new(&path_str))?
    };
    let project_root = input
        .project_root
        .as_ref()
        .map(PathBuf::from)
        .ok_or_else(|| EvolutionError::Message("全量提取需要 project_root".into()))?;

    let parent_dir = if let Some(dir) = reuse_parent {
        std::fs::create_dir_all(&dir)
            .map_err(|e| EvolutionError::Message(format!("复用全量 run 目录失败：{e}")))?;
        dir
    } else {
        prepare_run_dir(&project_root, &path_str, "all")?
    };
    let templates = default_templates_dir().and_then(|p| TemplateEngine::from_dir(&p).ok());

    let mut cp = GcAllCheckpoint {
        kind: "all".into(),
        source_path: path_str.clone(),
        mode: if opts.parallel { "parallel" } else { "sequential" }.into(),
        stage: "roster".into(),
        roster: Vec::new(),
        pe_units: Vec::new(),
        co_units: Vec::new(),
        domains: empty_domain_map(),
        extract_unit: input.extract_unit,
        max_chunks: input.max_chunks,
        max_chapters: input.max_chapters,
        chunk_tokens: input.chunk_tokens,
        window_tokens: input.window_tokens,
        parallel: opts.parallel,
        max_parallel: opts.max_parallel.clamp(1, 8),
    };
    write_all_checkpoint(&parent_dir, &cp)?;

    emit_progress(
        &input.progress,
        ExtractProgress::Stage {
            label: "全量 · 点名主角+重要人物".into(),
        },
    );
    let roster_names = if let Some(ref one) = opts.focus_override {
        let n = one.trim();
        if n.is_empty() {
            Vec::new()
        } else {
            vec![n.to_string()]
        }
    } else {
        let units = analysis_units(&text, &input)?;
        let roster = pick_character_roster(provider.as_ref(), &input, templates.as_ref(), &units)
            .await?;
        roster.all_names()
    };
    cp.roster = roster_names.clone();
    cp.stage = "domains".into();
    // 全量按装箱对齐：强制不切窗，便于同箱共享正文前缀缓存
    cp.window_tokens = Some(0);
    write_all_checkpoint(&parent_dir, &cp)?;

    if cancelled(&input.cancel) {
        return Err(EvolutionError::Message("已取消提取".into()));
    }

    let focus = roster_focus_string(&roster_names);
    let mut input = input;
    input.window_tokens = Some(0);
    input.gc_all_prefix_cache = true;
    run_domains(
        extractors,
        &input,
        &opts,
        &parent_dir,
        &mut cp,
        focus,
        roster_names,
    )
    .await
}

/// 从父 `all_` run 目录续跑。点名未完成时仍占用原目录，不新开 `all_*`。
/// 旧 checkpoint 若停在 `scout`：跳过优例挑选，直接进 domains 全书跑。
pub async fn resume_global_all(
    provider: Arc<dyn LlmProvider>,
    extractors: &GcAllExtractors,
    mut input: EvolutionInput,
    parent_dir: PathBuf,
) -> Result<GcAllResult, EvolutionError> {
    let mut cp = load_all_checkpoint(&parent_dir).ok_or_else(|| {
        EvolutionError::Message(format!(
            "全量 run 缺少 all_checkpoint.json：{}",
            parent_dir.display()
        ))
    })?;
    input.path = Some(cp.source_path.clone());
    input.extract_unit = cp.extract_unit;
    if input.max_chunks.is_none() {
        input.max_chunks = cp.max_chunks;
    }
    if input.max_chapters.is_none() {
        input.max_chapters = cp.max_chapters;
    }
    if input.chunk_tokens.is_none() {
        input.chunk_tokens = cp.chunk_tokens;
    }
    input.window_tokens = Some(0);
    input.gc_all_prefix_cache = true;
    input.project_root = input.project_root.or_else(|| {
        parent_dir
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .map(|p| p.to_string_lossy().into_owned())
    });

    let opts = resume_opts(&cp);

    if cp.stage == "roster" || (cp.roster.is_empty() && cp.stage != "domains" && cp.stage != "done")
    {
        return run_global_all_in_dir(provider, extractors, input, opts, Some(parent_dir)).await;
    }
    // 旧版停在 scout：清空 pe/co 优例下标，当 domains 全书续跑
    if cp.stage == "scout" {
        cp.pe_units.clear();
        cp.co_units.clear();
        cp.stage = "domains".into();
        write_all_checkpoint(&parent_dir, &cp)?;
    }

    let focus = roster_focus_string(&cp.roster);
    let roster = cp.roster.clone();
    let slots_added = domains::ensure_domain_slots(&mut cp, &parent_dir);
    if slots_added || !domains_all_done(&cp) {
        if !domains_all_done(&cp) {
            cp.stage = "domains".into();
        }
        write_all_checkpoint(&parent_dir, &cp)?;
    }
    run_domains(
        extractors,
        &input,
        &opts,
        &parent_dir,
        &mut cp,
        focus,
        roster,
    )
    .await
}

impl Clone for GcAllExtractors {
    fn clone(&self) -> Self {
        Self {
            pe: self.pe.clone(),
            co: self.co.clone(),
            wv: self.wv.clone(),
            cc: self.cc.clone(),
            sdc: self.sdc.clone(),
            vo: self.vo.clone(),
            wsg: self.wsg.clone(),
            fh: self.fh.clone(),
            pl: self.pl.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ExtractUnitMode;
    use std::collections::HashMap;
    use tempfile::tempdir;
    use xujing_llm::StubProvider;

    #[tokio::test]
    async fn stub_all_sequential_commits() {
        let dir = tempdir().unwrap();
        let novel = dir.path().join("book.txt");
        // 足够长，便于切出多个装箱
        let body = (1..=30)
            .map(|i| format!("第{i}章\n这是一段测试正文，用来触发装箱与 stub 提取。角色甲乙丙丁戊己庚。\n"))
            .collect::<String>();
        std::fs::write(&novel, body).unwrap();
        let provider = Arc::new(StubProvider::new());
        let extractors = GcAllExtractors::from_provider(provider.clone());
        let input = EvolutionInput {
            path: Some(novel.to_string_lossy().into_owned()),
            project_id: "p".into(),
            craft_types: vec![],
            text_excerpt: None,
            model: "stub".into(),
            temperature: None,
            extra_body: None,
            merge_llm: None,
            audit_llm: None,
            revise_llm: None,
            chunk_tokens: Some(2_000),
            overlap_tokens: Some(0),
            prefer_chapter_boundary: Some(true),
            extract_unit: ExtractUnitMode::TokenChunk,
            project_root: Some(dir.path().to_string_lossy().into_owned()),
            cancel: None,
            progress: None,
            max_chunks: Some(crate::ExtractSlice::first(4)),
            max_chapters: None,
            brief: None,
            existing_global_effects_summary: None,
            focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
            window_tokens: Some(0),
        };
        let result = run_global_all(
            provider,
            &extractors,
            input,
            GcAllOpts {
                parallel: false,
                max_parallel: 4,
                focus_override: None,
            },
        )
        .await
        .expect("all stub");
        assert_eq!(result.domains.len(), 9);
        assert!(!result.roster.is_empty());
        assert!(result.pe_units.is_empty());
        assert!(result.co_units.is_empty());
        let parent = result.parent_run_dir.unwrap();
        assert!(parent
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap()
            .starts_with("all_"));
        for name in ["pe", "co", "wv", "cc", "sdc", "vo", "wsg", "fh", "pl"] {
            assert!(
                parent.join(name).is_dir(),
                "嵌套子目录缺失：{name}"
            );
        }
        let runs_root = parent.parent().unwrap();
        let flat_wv: Vec<_> = std::fs::read_dir(runs_root)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .map(|s| s.starts_with("wv_"))
                    .unwrap_or(false)
            })
            .collect();
        assert!(
            flat_wv.is_empty(),
            "全量不应再开平级 wv_ 目录"
        );
        let cp = load_all_checkpoint(&parent).unwrap();
        assert_eq!(
            cp.domains.get("worldview").and_then(|d| d.run_id.as_deref()),
            Some("wv")
        );
    }

    #[tokio::test]
    async fn stub_all_parallel_respects_max_parallel() {
        let dir = tempdir().unwrap();
        let novel = dir.path().join("book.txt");
        let body = (1..=12)
            .map(|i| format!("第{i}章\n并行测试正文，角色甲乙丙丁戊。\n"))
            .collect::<String>();
        std::fs::write(&novel, body).unwrap();
        let provider = Arc::new(StubProvider::new());
        let extractors = GcAllExtractors::from_provider(provider.clone());
        let input = EvolutionInput {
            path: Some(novel.to_string_lossy().into_owned()),
            project_id: "p".into(),
            craft_types: vec![],
            text_excerpt: None,
            model: "stub".into(),
            temperature: None,
            extra_body: None,
            merge_llm: None,
            audit_llm: None,
            revise_llm: None,
            chunk_tokens: Some(2_000),
            overlap_tokens: Some(0),
            prefer_chapter_boundary: Some(true),
            extract_unit: ExtractUnitMode::TokenChunk,
            project_root: Some(dir.path().to_string_lossy().into_owned()),
            cancel: None,
            progress: None,
            max_chunks: Some(crate::ExtractSlice::first(3)),
            max_chapters: None,
            brief: None,
            existing_global_effects_summary: None,
            focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
            window_tokens: Some(0),
        };
        let result = run_global_all(
            provider,
            &extractors,
            input,
            GcAllOpts {
                parallel: true,
                max_parallel: 2,
                focus_override: None,
            },
        )
        .await
        .expect("all parallel stub");
        assert_eq!(result.domains.len(), 9);
        let parent = result.parent_run_dir.unwrap();
        let cp = load_all_checkpoint(&parent).expect("parent checkpoint");
        assert_eq!(cp.mode, "parallel");
        assert_eq!(cp.max_parallel, 2);
        assert!(cp
            .domains
            .values()
            .all(|d| matches!(d.status, GcAllDomainStatus::Done | GcAllDomainStatus::Failed)));
    }

    #[test]
    fn partial_domain_failure_keeps_parent_incomplete() {
        let dir = tempdir().unwrap();
        let mut cp = GcAllCheckpoint {
            kind: "all".into(),
            source_path: "book.txt".into(),
            mode: "sequential".into(),
            stage: "domains".into(),
            roster: vec!["甲".into()],
            pe_units: vec![0],
            co_units: vec![0],
            domains: empty_domain_map(),
            extract_unit: ExtractUnitMode::TokenChunk,
            max_chunks: None,
            max_chapters: None,
            chunk_tokens: Some(2000),
            window_tokens: Some(0),
            parallel: false,
            max_parallel: 4,
        };
        for (i, kind) in GC_ALL_DOMAIN_ORDER.iter().enumerate() {
            let st = cp.domains.get_mut(domain_key(*kind)).unwrap();
            if i == 0 {
                st.status = GcAllDomainStatus::Failed;
                st.error = Some("boom".into());
            } else {
                st.status = GcAllDomainStatus::Done;
            }
        }
        apply_parent_stage(&mut cp);
        write_all_checkpoint(dir.path(), &cp).unwrap();
        assert_eq!(cp.stage, "domains");
        assert!(!domains_all_done(&cp));
        let generic = crate::load_checkpoint(dir.path()).unwrap().unwrap();
        assert_eq!(generic.stage, ExtractStage::Analyzing);

        for st in cp.domains.values_mut() {
            st.status = GcAllDomainStatus::Done;
            st.error = None;
        }
        apply_parent_stage(&mut cp);
        write_all_checkpoint(dir.path(), &cp).unwrap();
        assert_eq!(cp.stage, "done");
        let generic = crate::load_checkpoint(dir.path()).unwrap().unwrap();
        assert_eq!(generic.stage, ExtractStage::Done);
    }

    #[tokio::test]
    async fn resume_roster_reuses_parent_dir() {
        let dir = tempdir().unwrap();
        let novel = dir.path().join("book.txt");
        let body = (1..=8)
            .map(|i| format!("第{i}章\n续跑测试正文，角色甲乙丙。\n"))
            .collect::<String>();
        std::fs::write(&novel, body).unwrap();
        let parent = dir
            .path()
            .join(".xujing")
            .join("extractor_runs")
            .join("all_resume_reuse");
        std::fs::create_dir_all(&parent).unwrap();
        let cp = GcAllCheckpoint {
            kind: "all".into(),
            source_path: novel.to_string_lossy().into_owned(),
            mode: "sequential".into(),
            stage: "roster".into(),
            roster: Vec::new(),
            pe_units: Vec::new(),
            co_units: Vec::new(),
            domains: empty_domain_map(),
            extract_unit: ExtractUnitMode::TokenChunk,
            max_chunks: Some(crate::ExtractSlice::first(2)),
            max_chapters: None,
            chunk_tokens: Some(2_000),
            window_tokens: Some(0),
            parallel: false,
            max_parallel: 4,
        };
        write_all_checkpoint(&parent, &cp).unwrap();

        let provider = Arc::new(StubProvider::new());
        let extractors = GcAllExtractors::from_provider(provider.clone());
        let input = EvolutionInput {
            path: None,
            project_id: "p".into(),
            craft_types: vec![],
            text_excerpt: None,
            model: "stub".into(),
            temperature: None,
            extra_body: None,
            merge_llm: None,
            audit_llm: None,
            revise_llm: None,
            chunk_tokens: None,
            overlap_tokens: Some(0),
            prefer_chapter_boundary: Some(true),
            extract_unit: ExtractUnitMode::TokenChunk,
            project_root: Some(dir.path().to_string_lossy().into_owned()),
            cancel: None,
            progress: None,
            max_chunks: None,
            max_chapters: None,
            brief: None,
            existing_global_effects_summary: None,
            focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
            window_tokens: None,
        };
        let result = resume_global_all(provider, &extractors, input, parent.clone())
            .await
            .expect("resume roster");
        assert_eq!(result.parent_run_dir.as_ref(), Some(&parent));
        let runs_root = dir.path().join(".xujing").join("extractor_runs");
        let all_dirs: Vec<_> = std::fs::read_dir(&runs_root)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .map(|s| s.starts_with("all_"))
                    .unwrap_or(false)
            })
            .collect();
        assert_eq!(all_dirs.len(), 1, "续跑不得新开 all_ 父目录");
    }

    #[tokio::test]
    async fn resume_scout_skips_to_domains_same_dir() {
        let dir = tempdir().unwrap();
        let novel = dir.path().join("book.txt");
        let body = (1..=8)
            .map(|i| format!("第{i}章\n续跑 scout 测试，角色甲乙丙。\n"))
            .collect::<String>();
        std::fs::write(&novel, body).unwrap();
        let parent = dir
            .path()
            .join(".xujing")
            .join("extractor_runs")
            .join("all_resume_scout");
        std::fs::create_dir_all(&parent).unwrap();
        let cp = GcAllCheckpoint {
            kind: "all".into(),
            source_path: novel.to_string_lossy().into_owned(),
            mode: "parallel".into(),
            stage: "scout".into(),
            roster: vec!["甲".into(), "乙".into()],
            pe_units: vec![0, 1],
            co_units: vec![0],
            domains: empty_domain_map(),
            extract_unit: ExtractUnitMode::TokenChunk,
            max_chunks: Some(crate::ExtractSlice::first(2)),
            max_chapters: None,
            chunk_tokens: Some(2_000),
            window_tokens: Some(0),
            parallel: true,
            max_parallel: 4,
        };
        write_all_checkpoint(&parent, &cp).unwrap();

        let provider = Arc::new(StubProvider::new());
        let extractors = GcAllExtractors::from_provider(provider.clone());
        let input = EvolutionInput {
            path: None,
            project_id: "p".into(),
            craft_types: vec![],
            text_excerpt: None,
            model: "stub".into(),
            temperature: None,
            extra_body: None,
            merge_llm: None,
            audit_llm: None,
            revise_llm: None,
            chunk_tokens: None,
            overlap_tokens: Some(0),
            prefer_chapter_boundary: Some(true),
            extract_unit: ExtractUnitMode::TokenChunk,
            project_root: Some(dir.path().to_string_lossy().into_owned()),
            cancel: None,
            progress: None,
            max_chunks: None,
            max_chapters: None,
            brief: None,
            existing_global_effects_summary: None,
            focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
            window_tokens: None,
        };
        let result = resume_global_all(provider, &extractors, input, parent.clone())
            .await
            .expect("resume scout");
        assert_eq!(result.parent_run_dir.as_ref(), Some(&parent));
        assert!(result.pe_units.is_empty());
        assert!(result.co_units.is_empty());
        let cp2 = load_all_checkpoint(&parent).unwrap();
        assert_ne!(cp2.stage, "scout");
        let runs_root = dir.path().join(".xujing").join("extractor_runs");
        let all_dirs: Vec<_> = std::fs::read_dir(&runs_root)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .map(|s| s.starts_with("all_"))
                    .unwrap_or(false)
            })
            .collect();
        assert_eq!(all_dirs.len(), 1, "scout 续跑不得新开 all_");
    }

    #[test]
    fn resolve_prefers_nested_then_legacy_flat() {
        let dir = tempdir().unwrap();
        let runs = dir.path().join(".xujing").join("extractor_runs");
        let parent = runs.join("all_nest");
        std::fs::create_dir_all(&parent).unwrap();
        let novel = "G:/book.txt";

        // 无产物 → 新建嵌套
        let (d1, resume1) =
            domains::resolve_domain_dir(&parent, CraftExtractKind::Worldview, novel, None)
                .unwrap();
        assert_eq!(d1, parent.join("wv"));
        assert!(!resume1);

        // 嵌套有未完成 checkpoint → resume
        let mut cp = ExtractCheckpoint::new(ExtractStage::Analyzing, novel);
        cp.next_chunk_index = 3;
        write_checkpoint(&d1, &cp).unwrap();
        let (d2, resume2) =
            domains::resolve_domain_dir(&parent, CraftExtractKind::Worldview, novel, Some("wv"))
                .unwrap();
        assert_eq!(d2, parent.join("wv"));
        assert!(resume2);

        // 清空嵌套 checkpoint，放平级旧目录 → 兼容续跑
        let _ = std::fs::remove_file(d1.join("checkpoint.json"));
        let flat = runs.join("wv_oldflat_abc");
        std::fs::create_dir_all(&flat).unwrap();
        let mut cp2 = ExtractCheckpoint::new(ExtractStage::Analyzing, novel);
        cp2.next_chunk_index = 5;
        write_checkpoint(&flat, &cp2).unwrap();
        let (d3, resume3) =
            domains::resolve_domain_dir(&parent, CraftExtractKind::Worldview, novel, None)
                .unwrap();
        assert_eq!(d3, flat);
        assert!(resume3);
    }

    #[test]
    fn resolve_done_with_failed_units_still_resumes() {
        use crate::failed_units::write_failed_unit_labels;
        let dir = tempdir().unwrap();
        let parent = dir
            .path()
            .join(".xujing")
            .join("extractor_runs")
            .join("all_failretry");
        std::fs::create_dir_all(&parent).unwrap();
        let novel = "G:/book.txt";
        let pe = parent.join("pe");
        std::fs::create_dir_all(&pe).unwrap();
        let cp = ExtractCheckpoint::new(ExtractStage::Done, novel);
        write_checkpoint(&pe, &cp).unwrap();
        assert!(
            !domains::resolve_domain_dir(
                &parent,
                CraftExtractKind::ParagraphEffect,
                novel,
                Some("pe"),
            )
            .unwrap()
            .1
        );
        write_failed_unit_labels(&pe, "pe_failed_units.json", &["单元4/窗1".into()]);
        let (d, resume) = domains::resolve_domain_dir(
            &parent,
            CraftExtractKind::ParagraphEffect,
            novel,
            Some("pe"),
        )
        .unwrap();
        assert_eq!(d, pe);
        assert!(resume, "Done 但有 pe_failed_units 须 resume");
    }

    #[test]
    fn record_err_keeps_run_id() {
        let mut cp = GcAllCheckpoint {
            kind: "all".into(),
            source_path: "book.txt".into(),
            mode: "sequential".into(),
            stage: "domains".into(),
            roster: vec![],
            pe_units: vec![],
            co_units: vec![],
            domains: empty_domain_map(),
            extract_unit: ExtractUnitMode::TokenChunk,
            max_chunks: None,
            max_chapters: None,
            chunk_tokens: None,
            window_tokens: None,
            parallel: false,
            max_parallel: 4,
        };
        let key = domain_key(CraftExtractKind::Worldview);
        cp.domains.get_mut(key).unwrap().run_id = Some("wv".into());
        let row = domains::record_err(
            &mut cp,
            CraftExtractKind::Worldview,
            EvolutionError::Message("boom".into()),
        );
        assert_eq!(row.run_id.as_deref(), Some("wv"));
        assert_eq!(
            cp.domains.get(key).and_then(|s| s.run_id.as_deref()),
            Some("wv")
        );
        assert!(matches!(
            cp.domains.get(key).map(|s| &s.status),
            Some(GcAllDomainStatus::Failed)
        ));
    }

    fn eight_domain_done_map() -> HashMap<String, GcAllDomainState> {
        let mut m = empty_domain_map();
        m.remove(domain_key(CraftExtractKind::PlotLoop));
        for st in m.values_mut() {
            st.status = GcAllDomainStatus::Done;
        }
        m
    }

    fn sample_all_checkpoint(domains: HashMap<String, GcAllDomainState>) -> GcAllCheckpoint {
        GcAllCheckpoint {
            kind: "all".into(),
            source_path: "book.txt".into(),
            mode: "sequential".into(),
            stage: "done".into(),
            roster: vec![],
            pe_units: vec![],
            co_units: vec![],
            domains,
            extract_unit: ExtractUnitMode::TokenChunk,
            max_chunks: None,
            max_chapters: None,
            chunk_tokens: None,
            window_tokens: None,
            parallel: false,
            max_parallel: 4,
        }
    }

    #[test]
    fn ensure_domain_slots_fills_plot_loop_on_old_checkpoint() {
        let dir = tempdir().unwrap();
        let mut cp = sample_all_checkpoint(eight_domain_done_map());
        assert!(!cp
            .domains
            .contains_key(domain_key(CraftExtractKind::PlotLoop)));
        assert!(!domains_all_done(&cp));
        assert!(domains::ensure_domain_slots(&mut cp, dir.path()));
        let pl = cp
            .domains
            .get(domain_key(CraftExtractKind::PlotLoop))
            .expect("应补 plot_loop 槽");
        assert!(matches!(pl.status, GcAllDomainStatus::Pending));
        assert_eq!(cp.stage, "domains");
        assert!(!domains_all_done(&cp));
        assert!(!domains::ensure_domain_slots(&mut cp, dir.path()));
    }

    #[test]
    fn ensure_domain_slots_marks_done_child_complete() {
        let dir = tempdir().unwrap();
        let parent = dir.path();
        let pl_dir = parent.join("pl");
        std::fs::create_dir_all(&pl_dir).unwrap();
        let child = ExtractCheckpoint::new(ExtractStage::Done, "book.txt").with_kind("plot_loop");
        write_checkpoint(&pl_dir, &child).unwrap();

        let mut cp = sample_all_checkpoint(eight_domain_done_map());
        assert!(domains::ensure_domain_slots(&mut cp, parent));
        let pl = cp
            .domains
            .get(domain_key(CraftExtractKind::PlotLoop))
            .expect("应补 plot_loop 槽");
        assert!(matches!(pl.status, GcAllDomainStatus::Done));
        assert_eq!(pl.run_id.as_deref(), Some("pl"));
        assert!(domains_all_done(&cp));
        assert_eq!(cp.stage, "done");
    }

    #[test]
    fn load_all_checkpoint_fills_missing_plot_loop() {
        let dir = tempdir().unwrap();
        let cp = sample_all_checkpoint(eight_domain_done_map());
        write_all_checkpoint(dir.path(), &cp).unwrap();
        let loaded = load_all_checkpoint(dir.path()).expect("应读到 all checkpoint");
        assert!(
            loaded
                .domains
                .contains_key(domain_key(CraftExtractKind::PlotLoop)),
            "加载旧八域 checkpoint 应补 plot_loop"
        );
        assert!(!domains_all_done(&loaded));
        assert!(!all_checkpoint_is_complete(&loaded));
    }

    #[test]
    fn list_extractor_runs_treats_old_eight_domain_done_as_incomplete() {
        let proj = tempdir().unwrap();
        let run = crate::runs_root(proj.path()).join("all_old_eight");
        std::fs::create_dir_all(&run).unwrap();
        let cp = sample_all_checkpoint(eight_domain_done_map());
        // 模拟升级前落盘：当时八域齐则 generic=Done，不能走当前 write_all_checkpoint
        //（新代码会因缺 plot_loop 把 generic 写成 Analyzing）。
        std::fs::write(
            run.join("all_checkpoint.json"),
            serde_json::to_string_pretty(&cp).unwrap(),
        )
        .unwrap();
        let generic = ExtractCheckpoint::new(ExtractStage::Done, "book.txt").with_kind("all");
        write_checkpoint(&run, &generic).unwrap();
        assert_eq!(
            crate::load_checkpoint(&run).unwrap().unwrap().stage,
            ExtractStage::Done
        );

        let listed = crate::list_extractor_runs(proj.path()).expect("list");
        let row = listed
            .iter()
            .find(|r| r.id == "all_old_eight")
            .expect("应列出 all_old_eight");
        assert_eq!(
            row.stage,
            ExtractStage::Analyzing,
            "旧八域完成账缺 plot_loop，无参 /gc resume 必须能拾到"
        );
    }

    #[test]
    fn record_ok_inserts_missing_plot_loop_key() {
        use crate::paragraph_effect::ParagraphEffectExtractResult;
        use xujing_db::{GcEffectInput, GcVariantInput, PendingGlobalEffectsUpdate};

        let mut cp = sample_all_checkpoint(eight_domain_done_map());
        let full = ParagraphEffectExtractResult {
            pending: PendingGlobalEffectsUpdate {
                effects: vec![GcEffectInput {
                    variants: vec![GcVariantInput::default()],
                    ..Default::default()
                }],
                ..Default::default()
            },
            run_dir: None,
            chapters_analyzed: 2,
            paragraphs_analyzed: 2,
            auto_commit: Default::default(),
        };
        let row = domains::record_ok(&mut cp, CraftExtractKind::PlotLoop, &full);
        assert!(row.ok);
        let pl = cp
            .domains
            .get(domain_key(CraftExtractKind::PlotLoop))
            .expect("record_ok 应对缺失键插入槽");
        assert!(matches!(pl.status, GcAllDomainStatus::Done));
        assert_eq!(pl.units, 2);
        assert_eq!(pl.effects, 1);
        apply_parent_stage(&mut cp);
        assert!(domains_all_done(&cp));
        assert_eq!(cp.stage, "done");
    }

    #[tokio::test]
    async fn resume_failed_domain_reuses_nested_dir() {
        let dir = tempdir().unwrap();
        let novel = dir.path().join("book.txt");
        let body = (1..=12)
            .map(|i| format!("第{i}章\n续跑嵌套测试，角色甲乙丙丁。\n"))
            .collect::<String>();
        std::fs::write(&novel, &body).unwrap();
        let novel_s = novel.to_string_lossy().into_owned();
        let parent = dir
            .path()
            .join(".xujing")
            .join("extractor_runs")
            .join("all_resume_nested");
        std::fs::create_dir_all(&parent).unwrap();

        let mut domains = empty_domain_map();
        for kind in GC_ALL_DOMAIN_ORDER {
            let st = domains.get_mut(domain_key(*kind)).unwrap();
            if *kind == CraftExtractKind::Worldview {
                st.status = GcAllDomainStatus::Failed;
                st.run_id = Some("wv".into());
                st.error = Some("interrupted".into());
            } else {
                st.status = GcAllDomainStatus::Done;
                st.run_id = Some(domains::domain_child_name(*kind).into());
            }
        }
        let cp = GcAllCheckpoint {
            kind: "all".into(),
            source_path: novel_s.clone(),
            mode: "sequential".into(),
            stage: "domains".into(),
            roster: vec!["甲".into()],
            pe_units: Vec::new(),
            co_units: Vec::new(),
            domains,
            extract_unit: ExtractUnitMode::TokenChunk,
            max_chunks: Some(crate::ExtractSlice::first(3)),
            max_chapters: None,
            chunk_tokens: Some(2_000),
            window_tokens: Some(0),
            parallel: false,
            max_parallel: 4,
        };
        write_all_checkpoint(&parent, &cp).unwrap();

        let wv = parent.join("wv");
        std::fs::create_dir_all(&wv).unwrap();
        let mut wcp = ExtractCheckpoint::new(ExtractStage::Analyzing, &novel_s);
        wcp.next_chunk_index = 2;
        write_checkpoint(&wv, &wcp).unwrap();
        std::fs::write(wv.join("worldview_pool.json"), r#"{"tags":["测"]}"#).unwrap();
        std::fs::write(
            wv.join("run_meta.json"),
            serde_json::to_string_pretty(&crate::GcRunMeta {
                source_path: novel_s.clone(),
                max_chapters: None,
                max_chunks: Some(crate::ExtractSlice::first(3)),
                extract_unit: ExtractUnitMode::TokenChunk,
                chunk_tokens: Some(2_000),
                focus_character: None,
                unit_indices: None,
                window_tokens: Some(0),
            })
            .unwrap(),
        )
        .unwrap();

        let provider = Arc::new(StubProvider::new());
        let extractors = GcAllExtractors::from_provider(provider.clone());
        let input = EvolutionInput {
            path: None,
            project_id: "p".into(),
            craft_types: vec![],
            text_excerpt: None,
            model: "stub".into(),
            temperature: None,
            extra_body: None,
            merge_llm: None,
            audit_llm: None,
            revise_llm: None,
            chunk_tokens: None,
            overlap_tokens: Some(0),
            prefer_chapter_boundary: Some(true),
            extract_unit: ExtractUnitMode::TokenChunk,
            project_root: Some(dir.path().to_string_lossy().into_owned()),
            cancel: None,
            progress: None,
            max_chunks: None,
            max_chapters: None,
            brief: None,
            existing_global_effects_summary: None,
            focus_character: None,
            unit_indices: None,
            gc_all_prefix_cache: false,
            gc_all_defer_finalize: false,
            window_tokens: None,
        };
        let result = resume_global_all(provider, &extractors, input, parent.clone())
            .await
            .expect("resume nested");
        assert_eq!(result.parent_run_dir.as_ref(), Some(&parent));
        assert!(parent.join("wv").is_dir());
        let runs_root = parent.parent().unwrap();
        let flat_wv: Vec<_> = std::fs::read_dir(runs_root)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .map(|s| s.starts_with("wv_"))
                    .unwrap_or(false)
            })
            .collect();
        assert!(flat_wv.is_empty(), "续跑不得新开平级 wv_");
        let cp2 = load_all_checkpoint(&parent).unwrap();
        assert_eq!(
            cp2.domains
                .get("worldview")
                .and_then(|d| d.run_id.as_deref()),
            Some("wv")
        );
    }
}
