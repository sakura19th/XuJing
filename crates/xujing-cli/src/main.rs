//! 虚静 CLI 入口。

mod complete;
mod config;
mod gate_sink;
mod headless;
mod init;
mod input_state;
mod instructions;
mod launcher;
mod llm_setup;
mod markdown_view;
mod paste_burst;
mod paste_input;
mod secrets;
mod tui;
mod user_input_overlay;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tracing_subscriber::EnvFilter;
use xujing_agent::{
    AgentConfig, AgentRegistry, BodyAgentFactory, BodyAuditTool, CharacterAgentFactory,
    CraftLookupTool, DbQueryTool, DbWriteTool, DriveAgentFactory, DriveBeatsAuditTool,
    EditorAgentFactory, EditorAuditTool, GenerateEarthNameTool, GetGoalTool,
    GlobalCraftsGetTool, GlobalCraftsListTool, LoreLookupAgent, MaintainAgentFactory,
    MaintainAuditTool, McpRegistry, NarrativeAgentFactory, NoopMcpBridge, OutlineAgentFactory,
    OutlineAuditTool, OutlineProgressTool, PolishAgentFactory, ListAgentsTool, PolishChapterTool,
    ReferenceReadTool, RequestUserInputTool, ShuangdianAgentFactory, SharedGoalHandle,
    SpawnAgentTool, SubagentRegistry, ToolRegistry, UpdateGoalTool, WaitAgentTool,
    WorldbuildAgentFactory, WorldbuildAuditTool, WorldbuildProgressTool, WritingProgressTool,
};
use xujing_commands::{
    AgentCommand, CharacterCommand, CommandRegistry, CompactCommand, CraftCommand, DriveCommand,
    EditorCommand, ExtractCommand, ForkCommand, GcCommand, GoalAutoCommand, GoalCommand,
    GlobalCraftsCommand, HelpCommand,
    HistoryCommand, MaintainCommand, ModeCommand, ModelCommand, NewCommand, OutlineCommand,
    ResumeCommand, RewindCommand, SaveCommand, SceneCommand, SessionsCommand, SkipCommand,
    StatusCommand, StyleSampleCommand, UsageCommand, WorldbuildCommand, WriteCommand,
};
use xujing_context::{
    AiAutoExtractAssembler, AssemblerRegistry, SqlTemplateAssembler, StubAssembler,
};
use xujing_core::{
    CollaborationRegistry, Evaluator, JsonlSessionStore, NoopCollaborationHub, NoopEvaluator,
    ProjectLock, SessionStore, WorldSnapshotStore,
};
use xujing_craft::{CustomCraftExtractor, EvolutionRegistry, NoopEvolution, OutlineCraftExtractor, ParagraphEffectExtractor, ChapterOutlineExtractor, WorldviewExtractor, CharacterCaseExtractor, ShuangdianGcExtractor, VolumeOutlineExtractor, ForeshadowingExtractor, PlotLoopExtractor, WritingStyleGcExtractor, WorldReverseExtractor, WritingStyleExtractor};
use xujing_core::CraftExtractKind;
use xujing_db::{open_db, ProjectRepo};
use xujing_llm::{ChatMessage, LlmRequest};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Parser, Debug)]
#[command(name = "xujing", version = VERSION, about = "虚静 — CLI 优先的 AI 交互式小说引擎")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// 项目根目录（默认当前目录）
    #[arg(long, global = true)]
    project: Option<PathBuf>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// 初始化虚静项目（目录 + SQLite + 指令占位）
    Init {
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        path: Option<PathBuf>,
    },
    /// 启动全屏 TUI 会话
    Run {
        /// 恢复已有会话 id（可选）
        #[arg(long)]
        session: Option<String>,
    },
    /// 启动 Web 浏览（默认 127.0.0.1:7878；空闲时可写白名单表）
    Serve {
        #[arg(long, default_value = "7878")]
        port: u16,
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
    },
    /// 打开图形启动器（面向不熟悉终端的用户；无参数时默认进入）
    Launcher,
    /// 强制清除 CLI 运行锁
    Unlock,
    /// 加密凭证管理（暂不推荐；优先在 ~/.xujing/llm.toml profiles 写 api_key）
    Secrets {
        #[command(subcommand)]
        action: SecretsAction,
    },
    /// 用当前 default profile 向兼容端点发一条极短 complete
    #[command(name = "llm-check")]
    LlmCheck,
    /// 无头执行一条指令/目标（供 DSH 等外部编排驱动；非 TUI）
    Exec {
        /// 要执行的指令：/goal-auto <目标> 或普通文本
        #[arg(long)]
        message: String,
        /// 恢复已有会话 id（可选）
        #[arg(long)]
        session: Option<String>,
        /// 无头下 /goal 是否按无人值守（Unattended）代确认（默认 true）
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        auto_confirm: bool,
        /// 无头门闩模式：auto=无人值守代确认（现状）；dsh=DSH 逐张卡片决策
        #[arg(long, default_value = "auto")]
        gate: String,
        /// 单次编排最大轮数（可选）
        #[arg(long)]
        max_turns: Option<usize>,
        /// 机器可读结果 JSON 输出路径（可选）
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

#[derive(Subcommand, Debug)]
enum SecretsAction {
    /// 交互写入 API Key 到 ~/.xujing/credentials.enc
    Set {
        #[arg(long, default_value = "openai_compatible")]
        provider: String,
    },
    /// 删除 credentials.enc
    Clear,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let project_root = match cli.project.clone() {
        Some(p) => p,
        None => std::env::current_dir().context("无法读取当前工作目录")?,
    };

    match cli.command.unwrap_or(Commands::Launcher) {
        Commands::Launcher => launcher::run_launcher().map_err(|e| anyhow::anyhow!("{e}")),
        Commands::Init { name, path } => {
            let target = path.unwrap_or(project_root);
            let project_name = name.unwrap_or_else(|| {
                target
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("untitled")
                    .to_string()
            });
            init::init_project(&target, &project_name)?;
            println!("已初始化虚静项目「{project_name}」于 {}", target.display());
            Ok(())
        }
        Commands::Run { session } => run_session(project_root, session).await,
        Commands::Serve { port, host } => {
            let addr: SocketAddr = format!("{host}:{port}")
                .parse()
                .context("invalid host:port")?;
            let is_loopback = matches!(
                addr.ip(),
                std::net::IpAddr::V4(v4) if v4.is_loopback()
            ) || matches!(
                addr.ip(),
                std::net::IpAddr::V6(v6) if v6.is_loopback()
            );
            if !is_loopback {
                eprintln!(
                    "警告：Web 绑定非本机地址 {addr}。请勿暴露到公网：API 无鉴权，配置页可接触模型设置，提取只读项目 extractor/ 下文件名。"
                );
            }
            println!("虚静 Web：http://{addr} （Ctrl+C 退出）");
            xujing_web::serve(&project_root, addr).await
        }
        Commands::Unlock => {
            let xujing_dir = project_root.join(".xujing");
            let lock = ProjectLock::new(&xujing_dir);
            match lock.force_unlock() {
                Ok(true) => {
                    println!("已强制清除 {}.xujing/cli.lock", project_root.display());
                    Ok(())
                }
                Ok(false) => {
                    println!("无锁文件，无需解锁。");
                    Ok(())
                }
                Err(e) => bail!("unlock 失败：{e}"),
            }
        }
        Commands::Secrets { action } => match action {
            SecretsAction::Set { provider } => secrets::cmd_secrets_set(&provider),
            SecretsAction::Clear => secrets::cmd_secrets_clear(),
        },
        Commands::LlmCheck => llm_check(project_root).await,
        Commands::Exec {
            message,
            session,
            auto_confirm,
            gate,
            max_turns,
            out,
        } => {
            let gate = crate::gate_sink::GateMode::parse(&gate).map_err(anyhow::Error::msg)?;
            headless::run_entry(
                project_root,
                message,
                session,
                auto_confirm,
                gate,
                max_turns,
                out,
            )
            .await
        }
    }
}

async fn llm_check(project_root: PathBuf) -> Result<()> {
    let llm = config::load_llm_config(&project_root)?;
    let profile = llm.active_profile()?;
    if profile.provider == "stub" {
        println!(
            "当前 default profile「{}」provider=stub，跳过网络请求。\n\
             在 ~/.xujing/llm.toml 将 [llm].default 设为 openai_compatible 的 profile 名。",
            llm.default
        );
        return Ok(());
    }
    let (provider_name, provider) = llm_setup::build_llm_provider(profile, &llm.http_proxy)?;
    let req = LlmRequest {
        messages: vec![ChatMessage::user("Reply with exactly: ok")],
        model: profile.model.clone(),
        stream: false,
        tools: None,
        temperature: profile.temperature,
        extra_body: profile.extra_body_json(),
    };
    println!(
        "profile={} provider={} base_url={} model={} …",
        llm.default, provider_name, profile.base_url, profile.model
    );
    match provider.complete(&req).await {
        Ok(res) => {
            let preview: String = res.content.chars().take(200).collect();
            println!("OK — 收到 {} 字符：{preview}", res.content.chars().count());
            Ok(())
        }
        Err(e) => bail!("llm-check 失败：{e}"),
    }
}

fn agent_config_candidates(project_root: &std::path::Path, agent_id: &str) -> Vec<PathBuf> {
    xujing_assets::config_candidates(project_root, &format!("{agent_id}_agent.json"))
}

struct SessionPrelude {
    cfg: config::AppConfig,
    llm: config::LlmSection,
    instructions: instructions::LoadedInstructions,
    project_id: String,
    default_scene_id: Option<String>,
    conn: Arc<Mutex<rusqlite::Connection>>,
    session_store: Arc<JsonlSessionStore>,
    snapshot_store: Arc<WorldSnapshotStore>,
    session_meta: xujing_core::SessionMeta,
    history_events: Vec<xujing_core::TranscriptEvent>,
    db_path: PathBuf,
    project_root: PathBuf,
}

/// 会话前置准备：加载配置、打开 world.db、创建/恢复会话（不获取锁、不启动运行）。
fn prepare_session(project_root: PathBuf, resume_id: Option<String>) -> Result<SessionPrelude> {
    let cfg = config::load_config(&project_root)?;
    let llm = config::load_llm_config(&project_root)?;
    let instructions = instructions::load_instructions(&project_root)?;

    let xujing_dir = project_root.join(".xujing");
    let db_path = xujing_dir.join("world.db");
    if !db_path.exists() {
        bail!(
            "未找到 {}。请先运行：xujing init --path {}",
            db_path.display(),
            project_root.display()
        );
    }

    let conn = open_db(&db_path).context("open world.db")?;
    let project = {
        let repo = ProjectRepo::new(&conn);
        if let Ok(id) = std::fs::read_to_string(xujing_dir.join("project_id")) {
            let id = id.trim();
            repo.get_project(id).or_else(|_| repo.get_first_project())?
        } else {
            repo.get_first_project()?
        }
    };
    // 与库内真实 projects.id 对齐，避免文件漂移导致读错 outline_state
    let _ = std::fs::write(xujing_dir.join("project_id"), &project.id);
    {
        let repo = ProjectRepo::new(&conn);
        let _ = repo.purge_placeholders(&project.id);
        let _ = repo.purge_example_crafts(&project.id);
    }
    let default_scene_id = {
        let repo = ProjectRepo::new(&conn);
        repo.list_scenes(&project.id)?
            .into_iter()
            .next()
            .map(|s| s.id)
    };

    let session_store = Arc::new(JsonlSessionStore::new(&xujing_dir)?);
    let snapshot_store = Arc::new(WorldSnapshotStore::new(&xujing_dir)?);

    let (session_meta, history_events) = if let Some(id) = resume_id {
        // --session / resume：只恢复对话，不覆盖 world.db（库回退请用 /rewind）
        let (meta, events) = session_store.load(&id)?;
        (meta, events)
    } else {
        let mut meta = session_store.create(&project.id, &cfg.project.name)?;
        // 新会话：若项目级有持久化的 Goal，恢复整个状态（目标+计划+勾选+审计运行时）
        if meta.goal.is_none() {
            let repo = ProjectRepo::new(&conn);
            if let Ok(Some(g)) = repo.get_project_goal(&project.id) {
                meta.goal = Some(g);
            }
        }
        (meta, Vec::new())
    };

    let conn = Arc::new(Mutex::new(conn));
    Ok(SessionPrelude {
        cfg,
        llm,
        instructions,
        project_id: project.id,
        default_scene_id,
        conn,
        session_store,
        snapshot_store,
        session_meta,
        history_events,
        db_path,
        project_root,
    })
}

async fn run_session(project_root: PathBuf, resume_id: Option<String>) -> Result<()> {
    finish_run(prepare_session(project_root, resume_id)?).await
}

struct LockGuard(ProjectLock);
impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = self.0.release();
    }
}

fn acquire_project_lock(project_root: &std::path::Path, session_id: &str) -> Result<LockGuard> {
    let xujing_dir = project_root.join(".xujing");
    let project_lock = ProjectLock::new(&xujing_dir);
    project_lock
        .try_acquire(session_id)
        .with_context(|| {
            "无法获取 CLI 锁（另一 xujing run 可能正在运行）。可用 xujing unlock 强制清除。"
                .to_string()
        })?;
    Ok(LockGuard(project_lock))
}

async fn finish_run(p: SessionPrelude) -> Result<()> {
    let _lock_guard = acquire_project_lock(&p.project_root, &p.session_meta.id)?;
    let run_params = build_run_params(p)?;
    tui::run(run_params).await
}

fn build_run_params(p: SessionPrelude) -> Result<tui::RunParams> {
    let SessionPrelude {
        cfg,
        llm,
        instructions,
        project_id,
        default_scene_id,
        conn,
        session_store,
        snapshot_store,
        session_meta,
        history_events,
        db_path,
        project_root,
    } = p;

    let sandbox = Arc::new(Mutex::new(cfg.security.db_sandbox));
    let approval = Arc::new(Mutex::new(cfg.security.approval_policy));

    let active_name = llm.default.clone();
    let profile = llm.active_profile()?.clone();
    let (provider_name, provider) = llm_setup::build_llm_provider(&profile, &llm.http_proxy)?;
    let mut provider_cache: HashMap<String, Arc<dyn xujing_llm::LlmProvider>> = HashMap::new();
    provider_cache.insert(
        format!("{active_name}\0{}", llm.http_proxy.trim()),
        provider.clone(),
    );

    let mut assemblers = AssemblerRegistry::new();
    assemblers.register(Arc::new(StubAssembler));
    assemblers.register(Arc::new(SqlTemplateAssembler::new_with_root(
        conn.clone(),
        Some(project_root.clone()),
    )));
    assemblers.register(Arc::new(AiAutoExtractAssembler));
    let assembler = assemblers
        .get(cfg.context.assembler.as_str())
        .or_else(|| assemblers.get("sql_template"))
        .context("assembler")?;

    let mut mcp = McpRegistry::new();
    mcp.register(Arc::new(NoopMcpBridge));
    let mut collab = CollaborationRegistry::new();
    collab.register(Arc::new(NoopCollaborationHub));
    let _evaluator = NoopEvaluator;
    let _ = (mcp.get("noop"), collab.get("noop"), _evaluator.name());

    let shared_llm = llm_setup::shared_handle_for(&llm, "body_audit", &mut provider_cache)?;

    let shared_agent = Arc::new(Mutex::new(String::from("main")));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(DbQueryTool::new(
        conn.clone(),
        project_id.clone(),
        shared_agent.clone(),
    )));
    tools.register(Arc::new(DbWriteTool::new(sandbox.clone())));
    tools.register(Arc::new(CraftLookupTool::new(
        conn.clone(),
        project_id.clone(),
    )));
    tools.register(Arc::new(GlobalCraftsListTool::new(
        conn.clone(),
        project_id.clone(),
    )));
    tools.register(Arc::new(GlobalCraftsGetTool::new()));
    tools.register(Arc::new(ReferenceReadTool::new(project_root.clone())));
    tools.register(Arc::new(GenerateEarthNameTool));
    tools.register(Arc::new(WorldbuildProgressTool::new(
        conn.clone(),
        project_id.clone(),
        project_root.clone(),
    )));
    tools.register(Arc::new(OutlineProgressTool::new(
        conn.clone(),
        project_id.clone(),
        project_root.clone(),
    )));
    tools.register(Arc::new(WritingProgressTool::new(
        conn.clone(),
        project_id.clone(),
        project_root.clone(),
    )));
    tools.register(Arc::new(PolishChapterTool::new(
        conn.clone(),
        project_id.clone(),
    )));
    tools.register(Arc::new(BodyAuditTool::new(
        conn.clone(),
        project_id.clone(),
        project_root.clone(),
        shared_llm.clone(),
    )));
    tools.register(Arc::new(DriveBeatsAuditTool::new(
        conn.clone(),
        project_id.clone(),
        project_root.clone(),
        llm_setup::shared_handle_for(&llm, "drive_beats_audit", &mut provider_cache)?,
    )));
    tools.register(Arc::new(OutlineAuditTool::new(
        conn.clone(),
        project_id.clone(),
        project_root.clone(),
        llm_setup::shared_handle_for(&llm, "outline_audit", &mut provider_cache)?,
    )));
    tools.register(Arc::new(WorldbuildAuditTool::new(
        conn.clone(),
        project_id.clone(),
        project_root.clone(),
        llm_setup::shared_handle_for(&llm, "worldbuild_audit", &mut provider_cache)?,
    )));
    tools.register(Arc::new(MaintainAuditTool::new(
        conn.clone(),
        project_id.clone(),
        project_root.clone(),
        llm_setup::shared_handle_for(&llm, "maintain_audit", &mut provider_cache)?,
    )));
    tools.register(Arc::new(RequestUserInputTool));
    tools.register(Arc::new(SpawnAgentTool));
    tools.register(Arc::new(WaitAgentTool));
    tools.register(Arc::new(ListAgentsTool));
    tools.register(Arc::new(EditorAuditTool::new(
        conn.clone(),
        project_id.clone(),
        project_root.clone(),
        llm_setup::shared_handle_for(&llm, "editor_audit", &mut provider_cache)?,
    )));

    let shared_goal: SharedGoalHandle = Arc::new(Mutex::new(session_meta.goal.clone()));
    tools.register(Arc::new(GetGoalTool::new(shared_goal.clone())));
    tools.register(Arc::new(UpdateGoalTool::new(shared_goal.clone())));

    let mut agents = AgentRegistry::new();
    agents.register_factory(Arc::new(NarrativeAgentFactory));
    agents.register_factory(Arc::new(WorldbuildAgentFactory));
    agents.register_factory(Arc::new(OutlineAgentFactory));
    agents.register_factory(Arc::new(BodyAgentFactory));
    agents.register_factory(Arc::new(MaintainAgentFactory));
    agents.register_factory(Arc::new(CharacterAgentFactory));
    agents.register_factory(Arc::new(ShuangdianAgentFactory));
    agents.register_factory(Arc::new(EditorAgentFactory));
    agents.register_factory(Arc::new(PolishAgentFactory));
    agents.register_factory(Arc::new(DriveAgentFactory));

    let mut thread_providers: HashMap<String, Arc<dyn xujing_llm::LlmProvider>> = HashMap::new();

    let mut agent_cfg =
        AgentConfig::load_first(&agent_config_candidates(&project_root, "narrative"));
    let (_, main_prov) =
        llm_setup::resolve_agent_llm(&llm, "main", &mut agent_cfg, &mut provider_cache)?;
    thread_providers.insert("main".into(), main_prov);
    let agent = agents
        .create(agent_cfg, project_root.clone())
        .context("create narrative agent")?;

    let mut wb_cfg =
        AgentConfig::load_first(&agent_config_candidates(&project_root, "worldbuild"));
    if wb_cfg.agent_id != "worldbuild" {
        wb_cfg.agent_id = "worldbuild".into();
        wb_cfg.system_prompt_template = "worldbuild_system.jinja".into();
        wb_cfg.role_definition =
            "虚静建设定助手：用多轮对话把用户脑洞收成可写库、可约束叙事的世界观包（开书最小集）。按五阶段补洞与审计，确认后写入世界状态；不做小说正文，不做完整大纲，不开场场面。".into();
        wb_cfg.tools = vec![
            "db_query".into(),
            "worldbuild_progress".into(),
            "worldbuild_audit".into(),
            "generate_earth_names".into(),
            "reference_read".into(),
            "global_crafts_list".into(),
            "global_crafts_get".into(),
        ];
    }
    let (_, wb_prov) =
        llm_setup::resolve_agent_llm(&llm, "worldbuild", &mut wb_cfg, &mut provider_cache)?;
    thread_providers.insert("worldbuild".into(), wb_prov);
    let worldbuild_agent = agents
        .create(wb_cfg, project_root.clone())
        .context("create worldbuild agent")?;

    let mut outline_cfg =
        AgentConfig::load_first(&agent_config_candidates(&project_root, "outline"));
    if outline_cfg.agent_id != "outline" {
        outline_cfg.agent_id = "outline".into();
        outline_cfg.system_prompt_template = "outline_system.jinja".into();
        outline_cfg.role_definition =
            "虚静大纲助手：整理方向级纲领（开场 scene→总纲→卷纲→章纲；细纲可选）；O1 定开场，第1章落地；只定主旨与方向，正文主导；除非用户点名不主动审计；不做小说正文，不做总调度，不做成书逆向。".into();
        outline_cfg.tools = vec![
            "db_query".into(),
            "outline_progress".into(),
            "outline_audit".into(),
            "generate_earth_names".into(),
            "reference_read".into(),
            "global_crafts_list".into(),
            "global_crafts_get".into(),
        ];
    }
    let (_, ol_prov) =
        llm_setup::resolve_agent_llm(&llm, "outline", &mut outline_cfg, &mut provider_cache)?;
    thread_providers.insert("outline".into(), ol_prov);
    let outline_agent = agents
        .create(outline_cfg, project_root.clone())
        .context("create outline agent")?;

    let mut body_cfg =
        AgentConfig::load_first(&agent_config_candidates(&project_root, "body"));
    if body_cfg.agent_id != "body" {
        body_cfg.agent_id = "body".into();
        body_cfg.system_prompt_template = "body_system.jinja".into();
        body_cfg.role_definition =
            "虚静正文助手：正文主导；纲领只定方向；写可发表章节，确认后入库并同步世界状态；偏差可事后回改纲领。".into();
        body_cfg.tools = vec![
            "db_query".into(),
            "writing_progress".into(),
            "craft_lookup".into(),
            "reference_read".into(),
            "global_crafts_list".into(),
            "global_crafts_get".into(),
            "body_audit".into(),
        ];
    }
    let (_, body_prov) =
        llm_setup::resolve_agent_llm(&llm, "body", &mut body_cfg, &mut provider_cache)?;
    thread_providers.insert("body".into(), body_prov);
    let body_agent = agents
        .create(body_cfg, project_root.clone())
        .context("create body agent")?;

    let mut maintain_cfg =
        AgentConfig::load_first(&agent_config_candidates(&project_root, "maintain"));
    if maintain_cfg.agent_id != "maintain" {
        maintain_cfg.agent_id = "maintain".into();
        maintain_cfg.system_prompt_template = "maintain_system.jinja".into();
        maintain_cfg.role_definition =
            "虚静库维护助手：检查并整理已有世界库，经审计后用拟写入块提出 update/delete/merge，确认后入库。".into();
        maintain_cfg.tools = vec!["db_query".into(), "maintain_audit".into()];
    }
    let (_, mt_prov) =
        llm_setup::resolve_agent_llm(&llm, "maintain", &mut maintain_cfg, &mut provider_cache)?;
    thread_providers.insert("maintain".into(), mt_prov);
    let maintain_agent = agents
        .create(maintain_cfg, project_root.clone())
        .context("create maintain agent")?;

    let mut character_cfg =
        AgentConfig::load_first(&agent_config_candidates(&project_root, "character"));
    if character_cfg.agent_id != "character" {
        character_cfg.agent_id = "character".into();
        character_cfg.system_prompt_template = "character_system.jinja".into();
        character_cfg.role_definition =
            "虚静人物助手：按网文人物规范创建、补全、修改角色人物卡与人物关系；确认后写入 characters / relationships。".into();
        character_cfg.tools = vec![
            "db_query".into(),
            "craft_lookup".into(),
            "generate_earth_names".into(),
            "reference_read".into(),
            "global_crafts_list".into(),
            "global_crafts_get".into(),
        ];
    }
    let (_, ch_prov) =
        llm_setup::resolve_agent_llm(&llm, "character", &mut character_cfg, &mut provider_cache)?;
    thread_providers.insert("character".into(), ch_prov);
    let character_agent = agents
        .create(character_cfg, project_root.clone())
        .context("create character agent")?;

    let mut shuangdian_cfg =
        AgentConfig::load_first(&agent_config_candidates(&project_root, "shuangdian"));
    if shuangdian_cfg.agent_id != "shuangdian" {
        shuangdian_cfg.agent_id = "shuangdian".into();
        shuangdian_cfg.system_prompt_template = "shuangdian_system.jinja".into();
        shuangdian_cfg.role_definition =
            "虚静爽点助手：设计本书卷/章爽点节点与节奏约束；确认后写入 outline 爽点字段。".into();
        shuangdian_cfg.tools = vec![
            "db_query".into(),
            "craft_lookup".into(),
            "reference_read".into(),
            "global_crafts_list".into(),
            "global_crafts_get".into(),
        ];
    }
    let (_, sd_prov) =
        llm_setup::resolve_agent_llm(&llm, "shuangdian", &mut shuangdian_cfg, &mut provider_cache)?;
    thread_providers.insert("shuangdian".into(), sd_prov);
    let shuangdian_agent = agents
        .create(shuangdian_cfg, project_root.clone())
        .context("create shuangdian agent")?;

    let mut editor_cfg =
        AgentConfig::load_first(&agent_config_candidates(&project_root, "editor"));
    if editor_cfg.agent_id != "editor" {
        editor_cfg.agent_id = "editor".into();
        editor_cfg.system_prompt_template = "editor_system.jinja".into();
        editor_cfg.role_definition =
            "虚静编辑审定助手：以专业网文编辑视角查库审定、出具修复路由与入库建议；统一写库轮可跨域拟写入。".into();
        editor_cfg.tools = vec![
            "db_query".into(),
            "editor_audit".into(),
            "request_user_input".into(),
        ];
    }
    let (_, ed_prov) =
        llm_setup::resolve_agent_llm(&llm, "editor", &mut editor_cfg, &mut provider_cache)?;
    thread_providers.insert("editor".into(), ed_prov);
    let editor_agent = agents
        .create(editor_cfg, project_root.clone())
        .context("create editor agent")?;

    let mut polish_cfg =
        AgentConfig::load_first(&agent_config_candidates(&project_root, "polish"));
    if polish_cfg.agent_id != "polish" {
        polish_cfg.agent_id = "polish".into();
        polish_cfg.system_prompt_template = "polish_system.jinja".into();
        polish_cfg.role_definition =
            "虚静正文润色助手：抗AI优先于文风及其它；只依据技法与抗AI处理正文；默认微调，用户要求时可结构大改（只留关键信息）；确认后只写回 chapters；不注入项目指令/设定包。".into();
        polish_cfg.tools = vec![
            "craft_lookup".into(),
            "global_crafts_list".into(),
            "global_crafts_get".into(),
            "polish_chapter".into(),
        ];
    }
    let (_, polish_prov) =
        llm_setup::resolve_agent_llm(&llm, "polish", &mut polish_cfg, &mut provider_cache)?;
    thread_providers.insert("polish".into(), polish_prov);
    let polish_agent = agents
        .create(polish_cfg, project_root.clone())
        .context("create polish agent")?;

    let mut drive_cfg =
        AgentConfig::load_first(&agent_config_candidates(&project_root, "drive"));
    if drive_cfg.agent_id != "drive" {
        drive_cfg.agent_id = "drive".into();
        drive_cfg.system_prompt_template = "drive_system.jinja".into();
        drive_cfg.role_definition =
            "虚静正文驱动助手：细纲门闩→正文门闩→采纳写库；草稿不入库；允许无章纲开写。".into();
        drive_cfg.tools = vec![
            "db_query".into(),
            "writing_progress".into(),
            "craft_lookup".into(),
            "reference_read".into(),
            "global_crafts_list".into(),
            "global_crafts_get".into(),
            "body_audit".into(),
            "drive_beats_audit".into(),
        ];
    }
    let (_, drive_prov) =
        llm_setup::resolve_agent_llm(&llm, "drive", &mut drive_cfg, &mut provider_cache)?;
    thread_providers.insert("drive".into(), drive_prov);
    let drive_agent = agents
        .create(drive_cfg, project_root.clone())
        .context("create drive agent")?;

    // Drive 正文 gen/revise：routing 键 drive_prose（空=跟 drive 再 default）
    let drive_prose_profile = llm.resolve_profile("drive_prose")?.clone();
    let (_, drive_prose_prov) =
        llm_setup::build_llm_provider(&drive_prose_profile, &llm.http_proxy)?;
    thread_providers.insert("drive_prose".into(), drive_prose_prov);

    // Goal 主模型（计划/验收）；routing 键 goal，空则跟随 default
    let goal_profile = llm.resolve_profile("goal")?.clone();
    let (_, goal_prov) = llm_setup::build_llm_provider(&goal_profile, &llm.http_proxy)?;
    thread_providers.insert("goal".into(), goal_prov);

    let mut subagents = SubagentRegistry::new();
    subagents.register(Arc::new(LoreLookupAgent::new(
        conn.clone(),
        project_id.clone(),
    )));

    let style_extractor = Arc::new(WritingStyleExtractor::new(provider.clone()));
    let paragraph_effect_extractor = Arc::new(ParagraphEffectExtractor::new(provider.clone()));
    let chapter_outline_extractor = Arc::new(ChapterOutlineExtractor::new(provider.clone()));
    let worldview_extractor = Arc::new(WorldviewExtractor::new(provider.clone()));
    let character_case_extractor = Arc::new(CharacterCaseExtractor::new(provider.clone()));
    let shuangdian_gc_extractor = Arc::new(ShuangdianGcExtractor::new(provider.clone()));
    let volume_outline_extractor = Arc::new(VolumeOutlineExtractor::new(provider.clone()));
    let writing_style_gc_extractor = Arc::new(WritingStyleGcExtractor::new(provider.clone()));
    let foreshadowing_extractor = Arc::new(ForeshadowingExtractor::new(provider.clone()));
    let plot_loop_extractor = Arc::new(PlotLoopExtractor::new(provider.clone()));
    let custom_extractor = Arc::new(CustomCraftExtractor::new(provider.clone()));
    let outline_master = Arc::new(OutlineCraftExtractor::new(
        CraftExtractKind::OutlineMaster,
        provider.clone(),
    ));
    let outline_volume_chapter = Arc::new(OutlineCraftExtractor::new(
        CraftExtractKind::OutlineVolumeChapter,
        provider.clone(),
    ));
    let outline_beats = Arc::new(OutlineCraftExtractor::new(
        CraftExtractKind::OutlineBeats,
        provider.clone(),
    ));
    let character_extractor = Arc::new(OutlineCraftExtractor::new(
        CraftExtractKind::Character,
        provider.clone(),
    ));
    let shuangdian_extractor = Arc::new(OutlineCraftExtractor::new(
        CraftExtractKind::Shuangdian,
        provider.clone(),
    ));
    let reverse_extractor = Arc::new(WorldReverseExtractor::new(provider.clone()));
    let mut evolution = EvolutionRegistry::new();
    evolution.register(Arc::new(NoopEvolution));
    evolution.register(style_extractor.clone());
    evolution.register(paragraph_effect_extractor.clone());
    evolution.register(chapter_outline_extractor.clone());
    evolution.register(worldview_extractor.clone());
    evolution.register(character_case_extractor.clone());
    evolution.register(shuangdian_gc_extractor.clone());
    evolution.register(volume_outline_extractor.clone());
    evolution.register(writing_style_gc_extractor.clone());
    evolution.register(foreshadowing_extractor.clone());
    evolution.register(plot_loop_extractor.clone());
    evolution.register(custom_extractor.clone());
    evolution.register(outline_master.clone());
    evolution.register(outline_volume_chapter.clone());
    evolution.register(outline_beats.clone());
    evolution.register(character_extractor.clone());
    evolution.register(shuangdian_extractor.clone());

    let mut commands = CommandRegistry::new();
    commands.register(Arc::new(HelpCommand));
    commands.register(Arc::new(StatusCommand));
    commands.register(Arc::new(ModeCommand));
    commands.register(Arc::new(SessionsCommand));
    commands.register(Arc::new(NewCommand));
    commands.register(Arc::new(ResumeCommand));
    commands.register(Arc::new(ForkCommand));
    commands.register(Arc::new(RewindCommand));
    commands.register(Arc::new(CompactCommand));
    commands.register(Arc::new(AgentCommand));
    commands.register(Arc::new(ExtractCommand));
    commands.register(Arc::new(GcCommand));
    commands.register(Arc::new(GlobalCraftsCommand));
    commands.register(Arc::new(StyleSampleCommand));
    commands.register(Arc::new(CraftCommand));
    commands.register(Arc::new(UsageCommand));
    commands.register(Arc::new(SceneCommand));
    commands.register(Arc::new(CharacterCommand));
    commands.register(Arc::new(ModelCommand));
    commands.register(Arc::new(HistoryCommand));
    commands.register(Arc::new(SaveCommand));
    commands.register(Arc::new(SkipCommand));
    commands.register(Arc::new(WorldbuildCommand));
    commands.register(Arc::new(OutlineCommand));
    commands.register(Arc::new(WriteCommand));
    commands.register(Arc::new(DriveCommand));
    commands.register(Arc::new(MaintainCommand));
    commands.register(Arc::new(EditorCommand));
    commands.register(Arc::new(GoalCommand));
    commands.register(Arc::new(GoalAutoCommand));

    let wb_status = {
        let conn = conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        let repo = ProjectRepo::new(&conn);
        repo.get_worldbuild_state(&project_id)
            .ok()
            .flatten()
            .map(|s| s.status)
            .unwrap_or_else(|| "complete".into())
    };
    let mut session_meta = session_meta;
    let default_thread = if !session_meta.agent_thread.is_empty() {
        session_meta.agent_thread.clone()
    } else if wb_status == "in_progress" {
        "worldbuild".into()
    } else {
        "main".into()
    };
    if session_meta.agent_thread != default_thread {
        session_meta.agent_thread = default_thread.clone();
        let _ = session_store.save_meta(&session_meta);
    }
    if let Ok(mut g) = shared_agent.lock() {
        *g = default_thread.clone();
    }

    let status = tui::StatusModel {
        project_name: cfg.project.name.clone(),
        model: profile.model.clone(),
        provider: provider_name,
        sandbox: cfg.security.db_sandbox.as_str().to_string(),
        approval: cfg.security.approval_policy.as_str().to_string(),
        db_ok: true,
        session_short: short_id(&session_meta.id),
        agent_thread: default_thread,
        last_ctx_tokens: 0,
        profile: active_name.clone(),
        worldbuild_status: wb_status,
        worldbuild_progress: String::new(),
        outline_status: String::new(),
        outline_progress: String::new(),
    };

    let collab_hub = tui::CollabHub::from_session(&session_meta);
    let mut run_params = tui::RunParams {
        status,
        instructions,
        agent,
        worldbuild_agent,
        outline_agent,
        body_agent,
        maintain_agent,
        character_agent,
        shuangdian_agent,
        editor_agent,
        polish_agent,
        drive_agent,
        assembler,
        provider,
        tools: Arc::new(tools),
        commands,
        conn,
        project_id,
        default_scene_id,
        sandbox,
        approval,
        window_tokens: cfg.context.window_tokens,
        budget_ratio: cfg.context.budget_ratio,
        max_tool_rounds: cfg.agent.clamped_max_tool_rounds(),
        prev_chapters: cfg.writing.clamped_prev_chapters(),
        inject_full_world_delta: cfg.writing.inject_full_world_delta,
        extractor_dir: cfg.extractor.dir.clone(),
        extractor_chunk_tokens: cfg.extractor.clamped_chunk_tokens(),
        extractor_overlap_tokens: cfg.extractor.clamped_overlap_tokens(),
        extractor_prefer_chapter_boundary: cfg.extractor.prefer_chapter_boundary,
        extractor_window_tokens: cfg.extractor.clamped_window_tokens(),
        extractor_max_parallel: cfg.extractor.clamped_max_parallel(),
        session_store,
        snapshot_store,
        session_meta,
        history_events,
        db_path,
        project_root,
        subagents,
        evolution,
        style_extractor,
        paragraph_effect_extractor,
        chapter_outline_extractor,
        worldview_extractor,
        character_case_extractor,
        shuangdian_gc_extractor,
        volume_outline_extractor,
        writing_style_gc_extractor,
        foreshadowing_extractor,
        plot_loop_extractor,
        custom_extractor,
        outline_master,
        outline_volume_chapter,
        outline_beats,
        character_extractor,
        shuangdian_extractor,
        reverse_extractor,
        usage_enabled: cfg.usage.enabled,
        llm_profiles: llm.profiles.clone(),
        llm_routing: llm.routing.clone(),
        llm_default: llm.default.clone(),
        llm_http_proxy: llm.http_proxy.clone(),
        thread_providers,
        active_profile: active_name,
        session_force_main: false,
        shared_llm,
        shared_agent,
        editor_fix_queue: VecDeque::new(),
        editor_fix_phase: tui::EditorFixPhase::Idle,
        editor_fix_routes: Vec::new(),
        editor_fix_drafts: Vec::new(),
        shared_goal,
        goal_enabled: cfg.goal.enabled,
        goal_confirm: cfg.goal.confirm,
        goal_max_plan_items: cfg.goal.clamped_max_plan_items(),
        goal_max_verify_rounds: cfg.goal.clamped_max_verify_rounds(),
        goal_max_audit_fix_rounds: cfg.goal.clamped_max_audit_fix_rounds(),
        goal_auto_accept_audit_exhaust: cfg.goal.auto_accept_audit_exhaust,
        collab_hub,
        goal_worldbuild_audit_done: false,
        goal_worldbuild_audit_red: false,
        goal_worldbuild_audit_green: false,
        goal_outline_audit_done: false,
        goal_outline_audit_red: false,
        goal_outline_audit_green: false,
        goal_body_audit_done: false,
        goal_body_audit_red: false,
        goal_body_audit_green: false,
        goal_body_audited_chapters: Vec::new(),
        goal_body_audit_lights: Vec::new(),
        goal_maintain_audit_done: false,
        goal_editor_audit_done: false,
        goal_last_commit_skip_hints: Vec::new(),
        goal_nudge_completed_item_ids: Vec::new(),
        goal_force_reexec_item_ids: Vec::new(),
        goal_active_item_id: None,
        goal_audit_fix_active: None,
        goal_audit_fix_rounds: Vec::new(),
        goal_committed_item_ids: Vec::new(),
        goal_last_commit_evidence: String::new(),
        goal_audit_memos: Default::default(),
        goal_last_audit_yellow_hints: None,
        goal_delivery_fail_rounds: Vec::new(),
        goal_delivery_fail_hint: None,
        goal_audit_invalid_rounds: Vec::new(),
        goal_suppress_nudge_done: false,
        goal_audit_fix_stalled: false,
    };
    // 会话 meta 里已有 Goal 时，恢复编排运行时（审计旗/修补计数等）
    tui::restore_goal_runtime_on_boot(&mut run_params);
    Ok(run_params)
}

fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}
