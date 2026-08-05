//! llm_io
use super::*;


pub fn global_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".xujing")
}

pub fn ensure_global_dir() -> Result<PathBuf> {
    let d = global_dir();
    fs::create_dir_all(&d).with_context(|| format!("create {}", d.display()))?;
    Ok(d)
}

/// 全局 LLM profiles 路径：`~/.xujing/llm.toml`。
pub fn llm_config_path() -> PathBuf {
    global_dir().join("llm.toml")
}

/// 将带注释的默认模板写入路径，并返回解析后的配置。
pub fn write_default_llm_toml_at(path: &Path) -> Result<LlmSection> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    fs::write(path, DEFAULT_LLM_TOML).with_context(|| format!("write {}", path.display()))?;
    let mut file: LlmConfigFile =
        toml::from_str(DEFAULT_LLM_TOML).context("parse default llm.toml template")?;
    file.llm.normalize()?;
    let _ = file.llm.merge_defaults();
    Ok(file.llm)
}

/// 将 LLM 配置写入指定路径（测试 / 迁移 / 显式保存；**整文件 serde，会丢掉注释**）。
pub fn save_llm_config_at(path: &Path, llm: &LlmSection) -> Result<()> {
    let mut llm = llm.clone();
    llm.normalize()?;
    let _ = llm.merge_defaults();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    let file = LlmConfigFile { llm };
    let text = toml::to_string_pretty(&file).context("serialize llm.toml")?;
    fs::write(path, text).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

/// 保存到 `~/.xujing/llm.toml`（整文件 serde，会丢掉注释；启动补缺请走 `read_llm_file`）。
pub fn save_llm_config(llm: &LlmSection) -> Result<()> {
    ensure_global_dir()?;
    save_llm_config_at(&llm_config_path(), llm)
}

/// 只用 toml_edit 改 `[llm].http_proxy`，保留注释与其它键（含 api_key）。
pub fn set_llm_http_proxy_at(path: &Path, proxy: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    let text = if path.exists() {
        fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?
    } else {
        DEFAULT_LLM_TOML.to_string()
    };
    let mut doc: DocumentMut = text
        .parse()
        .context("parse llm.toml (toml_edit Document)")?;
    let _ = patch_llm_document(&mut doc);
    if doc.get("llm").is_none() {
        doc.insert("llm", Item::Table(Table::new()));
    }
    let llm = doc
        .get_mut("llm")
        .and_then(|i| i.as_table_mut())
        .context("llm.toml missing [llm] table")?;
    llm["http_proxy"] = value(proxy.trim());
    let out = doc.to_string();
    fs::write(path, &out).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

/// 写入 `~/.xujing/llm.toml` 的 http_proxy。
pub fn set_llm_http_proxy(proxy: &str) -> Result<()> {
    ensure_global_dir()?;
    set_llm_http_proxy_at(&llm_config_path(), proxy)
}

/// 采样参数写入结果（便于 API 回显）。
#[derive(Debug, Clone)]
pub struct LlmProfileSampling {
    pub profile: String,
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub top_k: Option<f64>,
}

pub(super) fn validate_sampling(temperature: Option<f64>, top_p: Option<f64>, top_k: Option<f64>) -> Result<()> {
    if let Some(t) = temperature {
        if !(0.0..=2.0).contains(&t) || t.is_nan() {
            bail!("temperature 须在 0..=2（当前 {t}）");
        }
    }
    if let Some(p) = top_p {
        if !(0.0..=1.0).contains(&p) || p.is_nan() {
            bail!("top_p 须在 0..=1（当前 {p}）");
        }
    }
    if let Some(k) = top_k {
        if k.is_nan() || k < 0.0 || k.fract() != 0.0 {
            bail!("top_k 须为非负整数（当前 {k}）");
        }
    }
    Ok(())
}

/// 只用 toml_edit 改某 profile 的 temperature / extra_body.top_p|top_k，保留注释与其它键。
/// `None` = 清除该键（不传给接口）；`top_p`/`top_k` 写入 `extra_body`，其它扩展字段保留。
pub fn set_llm_profile_sampling_at(
    path: &Path,
    profile_name: &str,
    temperature: Option<f64>,
    top_p: Option<f64>,
    top_k: Option<f64>,
) -> Result<LlmProfileSampling> {
    let name = profile_name.trim();
    if name.is_empty() {
        bail!("profile 名不能为空");
    }
    validate_sampling(temperature, top_p, top_k)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    let text = if path.exists() {
        fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?
    } else {
        DEFAULT_LLM_TOML.to_string()
    };
    let mut doc: DocumentMut = text
        .parse()
        .context("parse llm.toml (toml_edit Document)")?;
    let _ = patch_llm_document(&mut doc);
    if doc.get("llm").is_none() {
        doc.insert("llm", Item::Table(Table::new()));
    }
    let llm = doc
        .get_mut("llm")
        .and_then(|i| i.as_table_mut())
        .context("llm.toml missing [llm] table")?;
    let profiles = llm
        .get_mut("profiles")
        .and_then(|i| i.as_table_mut())
        .context("llm.toml missing [llm.profiles]")?;
    let profile = profiles
        .get_mut(name)
        .and_then(|i| i.as_table_mut())
        .with_context(|| format!("未知 LLM profile：{name}"))?;

    match temperature {
        Some(t) => profile["temperature"] = value(t),
        None => {
            let _ = profile.remove("temperature");
        }
    }

    apply_extra_body_sampling(profile, top_p, top_k)?;

    let out = doc.to_string();
    fs::write(path, &out).with_context(|| format!("write {}", path.display()))?;
    Ok(LlmProfileSampling {
        profile: name.to_string(),
        temperature,
        top_p,
        top_k,
    })
}

/// 写入 `~/.xujing/llm.toml` 某 profile 的采样参数。
pub fn set_llm_profile_sampling(
    profile_name: &str,
    temperature: Option<f64>,
    top_p: Option<f64>,
    top_k: Option<f64>,
) -> Result<LlmProfileSampling> {
    ensure_global_dir()?;
    set_llm_profile_sampling_at(&llm_config_path(), profile_name, temperature, top_p, top_k)
}

pub(super) fn apply_extra_body_sampling(
    profile: &mut Table,
    top_p: Option<f64>,
    top_k: Option<f64>,
) -> Result<()> {
    let mut inline = match profile.get("extra_body") {
        Some(Item::Value(EditValue::InlineTable(t))) => t.clone(),
        Some(Item::Table(t)) => {
            let mut out = InlineTable::new();
            for (k, item) in t.iter() {
                if let Some(v) = item.as_value() {
                    out.insert(k, v.clone());
                }
            }
            out
        }
        Some(other) => bail!("extra_body 须为表（当前 {other}）"),
        None => InlineTable::new(),
    };

    match top_p {
        Some(p) => {
            inline.insert("top_p", EditValue::from(p));
        }
        None => {
            let _ = inline.remove("top_p");
        }
    }
    match top_k {
        Some(k) => {
            inline.insert("top_k", EditValue::from(k as i64));
        }
        None => {
            let _ = inline.remove("top_k");
        }
    }

    if inline.is_empty() {
        let _ = profile.remove("extra_body");
    } else {
        profile["extra_body"] = Item::Value(EditValue::InlineTable(inline));
    }
    Ok(())
}

/// 借鉴 Codex：用 DocumentMut 只插入缺失键，保留注释与既有键顺序。返回是否改过文档。
pub(super) fn patch_llm_document(doc: &mut DocumentMut) -> bool {
    let mut changed = false;

    if doc.get("llm").is_none() {
        doc.insert("llm", Item::Table(Table::new()));
        changed = true;
    }

    let Some(llm_item) = doc.get_mut("llm") else {
        return changed;
    };
    if !llm_item.is_table() {
        *llm_item = Item::Table(Table::new());
        changed = true;
    }
    let Some(llm) = llm_item.as_table_mut() else {
        return changed;
    };

    let need_schema = match llm.get("schema_version").and_then(|i| i.as_integer()) {
        Some(v) if v >= i64::from(CURRENT_LLM_SCHEMA) => false,
        _ => true,
    };
    if need_schema {
        llm["schema_version"] = value(i64::from(CURRENT_LLM_SCHEMA));
        changed = true;
    }

    if llm.get("http_proxy").is_none() {
        llm["http_proxy"] = value("");
        changed = true;
    }

    if llm.get("profiles").is_none() {
        llm.insert("profiles", Item::Table(Table::new()));
        changed = true;
    }
    if let Some(profiles_item) = llm.get_mut("profiles") {
        if !profiles_item.is_table() {
            *profiles_item = Item::Table(Table::new());
            changed = true;
        }
        if let Some(profiles) = profiles_item.as_table_mut() {
            for (name, provider, model, base_url, api_key) in [
                ("stub", "stub", "stub-model", "", ""),
                (
                    "openai",
                    "openai_compatible",
                    "gpt-4o-mini",
                    "https://api.openai.com/v1",
                    "",
                ),
                (
                    "compat",
                    "openai_compatible",
                    "your-model-id",
                    "https://your-openai-compatible-endpoint/v1",
                    "",
                ),
            ] {
                if !profiles.contains_key(name) {
                    let mut t = Table::new();
                    t["provider"] = value(provider);
                    t["model"] = value(model);
                    t["base_url"] = value(base_url);
                    t["api_key"] = value(api_key);
                    profiles.insert(name, Item::Table(t));
                    changed = true;
                }
            }
        }
    }

    if llm.get("routing").is_none() {
        llm.insert("routing", Item::Table(Table::new()));
        changed = true;
    }
    if let Some(routing_item) = llm.get_mut("routing") {
        if !routing_item.is_table() {
            *routing_item = Item::Table(Table::new());
            changed = true;
        }
        if let Some(routing) = routing_item.as_table_mut() {
            for key in default_routing_keys() {
                if !routing.contains_key(key) {
                    routing.insert(*key, value(""));
                    changed = true;
                }
            }
        }
    }

    changed
}

pub(super) fn read_llm_file(path: &Path) -> Result<LlmSection> {
    let text = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let mut doc: DocumentMut = text
        .parse()
        .context("parse llm.toml (toml_edit Document)")?;
    if patch_llm_document(&mut doc) {
        let patched = doc.to_string();
        fs::write(path, &patched).with_context(|| format!("write patched {}", path.display()))?;
        let mut file: LlmConfigFile =
            toml::from_str(&patched).context("parse llm.toml after patch")?;
        file.llm.normalize()?;
        let _ = file.llm.merge_defaults();
        return Ok(file.llm);
    }
    let mut file: LlmConfigFile = toml::from_str(&text).context("parse llm.toml")?;
    file.llm.normalize()?;
    let _ = file.llm.merge_defaults();
    Ok(file.llm)
}

/// 从项目 `xujing.toml` 尝试提取 `[llm]`（一次性迁移用）。
pub(super) fn try_migrate_llm_from_project(project_root: &Path) -> Result<Option<LlmSection>> {
    let path = project_root.join("xujing.toml");
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)?;
    let legacy: LegacyProjectToml = toml::from_str(&text).context("parse xujing.toml for llm migrate")?;
    let Some(mut llm) = legacy.llm else {
        return Ok(None);
    };
    // 空 profiles 且无扁平字段 → 视为无有效配置
    if llm.profiles.is_empty()
        && llm.provider.is_none()
        && llm.model.is_none()
        && llm.api_key.is_none()
    {
        return Ok(None);
    }
    llm.normalize()?;
    let _ = llm.merge_defaults();
    Ok(Some(llm))
}

/// 从项目 toml 去掉 `[llm]` 段并写回（迁移后清理）。
pub(super) fn strip_llm_from_project_toml(project_root: &Path) -> Result<()> {
    let path = project_root.join("xujing.toml");
    if !path.exists() {
        return Ok(());
    }
    let text = fs::read_to_string(&path)?;
    // 忽略未知 [llm]；只保留 AppConfig 字段
    let cfg: AppConfig = toml::from_str(&text).context("parse xujing.toml while stripping llm")?;
    let out = toml::to_string_pretty(&cfg).context("serialize xujing.toml")?;
    fs::write(&path, out).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

/// 从指定路径加载；若不存在则尝试从项目迁移，再否则写默认模板。
pub fn load_llm_config_at(path: &Path, project_root: Option<&Path>) -> Result<LlmSection> {
    if path.exists() {
        return read_llm_file(path);
    }

    if let Some(root) = project_root {
        if let Some(mut llm) = try_migrate_llm_from_project(root)? {
            let _ = llm.merge_defaults();
            save_llm_config_at(path, &llm)?;
            if let Err(e) = strip_llm_from_project_toml(root) {
                eprintln!("警告：已迁移 LLM 到 {}，但清理项目 xujing.toml 失败：{e}", path.display());
            } else {
                eprintln!(
                    "已将项目 xujing.toml 中的 [llm] 迁移到 {}，请勿再依赖项目内 [llm]。",
                    path.display()
                );
            }
            return Ok(llm);
        }
    }

    write_default_llm_toml_at(path)
}

/// 加载全局 LLM profiles（`~/.xujing/llm.toml`）；缺失时迁移或写默认。
pub fn load_llm_config(project_root: &Path) -> Result<LlmSection> {
    ensure_global_dir()?;
    load_llm_config_at(&llm_config_path(), Some(project_root))
}

/// 若全局 `llm.toml` 不存在则写出默认模板；已存在则补缺。
pub fn ensure_default_llm_config() -> Result<()> {
    ensure_global_dir()?;
    let path = llm_config_path();
    if path.exists() {
        let _ = read_llm_file(&path)?;
    } else {
        write_default_llm_toml_at(&path)?;
    }
    Ok(())
}
