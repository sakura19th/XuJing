//! `/gc run all`：点名角色 + 优秀案例筛选 + 八域顺序/并行编排。

mod roster;
mod scout;

use crate::chapter_outline::{default_templates_dir, prepare_run_dir, ChapterOutlineExtractor};
use crate::character_case::CharacterCaseExtractor;
use crate::checkpoint::{write_checkpoint, ExtractCheckpoint, ExtractStage};
use crate::chunk::{build_gc_analysis_units, ChapterSpan, ChunkOptions};
use crate::foreshadowing::ForeshadowingExtractor;
use crate::paragraph_effect::{ParagraphEffectExtractResult, ParagraphEffectExtractor};
use crate::shuangdian_case::ShuangdianGcExtractor;
use crate::volume_outline::VolumeOutlineExtractor;
use crate::worldview::WorldviewExtractor;
use crate::writing_style::read_novel_file;
use crate::writing_style_case::WritingStyleGcExtractor;
use crate::{
    emit_progress, EvolutionError, EvolutionInput, ExtractProgress, ExtractUnitMode,
};
use roster::{pick_character_roster, roster_focus_string};
use scout::pick_best_case_indices;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::Semaphore;
use xujing_core::CraftExtractKind;
use xujing_db::{
    open_global_crafts_db, GlobalCraftsRepo, DOMAIN_CHAPTER_OUTLINE, DOMAIN_CHARACTER_CASE,
    DOMAIN_FORESHADOWING, DOMAIN_PARAGRAPH_EFFECT, DOMAIN_SHUANGDIAN, DOMAIN_VOLUME_OUTLINE,
    DOMAIN_WORLDVIEW, DOMAIN_WRITING_STYLE, GLOBAL_CATALOG_FULL_LIMIT,
};
use xujing_llm::LlmProvider;
use xujing_templates::TemplateEngine;

pub use roster::CharacterRoster;
pub use scout::BestCasePicks;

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
            fh: Arc::new(ForeshadowingExtractor::new(provider)),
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
            "全量提取完成（{mode}）· 成功 {ok_n}/{} · 失败 {fail_n} · 人物：{roster} · pe 入选 {} 单元 · co 入选 {} 单元",
            self.domains.len(),
            self.pe_units.len(),
            self.co_units.len()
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

fn preview_unit(span: &ChapterSpan, max_each: usize) -> String {
    let t = span.text.trim();
    if t.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = t.chars().collect();
    if chars.len() <= max_each * 2 {
        return t.to_string();
    }
    let head: String = chars.iter().take(max_each).collect();
    let tail: String = chars.iter().rev().take(max_each).collect::<Vec<_>>().into_iter().rev().collect();
    format!("{head}\n…\n{tail}")
}

fn write_all_checkpoint(dir: &Path, cp: &GcAllCheckpoint) -> Result<(), EvolutionError> {
    let text = serde_json::to_string_pretty(cp)
        .map_err(|e| EvolutionError::Message(format!("all checkpoint 序列化失败：{e}")))?;
    std::fs::write(dir.join("all_checkpoint.json"), text)
        .map_err(|e| EvolutionError::Message(format!("写 all checkpoint 失败：{e}")))?;
    // 通用 ExtractCheckpoint 供 list/resume 识别 stage（勿覆盖 all_checkpoint）
    let stage = if cp.stage == "done" {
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
        if let Ok(cp) = serde_json::from_str::<GcAllCheckpoint>(&text) {
            if cp.kind == "all" && !cp.domains.is_empty() {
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

async fn run_one_domain(
    extractors: &GcAllExtractors,
    kind: CraftExtractKind,
    mut input: EvolutionInput,
) -> Result<ParagraphEffectExtractResult, EvolutionError> {
    let domain = domain_key(kind);
    input.existing_global_effects_summary = Some(catalog_for(domain));
    match kind {
        CraftExtractKind::ChapterOutline => extractors.co.run_full(input).await,
        CraftExtractKind::Worldview => extractors.wv.run_full(input).await,
        CraftExtractKind::CharacterCase => extractors.cc.run_full(input).await,
        CraftExtractKind::ShuangdianCase => extractors.sdc.run_full(input).await,
        CraftExtractKind::VolumeOutline => extractors.vo.run_full(input).await,
        CraftExtractKind::WritingStyleCase => extractors.wsg.run_full(input).await,
        CraftExtractKind::Foreshadowing => extractors.fh.run_full(input).await,
        _ => extractors.pe.run_full(input).await,
    }
}

fn run_id_of(result: &ParagraphEffectExtractResult) -> Option<String> {
    result.run_dir.as_ref().and_then(|p| {
        p.file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_string())
    })
}

fn empty_domain_map() -> HashMap<String, GcAllDomainState> {
    let mut m = HashMap::new();
    for kind in GC_ALL_DOMAIN_ORDER {
        m.insert(
            domain_key(*kind).to_string(),
            GcAllDomainState {
                status: GcAllDomainStatus::Pending,
                run_id: None,
                error: None,
                effects: 0,
                variants: 0,
            },
        );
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

    let parent_dir = prepare_run_dir(&project_root, &path_str, "all")?;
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

    // —— 点名 ——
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
        let opts_chunk = ChunkOptions {
            chunk_tokens: input.chunk_tokens.unwrap_or(100_000).clamp(10_000, 500_000),
            overlap_tokens: input.overlap_tokens.unwrap_or(2_000),
            prefer_chapter_boundary: input.prefer_chapter_boundary.unwrap_or(true),
        };
        let (units, _) = build_gc_analysis_units(
            &text,
            input.extract_unit,
            input.max_chapters,
            input.max_chunks,
            &opts_chunk,
        )
        .map_err(EvolutionError::Message)?;
        let roster = pick_character_roster(
            provider.as_ref(),
            &input,
            templates.as_ref(),
            &units,
        )
        .await?;
        roster.all_names()
    };
    cp.roster = roster_names.clone();
    cp.stage = "scout".into();
    write_all_checkpoint(&parent_dir, &cp)?;

    if cancelled(&input.cancel) {
        return Err(EvolutionError::Message("已取消提取".into()));
    }

    // —— 优秀案例 ——
    emit_progress(
        &input.progress,
        ExtractProgress::Stage {
            label: "全量 · 挑选 pe/co 优秀案例单元".into(),
        },
    );
    let opts_chunk = ChunkOptions {
        chunk_tokens: input.chunk_tokens.unwrap_or(100_000).clamp(10_000, 500_000),
        overlap_tokens: input.overlap_tokens.unwrap_or(2_000),
        prefer_chapter_boundary: input.prefer_chapter_boundary.unwrap_or(true),
    };
    let (units, _) = build_gc_analysis_units(
        &text,
        input.extract_unit,
        input.max_chapters,
        input.max_chunks,
        &opts_chunk,
    )
    .map_err(EvolutionError::Message)?;
    let previews: Vec<String> = units
        .iter()
        .enumerate()
        .map(|(i, u)| {
            let title = if u.title.trim().is_empty() {
                format!("单元 {}", i + 1)
            } else {
                u.title.clone()
            };
            format!("【单元 {} · {title}】\n{}", i + 1, preview_unit(u, 400))
        })
        .collect();
    let picks = pick_best_case_indices(
        provider.as_ref(),
        &input,
        templates.as_ref(),
        units.len(),
        &previews,
    )
    .await?;
    cp.pe_units = picks.paragraph_effect.clone();
    cp.co_units = picks.chapter_outline.clone();
    cp.stage = "domains".into();
    write_all_checkpoint(&parent_dir, &cp)?;

    let focus = roster_focus_string(&roster_names);
    let result = run_domains(
        extractors,
        &input,
        &opts,
        &parent_dir,
        &mut cp,
        focus,
        picks.paragraph_effect,
        picks.chapter_outline,
        roster_names,
    )
    .await?;
    Ok(result)
}

/// 从父 `all_` run 目录续跑。
pub async fn resume_global_all(
    provider: Arc<dyn LlmProvider>,
    extractors: &GcAllExtractors,
    mut input: EvolutionInput,
    parent_dir: PathBuf,
) -> Result<GcAllResult, EvolutionError> {
    let mut cp = load_all_checkpoint(&parent_dir).ok_or_else(|| {
        EvolutionError::Message(format!(
            "全量 run 缺少 checkpoint.json：{}",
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
    if input.window_tokens.is_none() {
        input.window_tokens = cp.window_tokens;
    }
    input.project_root = input.project_root.or_else(|| {
        parent_dir
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .map(|p| p.to_string_lossy().into_owned())
    });

    // 若尚未完成点名/挑选，走新跑逻辑（覆盖 checkpoint）
    if cp.stage == "roster" || (cp.roster.is_empty() && cp.stage != "domains" && cp.stage != "done")
    {
        let opts = GcAllOpts {
            parallel: cp.parallel,
            max_parallel: cp.max_parallel.max(1),
            focus_override: None,
        };
        return run_global_all(provider, extractors, input, opts).await;
    }
    if cp.pe_units.is_empty() && cp.co_units.is_empty() && cp.stage == "scout" {
        let opts = GcAllOpts {
            parallel: cp.parallel,
            max_parallel: cp.max_parallel.max(1),
            focus_override: if cp.roster.len() == 1 {
                cp.roster.first().cloned()
            } else {
                None
            },
        };
        // 有名单则注入 override 跳过点名不合适；改为继续 scout——简化：重跑
        return run_global_all(provider, extractors, input, opts).await;
    }

    let opts = GcAllOpts {
        parallel: cp.parallel,
        max_parallel: cp.max_parallel.clamp(1, 8),
        focus_override: None,
    };
    let focus = roster_focus_string(&cp.roster);
    let roster = cp.roster.clone();
    let pe = cp.pe_units.clone();
    let co = cp.co_units.clone();
    cp.stage = "domains".into();
    write_all_checkpoint(&parent_dir, &cp)?;
    run_domains(
        extractors,
        &input,
        &opts,
        &parent_dir,
        &mut cp,
        focus,
        pe,
        co,
        roster,
    )
    .await
}

async fn run_domains(
    extractors: &GcAllExtractors,
    base: &EvolutionInput,
    opts: &GcAllOpts,
    parent_dir: &Path,
    cp: &mut GcAllCheckpoint,
    focus: Option<String>,
    pe_units: Vec<usize>,
    co_units: Vec<usize>,
    roster: Vec<String>,
) -> Result<GcAllResult, EvolutionError> {
    let pending_kinds: Vec<CraftExtractKind> = GC_ALL_DOMAIN_ORDER
        .iter()
        .copied()
        .filter(|k| {
            let key = domain_key(*k);
            match cp.domains.get(key).map(|s| &s.status) {
                Some(GcAllDomainStatus::Done) => false,
                _ => true,
            }
        })
        .collect();

    let mut domain_results: Vec<GcAllDomainResult> = Vec::new();

    // 已完成的也列入汇总
    for kind in GC_ALL_DOMAIN_ORDER {
        let key = domain_key(*kind);
        if let Some(st) = cp.domains.get(key) {
            if st.status == GcAllDomainStatus::Done {
                domain_results.push(GcAllDomainResult {
                    kind: *kind,
                    domain: key.into(),
                    ok: true,
                    error: None,
                    run_id: st.run_id.clone(),
                    effects: st.effects,
                    variants: st.variants,
                });
            }
        }
    }

    if opts.parallel {
        let sem = Arc::new(Semaphore::new(opts.max_parallel.clamp(1, 8) as usize));
        let mut handles = Vec::new();
        for kind in pending_kinds {
            if cancelled(&base.cancel) {
                break;
            }
            let key = domain_key(kind).to_string();
            if let Some(st) = cp.domains.get_mut(&key) {
                st.status = GcAllDomainStatus::Running;
            }
            write_all_checkpoint(parent_dir, cp)?;

            emit_progress(
                &base.progress,
                ExtractProgress::Stage {
                    label: format!("全量 · 启动 {}", kind.label()),
                },
            );

            let permit = sem
                .clone()
                .acquire_owned()
                .await
                .map_err(|e| EvolutionError::Message(format!("并行闸门失败：{e}")))?;
            let extractors = extractors.clone();
            let mut input = base.clone();
            input.focus_character = if kind == CraftExtractKind::CharacterCase {
                focus.clone()
            } else {
                None
            };
            input.unit_indices = match kind {
                CraftExtractKind::ParagraphEffect => Some(pe_units.clone()),
                CraftExtractKind::ChapterOutline => Some(co_units.clone()),
                _ => None,
            };
            let cancel = base.cancel.clone();
            handles.push(tokio::spawn(async move {
                let _permit = permit;
                if cancelled(&cancel) {
                    return (
                        kind,
                        Err(EvolutionError::Message("已取消提取".into())),
                    );
                }
                let r = run_one_domain(&extractors, kind, input).await;
                (kind, r)
            }));
        }

        for h in handles {
            let (kind, r) = h
                .await
                .map_err(|e| EvolutionError::Message(format!("域任务 join 失败：{e}")))?;
            let key = domain_key(kind).to_string();
            let row = match r {
                Ok(full) => {
                    let effects = full.pending.effects.len();
                    let variants = full.pending.effects.iter().map(|e| e.variants.len()).sum();
                    let run_id = run_id_of(&full);
                    if let Some(st) = cp.domains.get_mut(&key) {
                        st.status = GcAllDomainStatus::Done;
                        st.run_id = run_id.clone();
                        st.effects = effects;
                        st.variants = variants;
                        st.error = None;
                    }
                    GcAllDomainResult {
                        kind,
                        domain: key,
                        ok: true,
                        error: None,
                        run_id,
                        effects,
                        variants,
                    }
                }
                Err(e) => {
                    let msg = e.to_string();
                    if let Some(st) = cp.domains.get_mut(&key) {
                        st.status = GcAllDomainStatus::Failed;
                        st.error = Some(msg.clone());
                    }
                    GcAllDomainResult {
                        kind,
                        domain: key,
                        ok: false,
                        error: Some(msg),
                        run_id: None,
                        effects: 0,
                        variants: 0,
                    }
                }
            };
            domain_results.push(row);
            write_all_checkpoint(parent_dir, cp)?;
        }
    } else {
        let total = pending_kinds.len();
        for (i, kind) in pending_kinds.into_iter().enumerate() {
            if cancelled(&base.cancel) {
                return Err(EvolutionError::Message("已取消提取".into()));
            }
            let key = domain_key(kind).to_string();
            if let Some(st) = cp.domains.get_mut(&key) {
                st.status = GcAllDomainStatus::Running;
            }
            write_all_checkpoint(parent_dir, cp)?;
            emit_progress(
                &base.progress,
                ExtractProgress::Stage {
                    label: format!("全量 · {}/{} · {}", i + 1, total.max(1), kind.label()),
                },
            );

            let mut input = base.clone();
            input.focus_character = if kind == CraftExtractKind::CharacterCase {
                focus.clone()
            } else {
                None
            };
            input.unit_indices = match kind {
                CraftExtractKind::ParagraphEffect => Some(pe_units.clone()),
                CraftExtractKind::ChapterOutline => Some(co_units.clone()),
                _ => None,
            };

            let row = match run_one_domain(extractors, kind, input).await {
                Ok(full) => {
                    let effects = full.pending.effects.len();
                    let variants = full.pending.effects.iter().map(|e| e.variants.len()).sum();
                    let run_id = run_id_of(&full);
                    if let Some(st) = cp.domains.get_mut(&key) {
                        st.status = GcAllDomainStatus::Done;
                        st.run_id = run_id.clone();
                        st.effects = effects;
                        st.variants = variants;
                        st.error = None;
                    }
                    GcAllDomainResult {
                        kind,
                        domain: key,
                        ok: true,
                        error: None,
                        run_id,
                        effects,
                        variants,
                    }
                }
                Err(e) => {
                    let msg = e.to_string();
                    if let Some(st) = cp.domains.get_mut(&key) {
                        st.status = GcAllDomainStatus::Failed;
                        st.error = Some(msg.clone());
                    }
                    GcAllDomainResult {
                        kind,
                        domain: key,
                        ok: false,
                        error: Some(msg),
                        run_id: None,
                        effects: 0,
                        variants: 0,
                    }
                }
            };
            domain_results.push(row);
            write_all_checkpoint(parent_dir, cp)?;
        }
    }

    // 稳定按域序排序汇总
    domain_results.sort_by_key(|d| {
        GC_ALL_DOMAIN_ORDER
            .iter()
            .position(|k| *k == d.kind)
            .unwrap_or(99)
    });
    // 去重（并行路径可能与已完成重复）
    let mut seen = std::collections::HashSet::new();
    domain_results.retain(|d| seen.insert(d.domain.clone()));

    cp.stage = "done".into();
    write_all_checkpoint(parent_dir, cp)?;

    Ok(GcAllResult {
        parent_run_dir: Some(parent_dir.to_path_buf()),
        roster,
        pe_units,
        co_units,
        parallel: opts.parallel,
        domains: domain_results,
    })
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ExtractUnitMode;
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
        assert_eq!(result.domains.len(), 8);
        assert!(!result.roster.is_empty());
        assert!(!result.pe_units.is_empty());
        assert!(!result.co_units.is_empty());
        assert!(result.pe_units.len() <= 8);
        let parent = result.parent_run_dir.unwrap();
        assert!(parent
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap()
            .starts_with("all_"));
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
        assert_eq!(result.domains.len(), 8);
        let parent = result.parent_run_dir.unwrap();
        let cp = load_all_checkpoint(&parent).expect("parent checkpoint");
        assert_eq!(cp.mode, "parallel");
        assert_eq!(cp.max_parallel, 2);
        assert!(cp
            .domains
            .values()
            .all(|d| matches!(d.status, GcAllDomainStatus::Done | GcAllDomainStatus::Failed)));
    }
}
