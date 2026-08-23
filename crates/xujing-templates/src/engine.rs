use crate::TemplateError;
use minijinja::{Environment, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub struct TemplateEngine {
    env: Environment<'static>,
}

impl TemplateEngine {
    /// 从目录加载 `*.jinja` / `*.j2`；若存在 `custom/` 子目录则同名覆盖。
    pub fn from_dir(base: &Path) -> Result<Self, TemplateError> {
        let mut files: HashMap<String, String> = HashMap::new();
        load_dir_into(base, &mut files)?;
        let custom = base.join("custom");
        if custom.is_dir() {
            load_dir_into(&custom, &mut files)?;
        }
        let mut env = Environment::new();
        for (name, source) in files {
            env.add_template_owned(name, source)
                .map_err(|e| TemplateError::Render(e.to_string()))?;
        }
        Ok(Self { env })
    }

    /// 进程级按目录缓存（热路径每轮渲染勿反复读盘解析）。
    pub fn from_dir_cached(base: &Path) -> Result<Arc<Self>, TemplateError> {
        static CACHE: Mutex<Option<HashMap<PathBuf, Arc<TemplateEngine>>>> = Mutex::new(None);
        let key = base
            .canonicalize()
            .unwrap_or_else(|_| base.to_path_buf());
        let mut guard = CACHE
            .lock()
            .map_err(|e| TemplateError::Render(format!("模板缓存锁失败：{e}")))?;
        let map = guard.get_or_insert_with(HashMap::new);
        if let Some(eng) = map.get(&key) {
            return Ok(Arc::clone(eng));
        }
        let eng = Arc::new(Self::from_dir(base)?);
        map.insert(key, Arc::clone(&eng));
        Ok(eng)
    }

    /// 仅内存模板（测试用）。
    pub fn from_map(templates: HashMap<String, String>) -> Result<Self, TemplateError> {
        let mut env = Environment::new();
        for (name, source) in templates {
            env.add_template_owned(name, source)
                .map_err(|e| TemplateError::Render(e.to_string()))?;
        }
        Ok(Self { env })
    }

    pub fn render(
        &self,
        name: &str,
        ctx: &serde_json::Value,
    ) -> Result<String, TemplateError> {
        let tmpl = self
            .env
            .get_template(name)
            .map_err(|_| TemplateError::NotFound(name.to_string()))?;
        let value = Value::from_serialize(ctx);
        tmpl.render(value)
            .map_err(|e| TemplateError::Render(e.to_string()))
    }

    pub fn template_names(&self) -> Vec<String> {
        self.env.templates().map(|(n, _)| n.to_string()).collect()
    }

    /// 便捷路径：仓库根 `templates/`（相对本 crate）；缺时回退到内嵌资源解压目录。
    pub fn default_templates_path() -> PathBuf {
        let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("templates");
        if from_manifest.is_dir() {
            return from_manifest;
        }
        xujing_assets::templates_dir().unwrap_or(from_manifest)
    }
}

fn load_dir_into(dir: &Path, out: &mut HashMap<String, String>) -> Result<(), TemplateError> {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            continue;
        }
        if let Some(name) = template_name(&path) {
            let content = std::fs::read_to_string(&path)?;
            out.insert(name, content);
        }
    }
    Ok(())
}

fn template_name(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?;
    if ext == "jinja" || ext == "j2" || ext == "html" {
        Some(path.file_name()?.to_str()?.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn render_hello() {
        let mut map = HashMap::new();
        map.insert(
            "hello.jinja".into(),
            "hello {{ name }}".into(),
        );
        let eng = TemplateEngine::from_map(map).unwrap();
        let out = eng.render("hello.jinja", &json!({"name": "虚静"})).unwrap();
        assert_eq!(out, "hello 虚静");
    }

    #[test]
    fn audit_templates_include_strict_preamble() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates");
        let eng = TemplateEngine::from_dir(&dir).expect("load templates");
        let ctx = json!({
            "chapter_no": 1,
            "deai_block": "",
            "iron_scan_block": "",
            "crafts_full_block": "",
            "checklist": "",
            "chapter_context": "",
            "world_context": "",
            "chapter_text": "hi",
            "outline_context": "",
            "lore_context": "",
            "shuangdian": "",
            "scan_report": "",
            "focus": "",
            "character_context": "",
            "shuangdian_context": "",
            "world_delta_context": ""
        });
        for name in [
            "body_audit.jinja",
            "outline_audit.jinja",
            "worldbuild_audit.jinja",
            "maintain_audit.jinja",
            "editor_audit.jinja",
        ] {
            let out = eng.render(name, &ctx).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(out.contains("零通融"), "{name} missing preamble");
            assert!(out.contains("自拟五维"), "{name} missing five dims");
            // 防回归：自拟五维已降权为附加观察，禁止出现「五维拉红总评」指令
            assert!(
                !out.contains("自拟五维任一同红"),
                "{name} 仍含五维拉红总评指令"
            );
            assert!(
                !out.contains("疑点从红"),
                "{name} 仍含疑点从红指令"
            );
        }
    }

    #[test]
    fn audit_templates_switch_to_minimal_preamble() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates");
        let eng = TemplateEngine::from_dir(&dir).expect("load templates");
        let mut ctx = serde_json::Map::new();
        for key in [
            "chapter_no",
            "deai_block",
            "iron_scan_block",
            "crafts_full_block",
            "checklist",
            "chapter_context",
            "world_context",
            "chapter_text",
            "outline_context",
            "lore_context",
            "shuangdian",
            "scan_report",
            "focus",
            "character_context",
            "shuangdian_context",
            "world_delta_context",
        ] {
            ctx.insert(key.into(), json!(""));
        }
        ctx.insert("chapter_no".into(), json!(1));
        ctx.insert("chapter_text".into(), json!("hi"));
        ctx.insert("mode".into(), json!("minimal"));
        let ctx = serde_json::Value::Object(ctx);
        for name in [
            "body_audit.jinja",
            "outline_audit.jinja",
            "worldbuild_audit.jinja",
        ] {
            let out = eng
                .render(name, &ctx)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(
                out.contains("网文够用") || out.contains("致命硬伤"),
                "{name} missing minimal preamble"
            );
            assert!(!out.contains("自拟五维"), "{name} should skip strict five dims");
        }
    }

    #[test]
    fn audit_fix_nudge_forbids_suffix_and_requires_numeric_consistency() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates");
        let eng = TemplateEngine::from_dir(&dir).expect("load templates");
        let ctx = json!({
            "domain": "worldbuild",
            "domain_label": "建设定",
            "body_chapter_limit": "10",
            "chapter_no": 1,
            "item_title": "审计世界观",
            "item_brief": "聚焦第一卷开篇所需",
            "item_task": "",
            "audit_excerpt": "总评：红灯",
            "audit_mode": "strict",
            "current_body": "（库中暂无旧稿正文。）",
        });
        let out = eng
            .render("goal_nudge_audit_fix.jinja", &ctx)
            .unwrap_or_else(|e| panic!("goal_nudge_audit_fix.jinja: {e}"));
        // 防回归：修补写库禁「（审计修补版）」后缀，防 upsert 按 title 精确匹配失败新建双源条目
        assert!(
            out.contains("禁止加「（审计修补版）」等后缀"),
            "建设定修补缺禁后缀指令: {out}"
        );
        assert!(
            out.contains("双源漂移"),
            "建设定修补缺双源漂移说明: {out}"
        );
        // 防回归：数值/公式自洽为全 domain 通用强制指令
        assert!(
            out.contains("数值/公式自洽"),
            "缺数值自洽指令: {out}"
        );
    }

    #[test]
    fn worldbuild_numeric_vagueness_and_audit_focus_prompts_present() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates");
        let eng = TemplateEngine::from_dir(&dir).expect("load templates");
        // 建设定生成侧：默认模糊 + 引入须自洽 + 留白允许
        let wb = eng
            .render("worldbuild_system.jinja", &system_template_ctx())
            .unwrap_or_else(|e| panic!("worldbuild_system.jinja: {e}"));
        for needle in ["数值与留白", "默认模糊", "暂未明确的项记待议清单即可"] {
            assert!(wb.contains(needle), "worldbuild_system 缺「{needle}」: {wb}");
        }
        // 审计姿态：strict/minimal 都须含「待议不引申」类约束
        for name in ["audit_strict_preamble.jinja", "audit_minimal_preamble.jinja"] {
            let out = eng
                .render(name, &serde_json::json!({}))
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(
                out.contains("暂未明确"),
                "{name} 缺待议不引申约束: {out}"
            );
        }
        // 建设定审计模板：输出要求含待议不引申
        let ctx = system_template_ctx();
        let wa = eng
            .render("worldbuild_audit.jinja", &ctx)
            .unwrap_or_else(|e| panic!("worldbuild_audit.jinja: {e}"));
        assert!(wa.contains("待议不引申"), "worldbuild_audit 缺待议不引申: {wa}");
        // 修补轮：禁止借修补补造新设定/新数值
        let fix_ctx = json!({
            "domain": "worldbuild",
            "domain_label": "建设定",
            "chapter_no": 1,
            "item_task": "",
            "audit_excerpt": "总评：红灯",
            "audit_mode": "strict",
            "current_body": "（库中暂无旧稿正文。）",
        });
        let fix = eng
            .render("goal_nudge_audit_fix.jinja", &fix_ctx)
            .unwrap_or_else(|e| panic!("goal_nudge_audit_fix.jinja: {e}"));
        for needle in ["暂未明确非修补对象", "禁止借修补轮补造新设定"] {
            assert!(fix.contains(needle), "goal_nudge_audit_fix 缺「{needle}」: {fix}");
        }
    }

    #[test]
    fn templates_include_plain_reader_level() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates");
        let eng = TemplateEngine::from_dir(&dir).expect("load templates");
        let ctx = system_template_ctx();
        for name in [
            "body_system.jinja",
            "polish_system.jinja",
            "narrative_system.jinja",
            "outline_system.jinja",
            "worldbuild_system.jinja",
            "character_system.jinja",
            "shuangdian_system.jinja",
            "editor_system.jinja",
            "body_deai.jinja",
            "body_revise_nudge.jinja",
            "selection_revise.jinja",
            "body_audit.jinja",
            "editor_audit.jinja",
            "model_compare_generate.jinja",
            "extractor_writing_style_chapter_generate.jinja",
            "extractor_writing_style_audit_score.jinja",
        ] {
            let out = eng.render(name, &ctx).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(
                out.contains("读者程度") || out.contains("小学生"),
                "{name} missing plain_reader_level"
            );
        }
    }

    #[test]
    fn templates_include_plot_loop() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates");
        let eng = TemplateEngine::from_dir(&dir).expect("load templates");
        let ctx = system_template_ctx();
        for name in ["outline_system.jinja", "shuangdian_system.jinja"] {
            let out = eng.render(name, &ctx).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(out.contains("螺旋上升"), "{name} missing plot_loop spiral rule");
            assert!(out.contains("原地打转"), "{name} missing plot_loop no-spin rule");
        }
    }

    #[test]
    fn templates_include_creative_flare() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates");
        let eng = TemplateEngine::from_dir(&dir).expect("load templates");
        let ctx = system_template_ctx();
        for name in [
            "body_system.jinja",
            "drive_system.jinja",
            "narrative_system.jinja",
            "outline_system.jinja",
            "worldbuild_system.jinja",
            "character_system.jinja",
            "shuangdian_system.jinja",
        ] {
            let out = eng.render(name, &ctx).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(
                out.contains("创意发挥"),
                "{name} missing creative_flare"
            );
        }
    }

    #[test]
    fn system_templates_include_preamble() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates");
        let eng = TemplateEngine::from_dir(&dir).expect("load templates");
        let ctx = system_template_ctx();
        for name in [
            "body_system.jinja",
            "drive_system.jinja",
            "narrative_system.jinja",
            "outline_system.jinja",
            "worldbuild_system.jinja",
            "character_system.jinja",
            "shuangdian_system.jinja",
            "polish_system.jinja",
            "maintain_system.jinja",
            "editor_system.jinja",
        ] {
            let out = eng.render(name, &ctx).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(out.contains("系统前导"), "{name} missing preamble");
            assert!(out.contains("不可让渡底线"), "{name} missing preamble bottomline");
        }
    }

    #[test]
    fn body_drive_use_shared_generation_blocks() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates");
        let eng = TemplateEngine::from_dir(&dir).expect("load templates");
        let mut obj = system_template_ctx()
            .as_object()
            .cloned()
            .expect("system_template_ctx is object");
        obj.insert(
            "deai_generation_block".into(),
            serde_json::json!("【DEAI_MARKER】"),
        );
        let ctx = serde_json::Value::Object(obj);
        for name in ["body_system.jinja", "drive_system.jinja"] {
            let out = eng.render(name, &ctx).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(out.contains("【DEAI_MARKER】"), "{name} missing deai_generation_block");
            assert!(out.contains("写作参考优先级"), "{name} missing style_priority_block");
            assert!(out.contains("paragraph_effect"), "{name} missing eight classes");
            assert!(out.contains("正文前置确定性自检"), "{name} missing generation_precheck");
            // 防回归：旧的内联去AI块（含其名称）不应再出现
            assert!(
                !out.contains("去AI味硬约束"),
                "{name} 仍含旧内联去AI块名"
            );
        }
    }

    fn system_template_ctx() -> serde_json::Value {
        let mut map = serde_json::Map::new();
        for key in [
            "role_definition",
            "project_instructions",
            "writing_block",
            "current_chapter_block",
            "prev_chapters_block",
            "world_delta_block",
            "lore_block",
            "outline_block",
            "optional_slots_block",
            "shuangdian",
            "crafts_block",
            "style_reference_block",
            "deai_block",
            "deai_generation_block",
            "tools_guidance",
            "enabled_tools",
            "schema_card",
            "worldbuild_block",
            "scene_description",
            "characters_block",
            "events_block",
            "character_bible",
            "relationships_block",
            "maintain_scan_block",
            "iron_scan_block",
            "crafts_full_block",
            "checklist",
            "chapter_context",
            "world_context",
            "chapter_text",
            "outline_context",
            "lore_context",
            "scan_report",
            "focus",
            "character_context",
            "shuangdian_context",
            "world_delta_context",
            "task",
            "extra",
            "style_profile_json",
            "style_reference",
            "original_chapter",
            "generated_chapter",
            "outline_json",
            "banned_words_seed",
            "agent_id",
            "selected_text",
            "before",
            "after",
            "instruction",
            "routed_agent",
        ] {
            map.insert(key.into(), serde_json::Value::String(String::new()));
        }
        map.insert("chapter_no".into(), serde_json::json!(1));
        map.insert("iron_rules".into(), serde_json::json!([]));
        map.insert("banned_sections".into(), serde_json::json!([]));
        map.insert("density_rules".into(), serde_json::json!([]));
        map.insert("metaphor_rules".into(), serde_json::json!([]));
        map.insert("dialogue_rules".into(), serde_json::json!([]));
        map.insert("epistemic_rules".into(), serde_json::json!([]));
        map.insert("body_register_rules".into(), serde_json::json!([]));
        map.insert("positive_rules".into(), serde_json::json!([]));
        map.insert("do_not".into(), serde_json::json!([]));
        serde_json::Value::Object(map)
    }

    #[test]
    fn comedy_fork_templates_present() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates");
        let eng = TemplateEngine::from_dir(&dir).expect("load templates");
        let ctx = system_template_ctx();
        let outline = eng.render("outline_system.jinja", &ctx).unwrap();
        assert!(
            outline.contains("无奈→笑→小赢→轻钩") && outline.contains("喜剧"),
            "outline_system missing comedy emotion fork"
        );
        let clarify = eng.render("drive_clarify.jinja", &ctx).unwrap();
        assert!(
            clarify.contains("要让人笑什么") || clarify.contains("喜剧"),
            "drive_clarify missing comedy hinge"
        );
        let beats = eng.render("drive_beats_gen.jinja", &ctx).unwrap();
        assert!(
            beats.contains("零 match") || beats.contains("tone_fit"),
            "drive_beats_gen must allow skip when zero tone match"
        );
        let goal = eng.render("goal_plan.jinja", &serde_json::json!({
            "max_items": 12,
            "capability_list": "drive.chapter",
            "objective": "写喜剧",
            "snapshot_summary": "",
            "last_gap": "",
        })).unwrap();
        assert!(
            goal.contains("开盲盒") || goal.contains("喜剧"),
            "goal_plan missing comedy brief hard rule"
        );
    }
}
