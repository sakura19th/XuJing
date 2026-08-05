use async_trait::async_trait;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CommandError {
    #[error("{0}")]
    Message(String),
}

#[derive(Debug, Clone)]
pub struct CommandResult {
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct CommandContext {
    pub project_name: Option<String>,
    pub model: Option<String>,
    pub sandbox: Option<String>,
    pub approval: Option<String>,
    pub provider: Option<String>,
    pub session_id: Option<String>,
    pub agent_thread: Option<String>,
}

#[async_trait]
pub trait SlashCommand: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;

    async fn execute(
        &self,
        args: &str,
        ctx: &CommandContext,
    ) -> Result<CommandResult, CommandError>;
}
