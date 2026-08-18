//! project_io
use super::*;


pub fn load_config(project_root: &Path) -> Result<AppConfig> {
    ensure_global_dir()?;
    let path = project_root.join("xujing.toml");
    let mut cfg = if path.exists() {
        let text = fs::read_to_string(&path)?;
        // 旧文件可能仍含 [llm]，serde 默认忽略未知字段；缺 [goal] 新键时 toml_edit 补缺写回
        let mut doc: DocumentMut = text
            .parse()
            .context("parse xujing.toml (toml_edit Document)")?;
        if patch_xujing_document(&mut doc) {
            let patched = doc.to_string();
            fs::write(&path, &patched)
                .with_context(|| format!("write patched {}", path.display()))?;
            toml::from_str(&patched).context("parse xujing.toml after patch")?
        } else {
            toml::from_str(&text).context("parse xujing.toml")?
        }
    } else {
        AppConfig::default()
    };
    cfg.extractor.dir = validate_extractor_dir(&cfg.extractor.dir)?;
    Ok(cfg)
}

/// 项目 `xujing.toml` 只补缺（对齐 llm.toml）：缺 `[goal]` / `[extractor]` 或缺其新键时插入默认值，不覆盖已有值。
pub(super) fn patch_xujing_document(doc: &mut DocumentMut) -> bool {
    let mut changed = false;

    if doc.get("goal").is_none() {
        doc.insert("goal", Item::Table(Table::new()));
        changed = true;
    }
    let Some(goal_item) = doc.get_mut("goal") else {
        return changed;
    };
    if !goal_item.is_table() {
        *goal_item = Item::Table(Table::new());
        changed = true;
    }
    let Some(goal) = goal_item.as_table_mut() else {
        return changed;
    };

    let defaults = GoalSection::default();
    if goal.get("enabled").is_none() {
        goal["enabled"] = value(defaults.enabled);
        changed = true;
    }
    if goal.get("confirm").is_none() {
        goal["confirm"] = value(defaults.confirm.as_str());
        changed = true;
    }
    if goal.get("max_plan_items").is_none() {
        goal["max_plan_items"] = value(i64::from(defaults.max_plan_items));
        changed = true;
    }
    if goal.get("max_verify_rounds").is_none() {
        goal["max_verify_rounds"] = value(i64::from(defaults.max_verify_rounds));
        changed = true;
    }
    if goal.get("max_audit_fix_rounds").is_none() {
        goal["max_audit_fix_rounds"] = value(i64::from(defaults.max_audit_fix_rounds));
        changed = true;
    }
    if goal.get("auto_accept_audit_exhaust").is_none() {
        goal["auto_accept_audit_exhaust"] = value(defaults.auto_accept_audit_exhaust);
        changed = true;
    }

    // [extractor] 同款「缺则补、不覆盖」：旧项目补 window_tokens（含其余键，防半旧文件缺键）
    if doc.get("extractor").is_none() {
        doc.insert("extractor", Item::Table(Table::new()));
        changed = true;
    }
    let Some(extractor_item) = doc.get_mut("extractor") else {
        return changed;
    };
    if !extractor_item.is_table() {
        *extractor_item = Item::Table(Table::new());
        changed = true;
    }
    let Some(extractor) = extractor_item.as_table_mut() else {
        return changed;
    };
    if extractor.get("window_tokens").is_none() {
        extractor["window_tokens"] = value(i64::from(default_extractor_window_tokens()));
        changed = true;
    }
    if extractor.get("chunk_tokens").is_none() {
        extractor["chunk_tokens"] = value(i64::from(default_chunk_tokens()));
        changed = true;
    }
    if extractor.get("overlap_tokens").is_none() {
        extractor["overlap_tokens"] = value(i64::from(default_overlap_tokens()));
        changed = true;
    }
    if extractor.get("prefer_chapter_boundary").is_none() {
        extractor["prefer_chapter_boundary"] = value(default_prefer_chapter_boundary());
        changed = true;
    }
    if extractor.get("max_parallel").is_none() {
        extractor["max_parallel"] = value(i64::from(default_extractor_max_parallel()));
        changed = true;
    }

    changed
}

/// 将项目配置写入 `xujing.toml`（不含 [llm]）。
pub fn save_app_config(project_root: &Path, cfg: &AppConfig) -> Result<()> {
    let mut cfg = cfg.clone();
    cfg.extractor.dir = validate_extractor_dir(&cfg.extractor.dir)?;
    let path = project_root.join("xujing.toml");
    let text = toml::to_string_pretty(&cfg).context("serialize xujing.toml")?;
    fs::write(&path, text).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

pub fn write_default_config(project_root: &Path, name: &str) -> Result<()> {
    let mut cfg = AppConfig::default();
    cfg.project.name = name.to_string();
    save_app_config(project_root, &cfg)?;
    ensure_default_llm_config()?;
    Ok(())
}

