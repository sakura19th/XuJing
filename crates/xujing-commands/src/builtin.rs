use crate::{CommandContext, CommandError, CommandResult, SlashCommand};
use async_trait::async_trait;
use xujing_core::{ApprovalPolicy, DbSandbox};

pub struct HelpCommand;

#[async_trait]
impl SlashCommand for HelpCommand {
    fn name(&self) -> &str {
        "help"
    }

    fn description(&self) -> &str {
        "列出可用指令"
    }

    async fn execute(
        &self,
        _args: &str,
        _ctx: &CommandContext,
    ) -> Result<CommandResult, CommandError> {
        Ok(CommandResult {
            message: "可用指令：\n\
/help /status /mode\n\
/sessions /new /resume [id] /fork [turn] /rewind /compact\n\
/agent [main|worldbuild|outline|body|maintain|character|shuangdian|editor|polish|drive|lore]  /skip  /worldbuild  /outline  /write  /drive  /maintain  /editor\n\
/goal [目标|pause|resume|clear|status]  /goal-auto [目标|…]  /extract [run|reverse|resume|back|runs]  /gc|/global-crafts [run|resume|runs]  /style-sample [期望|gen|save]  /craft  /usage\n\
/scene /character /model /history /save\n\
/rewind：↑↓ 选择要改口的用户消息 · Enter 回到发送前并可改口重发 · Esc 取消\n\
Idle：Shift+Enter 换行 · Tab 补全（↑↓ 预览栏 · Enter 确认）· 闪烁光标\n\
左侧「回合」列表：悬停看你/虚静缩略 · 点击跳转到该轮（只滚不改口）· 窄屏点标题「回合」展开\n\
PgUp/PgDn：主聊翻页 · 思维链：鼠标悬停侧栏滚轮或 Alt+↑/↓\n\
生成中：Esc 中断 · Enter 纠偏（仅主输出）· Tab 排队\n\
状态提取中：Esc 中断 · Enter/Tab 排队（提取完成后按序执行；不可纠偏)"
                .into(),
        })
    }
}

pub struct StatusCommand;

#[async_trait]
impl SlashCommand for StatusCommand {
    fn name(&self) -> &str {
        "status"
    }

    fn description(&self) -> &str {
        "显示当前会话/项目状态"
    }

    async fn execute(
        &self,
        _args: &str,
        ctx: &CommandContext,
    ) -> Result<CommandResult, CommandError> {
        Ok(CommandResult {
            message: format!(
                "项目: {}\n会话: {}\nAgent: {}\n模型: {}\nProvider: {}\n沙箱: {}\n审批: {}",
                ctx.project_name.as_deref().unwrap_or("(无)"),
                ctx.session_id.as_deref().unwrap_or("(无)"),
                ctx.agent_thread.as_deref().unwrap_or("main"),
                ctx.model.as_deref().unwrap_or("(默认)"),
                ctx.provider.as_deref().unwrap_or("(stub)"),
                ctx.sandbox.as_deref().unwrap_or("workspace-write"),
                ctx.approval.as_deref().unwrap_or("on-request"),
            ),
        })
    }
}

#[derive(Debug, Clone)]
pub struct ModeChange {
    pub sandbox: Option<DbSandbox>,
    pub approval: Option<ApprovalPolicy>,
}

pub struct ModeCommand;

#[async_trait]
impl SlashCommand for ModeCommand {
    fn name(&self) -> &str {
        "mode"
    }

    fn description(&self) -> &str {
        "切换沙箱或审批策略"
    }

    async fn execute(
        &self,
        args: &str,
        ctx: &CommandContext,
    ) -> Result<CommandResult, CommandError> {
        let args = args.trim();
        if args.is_empty() {
            return Ok(CommandResult {
                message: format!(
                    "当前：{} × {}\n用法：/mode sandbox <值> 或 /mode approval <值> 或 /mode <沙箱值>",
                    ctx.sandbox.as_deref().unwrap_or("workspace-write"),
                    ctx.approval.as_deref().unwrap_or("on-request"),
                ),
            });
        }

        let change = parse_mode_args(args)?;
        let mut parts = Vec::new();
        if let Some(s) = change.sandbox {
            parts.push(format!("沙箱 → {}", s.as_str()));
        }
        if let Some(a) = change.approval {
            parts.push(format!("审批 → {}", a.as_str()));
        }
        let marker = format!(
            "__MODE__{}__{}__",
            change.sandbox.map(|s| s.as_str()).unwrap_or(""),
            change.approval.map(|a| a.as_str()).unwrap_or(""),
        );
        Ok(CommandResult {
            message: format!("{marker}{}", parts.join("；")),
        })
    }
}

pub fn parse_mode_args(args: &str) -> Result<ModeChange, CommandError> {
    let parts: Vec<&str> = args.split_whitespace().collect();
    match parts.as_slice() {
        ["sandbox", v] => {
            let s = DbSandbox::parse(v)
                .ok_or_else(|| CommandError::Message(format!("未知沙箱值：{v}")))?;
            Ok(ModeChange {
                sandbox: Some(s),
                approval: None,
            })
        }
        ["approval", v] => {
            let a = ApprovalPolicy::parse(v)
                .ok_or_else(|| CommandError::Message(format!("未知审批值：{v}")))?;
            Ok(ModeChange {
                sandbox: None,
                approval: Some(a),
            })
        }
        [v] => {
            if let Some(s) = DbSandbox::parse(v) {
                Ok(ModeChange {
                    sandbox: Some(s),
                    approval: None,
                })
            } else if let Some(a) = ApprovalPolicy::parse(v) {
                Ok(ModeChange {
                    sandbox: None,
                    approval: Some(a),
                })
            } else {
                Err(CommandError::Message(format!("无法解析：{v}。试 /help")))
            }
        }
        _ => Err(CommandError::Message(
            "用法：/mode sandbox <值> | /mode approval <值> | /mode <值>".into(),
        )),
    }
}

/// CLI 侧解析这些 marker 执行真正逻辑；命令只发出意图。
macro_rules! marker_cmd {
    ($name:ident, $cmd:expr, $desc:expr, $marker:expr) => {
        pub struct $name;

        #[async_trait]
        impl SlashCommand for $name {
            fn name(&self) -> &str {
                $cmd
            }
            fn description(&self) -> &str {
                $desc
            }
            async fn execute(
                &self,
                args: &str,
                _ctx: &CommandContext,
            ) -> Result<CommandResult, CommandError> {
                Ok(CommandResult {
                    message: format!("{}{}", $marker, args.trim()),
                })
            }
        }
    };
}

marker_cmd!(SessionsCommand, "sessions", "列出会话", "__SESSIONS__");
marker_cmd!(NewCommand, "new", "新开一个会话", "__NEW__");
marker_cmd!(ResumeCommand, "resume", "恢复会话", "__RESUME__");
marker_cmd!(ForkCommand, "fork", "从某回合分叉会话", "__FORK__");
marker_cmd!(RewindCommand, "rewind", "同会话改口：↑↓选择用户消息", "__REWIND__");
marker_cmd!(CompactCommand, "compact", "压缩较早回合", "__COMPACT__");
marker_cmd!(AgentCommand, "agent", "切换 agent 线程", "__AGENT__");
marker_cmd!(CraftCommand, "craft", "列出叙事技法", "__CRAFT__");
marker_cmd!(UsageCommand, "usage", "查看用量统计", "__USAGE__");
marker_cmd!(SceneCommand, "scene", "列出/切换场景", "__SCENE__");
marker_cmd!(CharacterCommand, "character", "列出/查看角色", "__CHARACTER__");
marker_cmd!(ModelCommand, "model", "列出/切换命名模型 profile", "__MODEL__");
marker_cmd!(HistoryCommand, "history", "查看最近 transcript", "__HISTORY__");
marker_cmd!(SaveCommand, "save", "显式保存会话元数据", "__SAVE__");
marker_cmd!(SkipCommand, "skip", "延后建设定，进入主叙事", "__SKIP__");
marker_cmd!(WorldbuildCommand, "worldbuild", "建设定进度/进入线程/audit", "__WORLDBUILD__");
marker_cmd!(OutlineCommand, "outline", "大纲进度/进入线程/audit", "__OUTLINE__");
marker_cmd!(
    WriteCommand,
    "write",
    "默认写章 Drive：/write <章号> [要求]|status|audit",
    "__WRITE__"
);
marker_cmd!(
    DriveCommand,
    "drive",
    "Drive 写章（同 /write）：/drive <章号> [要求]",
    "__DRIVE__"
);
marker_cmd!(MaintainCommand, "maintain", "库维护进度/进入线程/audit", "__MAINTAIN__");
marker_cmd!(EditorCommand, "editor", "编辑审定/进入线程/audit", "__EDITOR__");
marker_cmd!(GoalCommand, "goal", "跨域 Goal：交互确认编排", "__GOAL__");
marker_cmd!(
    GoalAutoCommand,
    "goal-auto",
    "跨域 Goal：无人值守自动编排",
    "__GOAL_AUTO__"
);

/// `/extract` 列出；`/extract run` 技法提取；`/extract reverse` 逆向写世界；`resume`/`back`/`runs`。
pub struct ExtractCommand;

#[async_trait]
impl SlashCommand for ExtractCommand {
    fn name(&self) -> &str {
        "extract"
    }

    fn description(&self) -> &str {
        "从 extractor/ 参考小说提取项目技法或逆向写世界（全局技法请用 /gc）"
    }

    async fn execute(
        &self,
        args: &str,
        _ctx: &CommandContext,
    ) -> Result<CommandResult, CommandError> {
        let args = args.trim();
        if args.is_empty() {
            return Ok(CommandResult {
                message: "__EXTRACT__list".into(),
            });
        }
        let mut parts = args.splitn(2, char::is_whitespace);
        let verb = parts.next().unwrap_or("").trim();
        let rest = parts.next().unwrap_or("").trim();
        match verb {
            "run" => Ok(CommandResult {
                message: format!("__EXTRACT__run__{rest}"),
            }),
            "reverse" => Ok(CommandResult {
                message: format!("__EXTRACT__reverse__{rest}"),
            }),
            "runs" => Ok(CommandResult {
                message: "__EXTRACT__runs".into(),
            }),
            "resume" => Ok(CommandResult {
                message: format!("__EXTRACT__resume__{rest}"),
            }),
            "back" => {
                let mut bp = rest.splitn(2, char::is_whitespace);
                let stage = bp.next().unwrap_or("").trim();
                let run_id = bp.next().unwrap_or("").trim();
                if stage.is_empty() {
                    return Err(CommandError::Message(
                        "用法：/extract back <analyzing|merged|audit|confirm> [run_id]".into(),
                    ));
                }
                Ok(CommandResult {
                    message: format!("__EXTRACT__back__{stage}__{run_id}"),
                })
            }
            _ => Err(CommandError::Message(
                "用法：/extract | /extract run [kind] [文件] [--chunks=N|A-B] [--chapters=N|A-B] [--brief \"…\"] | /extract reverse [kind] [文件] [--chunks=N|A-B] [--chapters=N|A-B] [--brief \"…\"] | /extract runs | /extract resume [run] | /extract back <stage> [run]\n项目技法 kind：writing_style|outline_*|character|shuangdian|custom；全局技法请用 /gc run pe|co|wv|cc|sd|vo|ws|fh|pl|all"
                    .into(),
            )),
        }
    }
}

fn gc_slash_execute(args: &str) -> Result<CommandResult, CommandError> {
    let args = args.trim();
    if args.is_empty() {
        return Ok(CommandResult {
            message: "__GC__list".into(),
        });
    }
    let mut parts = args.splitn(2, char::is_whitespace);
    let verb = parts.next().unwrap_or("").trim();
    let rest = parts.next().unwrap_or("").trim();
    match verb {
        "run" => Ok(CommandResult {
            message: format!("__GC__run__{rest}"),
        }),
        "runs" => Ok(CommandResult {
            message: "__GC__runs".into(),
        }),
        "resume" => Ok(CommandResult {
            message: format!("__GC__resume__{rest}"),
        }),
        _ => Err(CommandError::Message(
            "用法：/gc | /gc run [pe|co|wv|cc|sd|vo|ws|fh|pl|all] [文件] [--chapter[=N|A-B]|--chunk[=N|A-B]] [--character=名字] [--sequential|--parallel] | /gc runs | /gc resume [run]\n别名：/global-crafts；all=九类全量（默认 chunk+并行）；--sequential 顺序；pe/co/wv/cc/sd/vo/ws/fh/pl/all 均可 resume → ~/.xujing/global_crafts.db"
                .into(),
        )),
    }
}

/// `/style-sample`：从零开书写第1章前的「开篇锚样」定调（生成 200–400 字样段 → 用户一句话定调 → save 固化进 style_reference.txt）。
pub struct StyleSampleCommand;

#[async_trait]
impl SlashCommand for StyleSampleCommand {
    fn name(&self) -> &str {
        "style-sample"
    }

    fn description(&self) -> &str {
        "开篇文风锚样（生成定调样段 / save 固化进 style_reference.txt）"
    }

    async fn execute(
        &self,
        args: &str,
        _ctx: &CommandContext,
    ) -> Result<CommandResult, CommandError> {
        let args = args.trim();
        if args.is_empty() {
            return Ok(CommandResult {
                message: "__STYLE_SAMPLE__gen__".into(),
            });
        }
        let mut parts = args.splitn(2, char::is_whitespace);
        let verb = parts.next().unwrap_or("").trim();
        let rest = parts.next().unwrap_or("").trim();
        match verb {
            "gen" => Ok(CommandResult {
                message: format!("__STYLE_SAMPLE__gen__{rest}"),
            }),
            "save" => Ok(CommandResult {
                message: "__STYLE_SAMPLE__save".into(),
            }),
            _ => Err(CommandError::Message(
                "用法：/style-sample [一句话文风期望] | /style-sample gen [期望] | /style-sample save\n生成 200–400 字开篇定调样段；满意后 /style-sample save 把最近样段固化进项目 style_reference.txt（旧文件备份 .bak）"
                    .into(),
            )),
        }
    }
}

/// `/gc`：本机全局技法提取（段效/章纲/世界观/人物案例/爽点）。
pub struct GcCommand;#[async_trait]
impl SlashCommand for GcCommand {
    fn name(&self) -> &str {
        "gc"
    }

    fn description(&self) -> &str {
        "全局技法提取（段效/章纲/世界观/人物案例/爽点 → ~/.xujing/global_crafts.db）"
    }

    async fn execute(
        &self,
        args: &str,
        _ctx: &CommandContext,
    ) -> Result<CommandResult, CommandError> {
        gc_slash_execute(args)
    }
}

/// `/global-crafts`：与 `/gc` 同义。
pub struct GlobalCraftsCommand;

#[async_trait]
impl SlashCommand for GlobalCraftsCommand {
    fn name(&self) -> &str {
        "global-crafts"
    }

    fn description(&self) -> &str {
        "全局技法提取（同 /gc）"
    }

    async fn execute(
        &self,
        args: &str,
        _ctx: &CommandContext,
    ) -> Result<CommandResult, CommandError> {
        gc_slash_execute(args)
    }
}

#[cfg(test)]
mod mode_tests {
    use super::*;

    #[test]
    fn parse_mode_sandbox() {
        let c = parse_mode_args("read-only").unwrap();
        assert_eq!(c.sandbox, Some(DbSandbox::ReadOnly));
    }

    #[test]
    fn parse_mode_approval() {
        let c = parse_mode_args("approval untrusted").unwrap();
        assert_eq!(c.approval, Some(ApprovalPolicy::Untrusted));
    }
}
