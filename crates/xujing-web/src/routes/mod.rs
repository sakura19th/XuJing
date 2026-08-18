//! JSON API + SPA 静态托管。

use crate::compare_persist::{self, CompareRunListItem};
use crate::compare_state::{CompareRunLive, CompareRunSnapshot, CompareRunStatus};
use crate::extract_state::{self, GlobalExtractJob, GlobalExtractStatus, GlobalExtractSummary};
use crate::state::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value as JsonValue};
use std::convert::Infallible;
use std::path::PathBuf;
use std::time::Duration;
use tower_http::services::{ServeDir, ServeFile};
use xujing_core::{
    format_session_time, load_config, load_llm_config, save_app_config, set_llm_http_proxy,
    set_llm_profile_sampling, AppConfig, CliLockInfo, JsonlSessionStore, ProjectLock, SessionStore,
    INSTRUCTION_BYTE_LIMIT, resolve_extractor_root,
};
use xujing_db::{
    delete_row, display_chapter_heading, editable_columns, get_row_as_json, insert_row,
    is_editable_table, list_user_tables, open_global_crafts_db, query_table_page,
    table_row_key_column, update_row, CraftsBundle, GcEffectPatch, GcMergePatch, GcVariantInput,
    GcVariantPatch, GlobalCraftsRepo, ProjectRepo, DOMAIN_CHARACTER_CASE, DOMAIN_CHAPTER_OUTLINE,
    DOMAIN_FORESHADOWING, DOMAIN_PARAGRAPH_EFFECT, DOMAIN_SHUANGDIAN, DOMAIN_VOLUME_OUTLINE,
    DOMAIN_WORLDVIEW, DOMAIN_WRITING_STYLE, EDITABLE_TABLES, GLOBAL_CATALOG_FULL_LIMIT,
};
use xujing_craft::{
    default_templates_engine, has_fallback_degraded, list_extractor_novels,
    propose_effects_merge, run_global_all, ChapterOutlineExtractor, CharacterCaseExtractor,
    EvolutionInput, ExtractProgress, ExtractSlice, ForeshadowingExtractor, GcAllExtractors,
    GcAllOpts, ParagraphEffectExtractor, ShuangdianGcExtractor, StageLlm, VolumeOutlineExtractor,
    WorldviewExtractor, WritingStyleGcExtractor,
};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tokio::sync::mpsc;
use xujing_llm::{
    build_llm_provider, fallback_audit_system, fallback_generate_system, run_compare,
    CandidateSnapshot, ChatMessage, CompareAuditor, CompareEvent, CompareGenerator, CompareInput,
    LlmRequest, LlmStreamEvent, MAX_GENERATORS, MIN_GENERATORS,
};
use xujing_templates::{render_selection_revise, TemplateEngine};

pub fn build_router(state: AppState) -> Router {
    let static_dir = static_dir_path();
    let index = static_dir.join("index.html");
    let spa = ServeDir::new(&static_dir).not_found_service(ServeFile::new(&index));

    Router::new()
        .route("/api/meta", get(api_meta))
        .route("/api/lock", get(api_lock))
        .route("/ws/lock", get(ws_lock))
        .route("/api/outputs", get(api_outputs_list))
        .route("/api/outputs/{id}", get(api_output_detail))
        .route("/api/sessions", get(api_sessions_list))
        .route("/api/sessions/{id}", get(api_session_detail))
        .route("/api/chapters", get(api_chapters_list))
        .route("/api/chapters/export.txt", get(api_chapters_export_txt))
        .route("/api/chapters/{id}", get(api_chapter_detail))
        .route(
            "/api/chapters/{id}/revisions",
            get(api_chapter_revisions_list),
        )
        .route(
            "/api/chapters/{id}/revisions/{rev_id}",
            get(api_chapter_revision_detail),
        )
        .route(
            "/api/chapters/{id}/revisions/{rev_id}/restore",
            post(api_chapter_revision_restore),
        )
        .route(
            "/api/chapters/{id}/revise-selection",
            post(api_chapter_revise_selection),
        )
        .route("/api/db/tables", get(api_db_tables))
        .route("/api/crafts/export", get(api_crafts_export))
        .route("/api/crafts/import", post(api_crafts_import))
        .route(
            "/api/global-crafts/effects",
            get(api_global_effects_list).post(api_global_effect_create),
        )
        .route(
            "/api/global-crafts/effects/merge-propose",
            post(api_global_effects_merge_propose),
        )
        .route(
            "/api/global-crafts/effects/merge-apply",
            post(api_global_effects_merge_apply),
        )
        .route(
            "/api/global-crafts/effects/{id}",
            get(api_global_effect_detail)
                .put(api_global_effect_update)
                .delete(api_global_effect_delete),
        )
        .route(
            "/api/global-crafts/effects/{id}/variants",
            post(api_global_variant_create),
        )
        .route(
            "/api/global-crafts/variants/{id}",
            put(api_global_variant_update).delete(api_global_variant_delete),
        )
        .route("/api/global-crafts/export", get(api_global_crafts_export))
        .route(
            "/api/global-crafts/extractor-novels",
            get(api_global_extractor_novels),
        )
        .route(
            "/api/global-crafts/extract",
            post(api_global_extract_start),
        )
        .route(
            "/api/global-crafts/extract/{id}",
            get(api_global_extract_status),
        )
        .route(
            "/api/global-crafts/extract/{id}/confirm",
            post(api_global_extract_confirm),
        )
        .route(
            "/api/global-crafts/extract/{id}/discard",
            post(api_global_extract_discard),
        )
        .route(
            "/api/db/{table}",
            get(api_db_table_page).post(api_db_insert),
        )
        .route(
            "/api/db/{table}/{id}",
            get(api_db_row).put(api_db_update).delete(api_db_delete),
        )
        .route(
            "/api/settings/project",
            get(api_settings_project_get).put(api_settings_project_put),
        )
        .route(
            "/api/settings/doc/{name}",
            get(api_settings_doc_get).put(api_settings_doc_put),
        )
        .route(
            "/api/settings/llm",
            get(api_settings_llm_get).put(api_settings_llm_put),
        )
        .route(
            "/api/settings/agent/{kind}",
            get(api_settings_agent_get).put(api_settings_agent_put),
        )
        .route("/api/compare/profiles", get(api_compare_profiles))
        .route(
            "/api/compare/runs",
            get(api_compare_runs_list).post(api_compare_runs_create),
        )
        .route("/api/compare/runs/{id}", get(api_compare_run_get))
        .route(
            "/api/compare/runs/{id}/events",
            get(api_compare_run_events),
        )
        .route("/api/compare/runs/{id}/save", post(api_compare_run_save))
        .route("/api/edit/{*rest}", post(edit_forbidden))
        .fallback_service(spa)
        .with_state(state)
}

pub(super) fn static_dir_path() -> PathBuf {
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("static");
    if from_manifest.is_dir() {
        return from_manifest;
    }
    xujing_assets::static_dir().unwrap_or(from_manifest)
}

pub(super) fn repo_config_dir() -> PathBuf {
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("config");
    if from_manifest.is_dir() {
        return from_manifest;
    }
    xujing_assets::config_dir().unwrap_or(from_manifest)
}

#[derive(Serialize)]
pub(super) struct LockJson {
    held: bool,
    info: Option<CliLockInfo>,
    message: String,
}

pub(super) fn read_lock(state: &AppState) -> LockJson {
    let lock = ProjectLock::new(&state.xujing_dir);
    match lock.read() {
        Ok(Some(info)) => {
            let held = lock.is_held().unwrap_or(true);
            if held {
                LockJson {
                    held: true,
                    info: Some(info),
                    message: "CLI 占用中".into(),
                }
            } else {
                LockJson {
                    held: false,
                    info: None,
                    message: "空闲（stale 锁已忽略）".into(),
                }
            }
        }
        Ok(None) => LockJson {
            held: false,
            info: None,
            message: "空闲".into(),
        },
        Err(e) => LockJson {
            held: false,
            info: None,
            message: format!("读锁失败：{e}"),
        },
    }
}

pub(super) fn require_unlocked(state: &AppState) -> Result<(), Response> {
    let lock = read_lock(state);
    if lock.held {
        Err((StatusCode::FORBIDDEN, Json(json!({"error": "CLI 占用中，拒绝写操作"}))).into_response())
    } else {
        Ok(())
    }
}

pub(super) fn err_json(status: StatusCode, msg: impl ToString) -> Response {
    (status, Json(json!({"error": msg.to_string()}))).into_response()
}
mod meta_lock;
use meta_lock::*;
mod outputs;
use outputs::*;
mod chapters;
use chapters::*;
mod sessions;
use sessions::*;
mod db_tables;
use db_tables::*;
mod project_crafts;
use project_crafts::*;
mod global_crafts;
use global_crafts::*;
mod global_extract;
use global_extract::*;
mod db_edit;
use db_edit::*;
mod settings;
use settings::*;
mod ws_lock;
use ws_lock::*;
mod compare;
use compare::*;
#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tempfile::tempdir;
    use tower::ServiceExt;
    use xujing_core::ProjectLock;
    use xujing_db::{open_db, ProjectRepo};

    async fn setup_state() -> (AppState, tempfile::TempDir) {
        let dir = tempdir().unwrap();
        let xujing = dir.path().join(".xujing");
        std::fs::create_dir_all(&xujing).unwrap();
        let db_path = xujing.join("world.db");
        let conn = open_db(&db_path).unwrap();
        let repo = ProjectRepo::new(&conn);
        let p = repo
            .create_project("测", dir.path().to_str().unwrap())
            .unwrap();
        let _ = repo.insert_scene(&p.id, "酒馆", "嘈杂").unwrap();
        std::fs::write(xujing.join("project_id"), &p.id).unwrap();
        // minimal project toml
        std::fs::write(
            dir.path().join("xujing.toml"),
            "[project]\nname = \"测\"\n",
        )
        .unwrap();
        // placeholder static
        let static_dir = static_dir_path();
        std::fs::create_dir_all(&static_dir).ok();
        if !static_dir.join("index.html").exists() {
            std::fs::write(
                static_dir.join("index.html"),
                "<!doctype html><title>xujing</title>",
            )
            .ok();
        }
        let state = AppState {
            project_root: dir.path().to_path_buf(),
            xujing_dir: xujing,
            db_path,
            conn: std::sync::Arc::new(std::sync::Mutex::new(conn)),
            project_id: p.id,
            project_name: "测".into(),
            compare: crate::compare_state::CompareStore::new(),
            global_extract: crate::extract_state::GlobalExtractStore::new(),
        };
        (state, dir)
    }

    #[tokio::test]
    async fn api_lock_meta_outputs_db_ok() {
        let (state, _dir) = setup_state().await;
        let app = build_router(state);
        for uri in [
            "/api/lock",
            "/api/meta",
            "/api/outputs",
            "/api/sessions",
            "/api/chapters",
            "/api/chapters/export.txt",
            "/api/db/tables",
            "/api/db/scenes",
            "/api/settings/project",
        ] {
            let res = app
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK, "{uri}");
            let _ = res.into_body().collect().await.unwrap();
        }
    }

    #[tokio::test]
    async fn edit_forbidden_when_locked() {
        let (state, _dir) = setup_state().await;
        let lock = ProjectLock::new(&state.xujing_dir);
        lock.try_acquire("test-sess").unwrap();
        let app = build_router(state.clone());
        let res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/db/scenes")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"name":"x","description":"y"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
        let _ = lock.force_unlock();
    }
}
