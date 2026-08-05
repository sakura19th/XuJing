use crate::compare_state::CompareStore;
use crate::extract_state::GlobalExtractStore;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use rusqlite::Connection;

#[derive(Clone)]
pub struct AppState {
    pub project_root: PathBuf,
    pub xujing_dir: PathBuf,
    pub db_path: PathBuf,
    pub conn: Arc<Mutex<Connection>>,
    pub project_id: String,
    pub project_name: String,
    pub compare: CompareStore,
    pub global_extract: GlobalExtractStore,
}

