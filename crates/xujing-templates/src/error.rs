use thiserror::Error;

#[derive(Debug, Error)]
pub enum TemplateError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("render: {0}")]
    Render(String),
    #[error("not found: {0}")]
    NotFound(String),
}
