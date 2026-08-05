//! 虚静 Web：JSON API + React SPA 静态托管。

mod compare_persist;
mod compare_state;
mod extract_state;
mod routes;
mod state;

pub use routes::build_router;
pub use state::AppState;

use anyhow::{Context, Result};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use xujing_db::open_db;

use crate::compare_state::CompareStore;
use crate::extract_state::GlobalExtractStore;

/// 启动 HTTP 服务，阻塞至取消。
pub async fn serve(project_root: &Path, addr: SocketAddr) -> Result<()> {
    let xujing_dir = project_root.join(".xujing");
    let db_path = xujing_dir.join("world.db");
    if !db_path.exists() {
        anyhow::bail!(
            "未找到 {}。请先 xujing init。",
            db_path.display()
        );
    }
    let conn = open_db(&db_path).context("open world.db")?;
    let project_id = std::fs::read_to_string(xujing_dir.join("project_id"))
        .unwrap_or_default()
        .trim()
        .to_string();
    let project_name = {
        use xujing_db::ProjectRepo;
        let repo = ProjectRepo::new(&conn);
        if !project_id.is_empty() {
            let _ = repo.purge_placeholders(&project_id);
            let _ = repo.purge_example_crafts(&project_id);
            repo.get_project(&project_id)
                .map(|p| p.name)
                .unwrap_or_else(|_| "虚静项目".into())
        } else if let Ok(p) = repo.get_first_project() {
            let _ = repo.purge_placeholders(&p.id);
            let _ = repo.purge_example_crafts(&p.id);
            p.name
        } else {
            "虚静项目".into()
        }
    };
    let project_id = if project_id.is_empty() {
        use xujing_db::ProjectRepo;
        ProjectRepo::new(&conn)
            .get_first_project()
            .map(|p| p.id)
            .unwrap_or_default()
    } else {
        project_id
    };

    let state = AppState {
        project_root: project_root.to_path_buf(),
        xujing_dir: xujing_dir.clone(),
        db_path,
        conn: Arc::new(Mutex::new(conn)),
        project_id,
        project_name,
        compare: CompareStore::new(),
        global_extract: GlobalExtractStore::new(),
    };

    let app = build_router(state);
    tracing::info!("虚静 Web 监听 http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("bind {addr}"))?;
    axum::serve(listener, app).await.context("serve")?;
    Ok(())
}
