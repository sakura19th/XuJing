//! global_crafts
use super::*;


#[derive(Debug, Deserialize, Default)]
pub(super) struct GlobalEffectsQuery {
    q: Option<String>,
    domain: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}

pub(super) async fn api_global_effects_list(
    Query(pq): Query<GlobalEffectsQuery>,
) -> Result<Json<JsonValue>, Response> {
    let offset = pq.offset.unwrap_or(0);
    let limit = pq.limit.unwrap_or(50).clamp(1, 500);
    let domain = pq
        .domain
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DOMAIN_PARAGRAPH_EFFECT);
    let conn = open_global_crafts_db()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let repo = GlobalCraftsRepo::new(&conn);
    let total = repo
        .count_effects(Some(domain), pq.q.as_deref())
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let effects = repo
        .list_effects_catalog(domain, pq.q.as_deref(), limit, offset)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(json!({
        "total": total,
        "offset": offset,
        "limit": limit,
        "domain": domain,
        "effects": effects,
    })))
}

pub(super) async fn api_global_effect_detail(
    Path(id): Path<String>,
) -> Result<Json<JsonValue>, Response> {
    let conn = open_global_crafts_db()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let repo = GlobalCraftsRepo::new(&conn);
    let row = repo
        .get_effect(&id)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let Some(row) = row else {
        return Err(err_json(StatusCode::NOT_FOUND, "效果卡不存在"));
    };
    Ok(Json(serde_json::to_value(row).unwrap_or(json!({}))))
}

pub(super) async fn api_global_crafts_export(
    Query(pq): Query<GlobalEffectsQuery>,
) -> Result<Response, Response> {
    let domain = pq.domain.as_deref();
    let conn = open_global_crafts_db()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let repo = GlobalCraftsRepo::new(&conn);
    let bundle = repo
        .export_bundle(domain)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let body = serde_json::to_string_pretty(&bundle)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    if let Ok(v) = HeaderValue::from_str("attachment; filename=\"global-crafts.json\"") {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }
    Ok((headers, body).into_response())
}

#[derive(Debug, Deserialize)]
pub(super) struct CreateEffectBody {
    name: String,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    when_to_use: String,
    #[serde(default)]
    prompt_block: String,
    #[serde(default)]
    domain: Option<String>,
}

pub(super) async fn api_global_effect_create(
    Json(body): Json<CreateEffectBody>,
) -> Result<Json<JsonValue>, Response> {
    let conn = open_global_crafts_db()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let repo = GlobalCraftsRepo::new(&conn);
    let id = repo
        .insert_effect(
            &body.name,
            body.slug.as_deref(),
            &body.when_to_use,
            &body.prompt_block,
            body.domain.as_deref(),
        )
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    let row = repo
        .get_effect(&id)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::INTERNAL_SERVER_ERROR, "创建后读取失败"))?;
    Ok(Json(serde_json::to_value(row).unwrap_or(json!({}))))
}

pub(super) async fn api_global_effect_update(
    Path(id): Path<String>,
    Json(patch): Json<GcEffectPatch>,
) -> Result<Json<JsonValue>, Response> {
    let conn = open_global_crafts_db()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let repo = GlobalCraftsRepo::new(&conn);
    repo.update_effect(&id, &patch)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    let row = repo
        .get_effect(&id)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "效果卡不存在"))?;
    Ok(Json(serde_json::to_value(row).unwrap_or(json!({}))))
}

pub(super) async fn api_global_effect_delete(Path(id): Path<String>) -> Result<Json<JsonValue>, Response> {
    let conn = open_global_crafts_db()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let repo = GlobalCraftsRepo::new(&conn);
    repo.delete_effect(&id)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
pub(super) struct MergeProposeBody {
    profile: String,
    #[serde(default)]
    domain: Option<String>,
}

pub(super) async fn api_global_effects_merge_propose(
    State(state): State<AppState>,
    Json(body): Json<MergeProposeBody>,
) -> Result<Json<JsonValue>, Response> {
    let profile_name = body.profile.trim();
    if profile_name.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "请选择模型 profile"));
    }
    let domain = body
        .domain
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DOMAIN_PARAGRAPH_EFFECT);
    if !xujing_db::is_known_global_craft_domain(domain) {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!("未知 domain：{domain}"),
        ));
    }

    let llm = load_llm_config(&state.project_root)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let profile = llm.profile(profile_name).ok_or_else(|| {
        err_json(
            StatusCode::BAD_REQUEST,
            format!("未知 profile「{profile_name}」"),
        )
    })?;
    let (_, provider) = build_llm_provider(profile, &llm.http_proxy)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    let stage = StageLlm {
        model: profile.model.clone(),
        temperature: profile.temperature,
        extra_body: profile.extra_body_json(),
    };
    let templates = default_templates_engine();

    let catalog_lines = {
        let conn = open_global_crafts_db()
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        let repo = GlobalCraftsRepo::new(&conn);
        let mut lines = Vec::new();
        let mut offset = 0usize;
        loop {
            let batch = repo
                .effects_merge_catalog_lines(domain, 100, offset)
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            if batch.is_empty() {
                break;
            }
            offset += batch.len();
            lines.extend(batch);
            if offset > 5000 {
                break;
            }
        }
        lines
    };

    let proposal = propose_effects_merge(
        provider,
        stage,
        domain,
        &catalog_lines,
        templates.as_ref(),
    )
    .await
    .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok(Json(json!({
        "domain": domain,
        "profile": profile_name,
        "clusters": proposal.clusters,
        "warnings": proposal.warnings,
    })))
}

#[derive(Debug, Deserialize)]
pub(super) struct MergeApplyCluster {
    keep_id: String,
    #[serde(default)]
    merge_ids: Vec<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    when_to_use: Option<String>,
    #[serde(default)]
    prompt_block: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct MergeApplyBody {
    #[serde(default)]
    clusters: Vec<MergeApplyCluster>,
}

pub(super) async fn api_global_effects_merge_apply(
    Json(body): Json<MergeApplyBody>,
) -> Result<Json<JsonValue>, Response> {
    if body.clusters.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "没有要合并的簇"));
    }
    let conn = open_global_crafts_db()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let repo = GlobalCraftsRepo::new(&conn);
    let mut applied = 0usize;
    let mut deleted_effect_ids = Vec::new();
    let mut warnings = Vec::new();
    for c in &body.clusters {
        let keep = c.keep_id.trim();
        if keep.is_empty() || c.merge_ids.is_empty() {
            warnings.push("跳过空簇".into());
            continue;
        }
        let patch = GcMergePatch {
            name: c.name.clone(),
            when_to_use: c.when_to_use.clone(),
            prompt_block: c.prompt_block.clone(),
        };
        let has_patch = patch
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_some()
            || patch
                .when_to_use
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_some()
            || patch
                .prompt_block
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_some();
        match repo.merge_effects(
            keep,
            &c.merge_ids,
            if has_patch { Some(&patch) } else { None },
        ) {
            Ok(stats) => {
                applied += 1;
                deleted_effect_ids.extend(c.merge_ids.iter().cloned());
                if stats.losers_deleted == 0 {
                    warnings.push(format!("簇 {keep}：未删除任何卡"));
                }
            }
            Err(e) => warnings.push(format!("簇 {keep} 失败：{e}")),
        }
    }
    Ok(Json(json!({
        "applied": applied,
        "deleted_effect_ids": deleted_effect_ids,
        "warnings": warnings,
    })))
}

pub(super) async fn api_global_variant_create(
    Path(effect_id): Path<String>,
    Json(body): Json<GcVariantInput>,
) -> Result<Json<JsonValue>, Response> {
    let conn = open_global_crafts_db()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let repo = GlobalCraftsRepo::new(&conn);
    let id = repo
        .add_variant(&effect_id, &body)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    let row = repo
        .get_variant(&id)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::INTERNAL_SERVER_ERROR, "创建后读取失败"))?;
    Ok(Json(serde_json::to_value(row).unwrap_or(json!({}))))
}

pub(super) async fn api_global_variant_update(
    Path(id): Path<String>,
    Json(patch): Json<GcVariantPatch>,
) -> Result<Json<JsonValue>, Response> {
    let conn = open_global_crafts_db()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let repo = GlobalCraftsRepo::new(&conn);
    repo.update_variant(&id, &patch)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    let row = repo
        .get_variant(&id)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "variant 不存在"))?;
    Ok(Json(serde_json::to_value(row).unwrap_or(json!({}))))
}

pub(super) async fn api_global_variant_delete(Path(id): Path<String>) -> Result<Json<JsonValue>, Response> {
    let conn = open_global_crafts_db()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let repo = GlobalCraftsRepo::new(&conn);
    repo.delete_variant(&id)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(json!({ "ok": true })))
}
