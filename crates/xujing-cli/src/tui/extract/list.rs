//! extract sub-module
use super::*;

pub(crate) fn extractor_root_of(params: &RunParams) -> Result<PathBuf, String> {
    resolve_extractor_root(&params.project_root, &params.extractor_dir).map_err(|e| e.to_string())
}

pub(crate) fn list_gc_summary(params: &RunParams) -> Result<String, String> {
    let extractor_root = extractor_root_of(params)?;
    let list = list_extractor_novels(&extractor_root).map_err(|e| e.to_string())?;
    let mut lines = vec![
        "全局技法提取 /gc（别名 /global-crafts）→ ~/.xujing/global_crafts.db".into(),
        "  /gc run pe|段效 [文件] [--chapter[=N|A-B]|--chunk[=N|A-B]]".into(),
        "  /gc run co|章纲 [文件] [--chapter[=…]|--chunk[=…]]".into(),
        "  /gc run wv|世界观 [文件] [--chapter[=…]|--chunk[=…]]".into(),
        "  /gc run cc|人物案例 [文件] [--character=名字] [--chapter[=…]|--chunk[=…]]".into(),
        "  /gc run sd|爽点 [文件] [--chapter[=…]|--chunk[=…]]".into(),
        "  /gc run vo|卷纲 [文件] [--chapter[=…]|--chunk[=…]]".into(),
        "  /gc run ws|文风 [文件] [--chapter[=…]|--chunk[=…]]".into(),
        "  /gc run fh|伏笔 [文件] [--chapter[=…]|--chunk[=…]]".into(),
        "  /gc run pl|剧情循环 [文件] [--chapter[=…]|--chunk[=…]]".into(),
        "  /gc run all|全部 [文件] [--chunk[=…]|--chapter[=…]] [--sequential] [--character=名]".into(),
        format!(
            "  --chapter 按章；--chunk 按 token 装箱（chunk_tokens≈{}）；有 = 再限范围；--character 只聚焦单角色；all 默认 chunk+点名主角+4+按箱对齐并行（max_parallel={}，不切窗）；--sequential 同箱串行",
            params.extractor_chunk_tokens, params.extractor_max_parallel
        ),
        "  /gc runs · /gc resume [run_id]（pe/co/wv/cc/sd/vo/ws/fh/pl/all 断点续跑）".into(),
        String::new(),
        format!("参考目录：{}", extractor_root.display()),
    ];
    if list.is_empty() {
        lines.push("（目录为空，请放入 .txt/.md）".into());
    } else {
        for p in &list {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("?");
            lines.push(format!("  - {name}"));
        }
        lines.push("执行：/gc run pe <文件名>（仅一本时可省略文件名）".into());
    }
    Ok(lines.join("\n"))
}

pub(crate) fn is_global_extract_run(r: &xujing_craft::ExtractRunInfo) -> bool {
    let id = r.id.as_str();
    id.starts_with("pe_")
        || id.starts_with("co_")
        || id.starts_with("wv_")
        || id.starts_with("cc_")
        || id.starts_with("sdc_")
        || id.starts_with("vo_")
        || id.starts_with("wsg_")
        || id.starts_with("fh_")
        || id.starts_with("pl_")
        || id.starts_with("all_")
        || id.contains("paragraph_effect")
        || id.contains("chapter_outline")
        || id.contains("worldview")
        || id.contains("character_case")
        || id.contains("shuangdian_case")
        || id.contains("volume_outline")
        || id.contains("writing_style_case")
        || id.contains("foreshadowing")
        || id.contains("plot_loop")
}

pub(crate) fn list_gc_runs_summary(params: &RunParams) -> Result<String, String> {
    let runs = list_extractor_runs(&params.project_root).map_err(|e| e.to_string())?;
    let runs: Vec<_> = runs.into_iter().filter(is_global_extract_run).collect();
    if runs.is_empty() {
        return Ok(
            "尚无全局技法提取记录。先 /gc run pe|co|wv|cc|sd|vo|ws|fh|pl <文件>。".into(),
        );
    }
    let mut lines = vec!["全局技法提取记录（新→旧）：".to_string()];
    for r in &runs {
        let src = Path::new(&r.source_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&r.source_path);
        if r.id.starts_with("all_") {
            if let Some(cp) = xujing_craft::load_all_checkpoint(&r.path) {
                let mut parts = Vec::new();
                for kind in xujing_craft::GC_ALL_DOMAIN_ORDER {
                    let key = match kind {
                        CraftExtractKind::ParagraphEffect => "paragraph_effect",
                        CraftExtractKind::ChapterOutline => "chapter_outline",
                        CraftExtractKind::Worldview => "worldview",
                        CraftExtractKind::CharacterCase => "character_case",
                        CraftExtractKind::ShuangdianCase => "shuangdian",
                        CraftExtractKind::VolumeOutline => "volume_outline",
                        CraftExtractKind::WritingStyleCase => "writing_style",
                        CraftExtractKind::Foreshadowing => "foreshadowing",
                        CraftExtractKind::PlotLoop => "plot_loop",
                        _ => continue,
                    };
                    let short = match kind {
                        CraftExtractKind::ParagraphEffect => "pe",
                        CraftExtractKind::ChapterOutline => "co",
                        CraftExtractKind::Worldview => "wv",
                        CraftExtractKind::CharacterCase => "cc",
                        CraftExtractKind::ShuangdianCase => "sd",
                        CraftExtractKind::VolumeOutline => "vo",
                        CraftExtractKind::WritingStyleCase => "ws",
                        CraftExtractKind::Foreshadowing => "fh",
                        CraftExtractKind::PlotLoop => "pl",
                        _ => "?",
                    };
                    let st = cp
                        .domains
                        .get(key)
                        .map(|d| match d.status {
                            xujing_craft::GcAllDomainStatus::Pending => "待",
                            xujing_craft::GcAllDomainStatus::Running => "跑",
                            xujing_craft::GcAllDomainStatus::Done => "✓",
                            xujing_craft::GcAllDomainStatus::Failed => "✗",
                        })
                        .unwrap_or("?");
                    parts.push(format!("{short}{st}"));
                }
                let stage_label = if xujing_craft::all_checkpoint_is_complete(&cp) {
                    "done"
                } else if r.stage == xujing_craft::ExtractStage::Done {
                    "incomplete"
                } else {
                    r.stage.as_str()
                };
                lines.push(format!(
                    "  - {}  [{stage_label}]  {} · {}",
                    r.id,
                    src,
                    parts.join(" ")
                ));
                continue;
            }
        }
        lines.push(format!("  - {}  [{}]  {}", r.id, r.stage.as_str(), src));
    }
    lines.push(
        "续跑：/gc resume [run_id]（优先 resume all_* 续未完成域；单域 pe_/wv_… 亦可）".into(),
    );
    Ok(lines.join("\n"))
}

pub(crate) fn list_extractor_runs_summary(params: &RunParams) -> Result<String, String> {
    let runs = list_extractor_runs(&params.project_root).map_err(|e| e.to_string())?;
    if runs.is_empty() {
        return Ok(
            "尚无提取记录（.xujing/extractor_runs/ 为空）。先 /extract run <文件>。"
                .into(),
        );
    }
    let mut lines = vec!["提取记录（新→旧）：".to_string()];
    for r in &runs {
        let src = Path::new(&r.source_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&r.source_path);
        lines.push(format!("  - {}  [{}]  {}", r.id, r.stage.as_str(), src));
    }
    lines.push(
        "续跑：/extract resume [run_id]  · 退回：/extract back <stage> [run_id]\n全局技法 run（pe_/co_/wv_/cc_/sdc_/vo_/wsg_/fh_/pl_）请用 /gc runs|/gc resume".into(),
    );
    Ok(lines.join("\n"))
}

pub(crate) fn resolve_extract_target(extractor_root: &Path, file_arg: &str) -> Result<PathBuf, String> {
    let file_arg = file_arg.trim();
    if file_arg.is_empty() {
        let list = list_extractor_novels(extractor_root).map_err(|e| e.to_string())?;
        return match list.as_slice() {
            [] => Err(format!(
                "目录 {} 下没有 .txt/.md。请放入参考小说后执行 /extract run <文件名>",
                extractor_root.display()
            )),
            [only] => Ok(only.clone()),
            _ => Err(format!(
                "目录下有多个文件，请指定：/extract run <文件名>\n{}",
                list.iter()
                    .filter_map(|p| p.file_name().and_then(|n| n.to_str()))
                    .map(|n| format!("  - {n}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            )),
        };
    }
    // CLI：绝对路径允许（本机显式指定）；相对路径只允许纯文件名。
    xujing_craft::resolve_extractor_file(extractor_root, file_arg, true)
}

pub(crate) fn list_extractor_summary(params: &RunParams) -> Result<String, String> {
    let dir = extractor_root_of(params)?;
    if !dir.is_dir() {
        return Ok(format!(
            "参考目录不存在：{}。可用 xujing init 创建，或手动新建后放入 .txt/.md。\n用法：/extract run [文件名]",
            dir.display()
        ));
    }
    let list = list_extractor_novels(&dir).map_err(|e| e.to_string())?;
    if list.is_empty() {
        return Ok(format!(
            "目录 {} 为空（已忽略 README.txt）。\n放入参考小说后：/extract run  或  /extract run 文件名.txt\n切段：chunk_tokens={}（xujing.toml [extractor]）",
            dir.display(),
            params.extractor_chunk_tokens
        ));
    }
    let mut lines = vec![
        format!(
            "参考小说（{}，chunk_tokens≈{}）：",
            dir.display(),
            params.extractor_chunk_tokens
        ),
    ];
    for p in &list {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("?");
        lines.push(format!("  - {name}"));
    }
    lines.push("执行：/extract run <文件名>（仅一个文件时可 /extract run）".into());
    Ok(lines.join("\n"))
}

pub(crate) fn resolve_craft_types(project_root: &PathBuf) -> Vec<xujing_craft::CraftTypeDef> {
    let mut candidates = vec![
        project_root.join("config"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("config"),
        std::env::current_dir()
            .ok()
            .map(|c| c.join("config"))
            .unwrap_or_default(),
    ];
    if let Some(cfg) = xujing_assets::config_dir() {
        candidates.push(cfg);
    }
    for dir in &candidates {
        if let Ok(types) = load_craft_types(dir) {
            return types;
        }
    }
    default_craft_types()
}

pub(crate) fn list_crafts_summary(params: &RunParams) -> Result<String, String> {
    let conn = params.conn.lock().map_err(|e| e.to_string())?;
    let repo = ProjectRepo::new(&conn);
    let crafts = repo
        .list_crafts(&params.project_id)
        .map_err(|e| e.to_string())?;
    if crafts.is_empty() {
        return Ok("技法库为空。可用 /extract 从 extractor/ 参考小说提取文风。".into());
    }
    let mut lines = vec![format!("技法库（{} 条）:", crafts.len())];
    for c in crafts {
        let preview: String = c.prompt_block.chars().take(60).collect();
        let one = if c.one_liner.is_empty() {
            String::new()
        } else {
            format!(" · {}", c.one_liner)
        };
        lines.push(format!(
            "  [{}] {} v{} · {}{one}",
            c.craft_type, c.title, c.version, c.source_path
        ));
        if !preview.is_empty() {
            lines.push(format!("      {preview}…"));
        }
    }
    Ok(lines.join("\n"))
}
