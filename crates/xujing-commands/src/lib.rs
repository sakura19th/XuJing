//! Slash 指令：trait + Registry。

mod builtin;
mod command;
mod registry;

pub use builtin::{
    parse_mode_args, AgentCommand, CharacterCommand, CompactCommand, CraftCommand, DriveCommand,
    EditorCommand, ExtractCommand, ForkCommand, GcCommand, GoalAutoCommand, GoalCommand,
    GlobalCraftsCommand, HelpCommand, HistoryCommand, MaintainCommand, ModeChange, ModeCommand,
    ModelCommand, NewCommand, OutlineCommand, ResumeCommand, RewindCommand, SaveCommand,
    SceneCommand, SessionsCommand, SkipCommand, StatusCommand, StyleSampleCommand, UsageCommand,
    WorldbuildCommand, WriteCommand,
};
pub use command::{CommandContext, CommandError, CommandResult, SlashCommand};
pub use registry::CommandRegistry;
