//! /style-sample：开篇文风锚样（生成样段 / save 固化进 style_reference.txt）。
use super::*;
use xujing_context::SqlTemplateAssembler;

/// 匹配 __STYLE_SAMPLE__ 族则处理并返回 true。
pub(crate) async fn handle_slash_style_sample(
    message: &str,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    ui_mode: &mut UiMode,
) -> bool {
    let Some(rest) = message.strip_prefix("__STYLE_SAMPLE__") else {
        return false;
    };
    if !matches!(ui_mode, UiMode::Idle) {
        lines.push(err("请在空闲时操作（生成中或待确认状态下不可 /style-sample）。"));
        return true;
    }
    if rest == "save" {
        style_sample_save(lines, params);
        return true;
    }
    let Some(brief) = rest.strip_prefix("gen__") else {
        lines.push(err(
            "用法：/style-sample [一句话文风期望] | /style-sample save\n生成 200–400 字开篇定调样段；满意后 /style-sample save 固化进 style_reference.txt",
        ));
        return true;
    };
    style_sample_gen(brief.trim(), lines, params).await;
    true
}

/// 从会话 transcript 回溯最后一个【样段】…【样段结束】块并固化。
fn style_sample_save(lines: &mut Vec<ChatLine>, params: &RunParams) {
    let events = match params.session_store.load(&params.session_meta.id) {
        Ok((_, events)) => events,
        Err(e) => {
            lines.push(err(format!("读取会话记录失败：{e}")));
            return;
        }
    };
    let sample = events
        .iter()
        .rev()
        .filter_map(|ev| match ev.kind {
            TranscriptKind::AssistantNarrative | TranscriptKind::User => Some(ev.text.as_str()),
            _ => None,
        })
        .find_map(|text| {
            let start = text.find("【样段】")? + "【样段】".len();
            let end = text[start..].find("【样段结束】")? + start;
            Some(text[start..end].trim().to_string())
        });
    let Some(sample) = sample.filter(|s| !s.is_empty()) else {
        lines.push(err(
            "会话中未找到【样段】…【样段结束】块：请先 /style-sample 生成样段，再 save。",
        ));
        return;
    };
    match xujing_templates::save_style_reference(Some(&params.project_root), &sample) {
        Ok(path) => {
            lines.push(sys(format!(
                "文风锚已固化：{}\n（旧文件已备份 .bak；从零开书门闩将据此放行，可继续 Goal 写第1章）",
                path.display()
            )));
        }
        Err(e) => lines.push(err(format!("写入 style_reference.txt 失败：{e}"))),
    }
}

/// 渲染 opening_style_sample.jinja 并单次 LLM 生成样段（流式经进度桥显示）。
async fn style_sample_gen(brief: &str, lines: &mut Vec<ChatLine>, params: &RunParams) {
    // 上下文块：与 body 线程同源（worldbuild/outline）
    let assembler = SqlTemplateAssembler::new_with_root(
        params.conn.clone(),
        Some(params.project_root.clone()),
    );
    let ctx = match assembler
        .assemble(AssembleRequest {
            project_instructions: String::new(),
            project_id: params.project_id.clone(),
            window_tokens: 128_000,
            budget_ratio: 0.55,
            prev_chapters: 0,
            inject_full_world_delta: true,
            agent_id: "body".into(),
            chapter_no: Some(1),
            outline_near: false,
        })
        .await
    {
        Ok(ctx) => ctx,
        Err(e) => {
            lines.push(err(format!("装配上下文失败：{e}")));
            return;
        }
    };
    // 模板目录：项目 templates/ 优先，仓库 templates/ 兜底
    let templates_dir = {
        let in_project = params.project_root.join("templates");
        if in_project.is_dir() {
            in_project
        } else {
            let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join("templates");
            if from_manifest.is_dir() {
                from_manifest
            } else {
                xujing_assets::templates_dir().unwrap_or(from_manifest)
            }
        }
    };
    let engine = match xujing_templates::TemplateEngine::from_dir(&templates_dir) {
        Ok(e) => e,
        Err(e) => {
            lines.push(err(format!("模板引擎初始化失败：{e}")));
            return;
        }
    };
    let tpl_ctx = serde_json::json!({
        "worldbuild_block": ctx.worldbuild_block,
        "outline_block": ctx.outline_block,
        "brief": brief,
    });
    let system = match engine.render("opening_style_sample.jinja", &tpl_ctx) {
        Ok(s) => s,
        Err(e) => {
            lines.push(err(format!("渲染 opening_style_sample.jinja 失败：{e}")));
            return;
        }
    };
    lines.push(sys("【开篇锚样】生成中…（200–400 字定调样段；生成后可一句话要求重生成，满意后 /style-sample save 固化）"));
    match xujing_agent::run_nested_audit_labeled(
        &params.shared_llm,
        &system,
        "请输出【样段】…【样段结束】（200–400 字）。",
        "开篇锚样 · style_sample",
    )
    .await
    {
        Ok(sample) => {
            lines.push(ChatLine::new(LineKind::Narrative, sample));
        }
        Err(e) => lines.push(err(format!("生成样段失败：{e}"))),
    }
}
