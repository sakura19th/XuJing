//! 写回结果类型（实际 SQLite commit 在 xujing-db）。

use thiserror::Error;

#[derive(Debug, Clone)]
pub struct WritebackResult {
    pub output_id: String,
    pub applied: usize,
    pub skipped: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Error)]
pub enum WritebackError {
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("commit failed: {0}")]
    Commit(String),
}
