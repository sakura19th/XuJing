//! settings
use super::*;

pub(super) async fn api_settings_project_get(
    State(state): State<AppState>,
) -> Result<Json<AppConfig>, Response> {
    let cfg = load_config(&state.project_root)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(cfg))
}

pub(super) async fn api_settings_project_put(
    State(state): State<AppState>,
    Json(cfg): Json<AppConfig>,
) -> Result<Json<JsonValue>, Response> {
    require_unlocked(&state)?;
    save_app_config(&state.project_root, &cfg).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(json!({"ok": true})))
}

pub(super) fn doc_path(state: &AppState, name: &str) -> Result<PathBuf, Response> {
    match name {
        "PROJECT" | "WORLD" | "NARRATIVE" => Ok(state.project_root.join(format!("{name}.md"))),
        "AGENTS" => Ok(xujing_core::global_dir().join("AGENTS.md")),
        _ => Err(err_json(StatusCode::BAD_REQUEST, "未知文档名")),
    }
}

pub(super) async fn api_settings_doc_get(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<JsonValue>, Response> {
    let path = doc_path(&state, &name)?;
    let content = if path.exists() {
        std::fs::read_to_string(&path)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    } else {
        String::new()
    };
    Ok(Json(json!({
        "name": name,
        "path": path.display().to_string(),
        "content": content,
    })))
}

#[derive(Deserialize)]
pub(super) struct DocBody {
    content: String,
}

pub(super) async fn api_settings_doc_put(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(body): Json<DocBody>,
) -> Result<Json<JsonValue>, Response> {
    require_unlocked(&state)?;
    if body.content.len() > INSTRUCTION_BYTE_LIMIT * 4 {
        return Err(err_json(StatusCode::BAD_REQUEST, "文档过大"));
    }
    let path = doc_path(&state, &name)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }
    std::fs::write(&path, &body.content)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(json!({"ok": true})))
}

pub(super) fn mask_key(key: &str) -> String {
    if key.is_empty() {
        return String::new();
    }
    if key.len() <= 4 {
        return "****".into();
    }
    format!("{}…{}", &key[..2], &key[key.len() - 2..])
}

pub(super) async fn api_settings_llm_get(
    State(state): State<AppState>,
) -> Result<Json<JsonValue>, Response> {
    let llm = load_llm_config(&state.project_root)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let profiles: Map<String, JsonValue> = llm
        .profiles
        .iter()
        .map(|(name, p)| {
            (
                name.clone(),
                json!({
                    "provider": p.provider,
                    "model": p.model,
                    "base_url": p.base_url,
                    "api_key_masked": mask_key(&p.api_key),
                    "has_api_key": !p.api_key.is_empty(),
                    "temperature": p.temperature,
                    "top_p": p.top_p(),
                    "top_k": p.top_k(),
                    "has_extra_body": p.extra_body.is_some(),
                }),
            )
        })
        .collect();
    Ok(Json(json!({
        "schema_version": llm.schema_version,
        "default": llm.default,
        "routing": llm.routing,
        "http_proxy": llm.http_proxy,
        "profiles": profiles,
        "path": xujing_core::llm_config_path().display().to_string(),
        "note": "本页可写 http_proxy 与各 profile 的 temperature/top_p/top_k；API Key / 其它 extra_body / routing 请用 CLI 或编辑 ~/.xujing/llm.toml。改后需重启 xujing run / serve 才生效。",
    })))
}

#[derive(Debug, Deserialize)]
pub(super) struct LlmSettingsBody {
    /// 有则更新代理（空字符串=直连）。
    http_proxy: Option<String>,
    /// 有则更新该 profile 的采样参数（缺省字段=清除，不传给接口）。
    profile: Option<String>,
    temperature: Option<f64>,
    top_p: Option<f64>,
    top_k: Option<f64>,
}

pub(super) async fn api_settings_llm_put(
    State(state): State<AppState>,
    Json(body): Json<LlmSettingsBody>,
) -> Result<Json<JsonValue>, Response> {
    require_unlocked(&state)?;
    if body.http_proxy.is_none() && body.profile.is_none() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "请求体须含 http_proxy 和/或 profile（采样参数）",
        ));
    }

    let mut out = Map::new();
    out.insert("ok".into(), json!(true));

    if let Some(proxy) = body.http_proxy.as_ref() {
        set_llm_http_proxy(proxy.trim())
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        out.insert("http_proxy".into(), json!(proxy.trim()));
    }

    if let Some(profile) = body.profile.as_ref() {
        let saved =
            set_llm_profile_sampling(profile.trim(), body.temperature, body.top_p, body.top_k)
                .map_err(|e| {
                    let msg = e.to_string();
                    let code = if msg.contains("未知 LLM profile")
                        || msg.contains("须在")
                        || msg.contains("须为")
                    {
                        StatusCode::BAD_REQUEST
                    } else {
                        StatusCode::INTERNAL_SERVER_ERROR
                    };
                    err_json(code, msg)
                })?;
        out.insert(
            "sampling".into(),
            json!({
                "profile": saved.profile,
                "temperature": saved.temperature,
                "top_p": saved.top_p,
                "top_k": saved.top_k,
            }),
        );
    }

    out.insert(
        "note".into(),
        json!("已写入 ~/.xujing/llm.toml；重启 CLI/serve 后生效"),
    );
    Ok(Json(JsonValue::Object(out)))
}

pub(super) fn resolve_agent(
    kind: &str,
    state: &AppState,
) -> Result<(PathBuf, String, bool), Response> {
    let specs: &[(&str, &[&str], Vec<PathBuf>)] = &[
        (
            "narrative",
            &["config", "narrative_agent.json"],
            vec![
                state
                    .project_root
                    .join("config")
                    .join("narrative_agent.json"),
                repo_config_dir().join("narrative_agent.json"),
            ],
        ),
        (
            "worldbuild",
            &["config", "worldbuild_agent.json"],
            vec![
                state
                    .project_root
                    .join("config")
                    .join("worldbuild_agent.json"),
                repo_config_dir().join("worldbuild_agent.json"),
            ],
        ),
        (
            "outline",
            &["config", "outline_agent.json"],
            vec![
                state.project_root.join("config").join("outline_agent.json"),
                repo_config_dir().join("outline_agent.json"),
            ],
        ),
        (
            "body",
            &["config", "body_agent.json"],
            vec![
                state.project_root.join("config").join("body_agent.json"),
                repo_config_dir().join("body_agent.json"),
            ],
        ),
        (
            "maintain",
            &["config", "maintain_agent.json"],
            vec![
                state
                    .project_root
                    .join("config")
                    .join("maintain_agent.json"),
                repo_config_dir().join("maintain_agent.json"),
            ],
        ),
        (
            "character",
            &["config", "character_agent.json"],
            vec![
                state
                    .project_root
                    .join("config")
                    .join("character_agent.json"),
                repo_config_dir().join("character_agent.json"),
            ],
        ),
        (
            "shuangdian",
            &["config", "shuangdian_agent.json"],
            vec![
                state
                    .project_root
                    .join("config")
                    .join("shuangdian_agent.json"),
                repo_config_dir().join("shuangdian_agent.json"),
            ],
        ),
        (
            "editor",
            &["config", "editor_agent.json"],
            vec![
                state.project_root.join("config").join("editor_agent.json"),
                repo_config_dir().join("editor_agent.json"),
            ],
        ),
        (
            "polish",
            &["config", "polish_agent.json"],
            vec![
                state.project_root.join("config").join("polish_agent.json"),
                repo_config_dir().join("polish_agent.json"),
            ],
        ),
        (
            "drive",
            &["config", "drive_agent.json"],
            vec![
                state.project_root.join("config").join("drive_agent.json"),
                repo_config_dir().join("drive_agent.json"),
            ],
        ),
        (
            "checklist",
            &[".xujing", "worldbuild_checklist.json"],
            vec![
                state.xujing_dir.join("worldbuild_checklist.json"),
                state
                    .project_root
                    .join("config")
                    .join("worldbuild_checklist.json"),
                repo_config_dir().join("worldbuild_checklist.json"),
            ],
        ),
        (
            "lore",
            &[".xujing", "lore_entry_types.json"],
            vec![
                state.xujing_dir.join("lore_entry_types.json"),
                state
                    .project_root
                    .join("config")
                    .join("lore_entry_types.json"),
                repo_config_dir().join("lore_entry_types.json"),
            ],
        ),
        (
            "craft",
            &["config", "craft_types.json"],
            vec![
                state.project_root.join("config").join("craft_types.json"),
                repo_config_dir().join("craft_types.json"),
            ],
        ),
    ];

    let entry = specs
        .iter()
        .find(|(k, _, _)| *k == kind)
        .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "未知 agent kind"))?;

    let write_path = entry
        .1
        .iter()
        .fold(state.project_root.clone(), |p, seg| p.join(seg));
    for cand in &entry.2 {
        if cand.is_file() {
            let content = std::fs::read_to_string(cand)
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            let is_override = cand == &write_path;
            return Ok((cand.clone(), content, is_override));
        }
    }
    Ok((write_path, "{}".into(), false))
}

pub(super) async fn api_settings_agent_get(
    State(state): State<AppState>,
    Path(kind): Path<String>,
) -> Result<Json<JsonValue>, Response> {
    let (path, content, is_override) = resolve_agent(&kind, &state)?;
    // validate JSON
    let parsed: JsonValue = serde_json::from_str(&content).unwrap_or(JsonValue::Null);
    Ok(Json(json!({
        "kind": kind,
        "path": path.display().to_string(),
        "is_project_override": is_override,
        "content": content,
        "json": parsed,
    })))
}

#[derive(Deserialize)]
pub(super) struct AgentBody {
    content: String,
}

pub(super) async fn api_settings_agent_put(
    State(state): State<AppState>,
    Path(kind): Path<String>,
    Json(body): Json<AgentBody>,
) -> Result<Json<JsonValue>, Response> {
    require_unlocked(&state)?;
    // validate JSON
    let _: JsonValue = serde_json::from_str(&body.content)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, format!("无效 JSON：{e}")))?;

    let write_rel: &[&str] = match kind.as_str() {
        "narrative" => &["config", "narrative_agent.json"],
        "worldbuild" => &["config", "worldbuild_agent.json"],
        "outline" => &["config", "outline_agent.json"],
        "body" => &["config", "body_agent.json"],
        "maintain" => &["config", "maintain_agent.json"],
        "character" => &["config", "character_agent.json"],
        "shuangdian" => &["config", "shuangdian_agent.json"],
        "editor" => &["config", "editor_agent.json"],
        "polish" => &["config", "polish_agent.json"],
        "drive" => &["config", "drive_agent.json"],
        "checklist" => &[".xujing", "worldbuild_checklist.json"],
        "lore" => &[".xujing", "lore_entry_types.json"],
        "craft" => &["config", "craft_types.json"],
        _ => return Err(err_json(StatusCode::BAD_REQUEST, "未知 agent kind")),
    };
    let path = write_rel
        .iter()
        .fold(state.project_root.clone(), |p, seg| p.join(seg));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }
    std::fs::write(&path, &body.content)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(
        json!({"ok": true, "path": path.display().to_string()}),
    ))
}
