//! Main 协作委派：会话内子任务表（可序列化快照；pending 正文仅进程内）。

use serde::{Deserialize, Serialize};

/// 默认最多同时运行的子任务数。
pub const COLLAB_DEFAULT_MAX_CONCURRENT: u32 = 3;

/// wait_agent 默认/最小/最大超时（毫秒）。
pub const COLLAB_DEFAULT_WAIT_TIMEOUT_MS: u64 = 120_000;
pub const COLLAB_MIN_WAIT_TIMEOUT_MS: u64 = 1_000;
pub const COLLAB_MAX_WAIT_TIMEOUT_MS: u64 = 600_000;

/// 摘要回灌上限（字）。
pub const COLLAB_SUMMARY_MAX_CHARS: usize = 300;

/// 可 spawn 的域 agent 白名单（禁止 main/递归）。
pub const COLLAB_SPAWN_AGENTS: &[&str] = &[
    "worldbuild",
    "outline",
    "body",
    "drive",
    "character",
    "shuangdian",
    "polish",
    "maintain",
    "editor",
];

/// 子任务生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CollabTaskStatus {
    #[default]
    PendingInit,
    Running,
    Completed,
    Errored,
    Interrupted,
    Shutdown,
}

impl CollabTaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PendingInit => "pending_init",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Errored => "errored",
            Self::Interrupted => "interrupted",
            Self::Shutdown => "shutdown",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Errored | Self::Interrupted | Self::Shutdown
        )
    }

    pub fn is_live(self) -> bool {
        matches!(self, Self::PendingInit | Self::Running)
    }
}

/// 单次协作子任务（落 SessionMeta 的摘要形态）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CollabTask {
    /// 规范化任务名（小写字母/数字/下划线）。
    pub task_name: String,
    /// 域 agent id。
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chapter_no: Option<i64>,
    #[serde(default)]
    pub status: CollabTaskStatus,
    /// 完成/失败摘要（≤ COLLAB_SUMMARY_MAX_CHARS）。
    #[serde(default)]
    pub summary: String,
    /// 派发时的任务指令（截断保存）。
    #[serde(default)]
    pub last_message: String,
    /// 是否产出了拟写入块（pending 正文不落 meta）。
    #[serde(default)]
    pub has_pending: bool,
    /// Unix 毫秒。
    #[serde(default)]
    pub created_at: u64,
    /// fork 上下文策略：`none` | `all` | 正整数字符串。
    #[serde(default = "default_fork_turns")]
    pub fork_turns: String,
}

fn default_fork_turns() -> String {
    "none".into()
}

impl CollabTask {
    pub fn new(
        task_name: impl Into<String>,
        agent: impl Into<String>,
        message: impl Into<String>,
        chapter_no: Option<i64>,
        fork_turns: impl Into<String>,
    ) -> Self {
        let msg = message.into();
        let last_message = truncate_chars(&msg, 500);
        Self {
            task_name: task_name.into(),
            agent: agent.into(),
            chapter_no,
            status: CollabTaskStatus::PendingInit,
            summary: String::new(),
            last_message,
            has_pending: false,
            created_at: now_ms(),
            fork_turns: fork_turns.into(),
        }
    }
}

/// 会话级协作运行时（可序列化；与 Goal/Drive 并列存 SessionMeta）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CollabRuntime {
    #[serde(default)]
    pub tasks: Vec<CollabTask>,
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: u32,
}

fn default_max_concurrent() -> u32 {
    COLLAB_DEFAULT_MAX_CONCURRENT
}

impl Default for CollabRuntime {
    fn default() -> Self {
        Self {
            tasks: Vec::new(),
            max_concurrent: COLLAB_DEFAULT_MAX_CONCURRENT,
        }
    }
}

impl CollabRuntime {
    pub fn live_count(&self) -> usize {
        self.tasks.iter().filter(|t| t.status.is_live()).count()
    }

    pub fn can_spawn(&self) -> bool {
        self.live_count() < self.max_concurrent as usize
    }

    pub fn get(&self, task_name: &str) -> Option<&CollabTask> {
        self.tasks.iter().find(|t| t.task_name == task_name)
    }

    pub fn get_mut(&mut self, task_name: &str) -> Option<&mut CollabTask> {
        self.tasks.iter_mut().find(|t| t.task_name == task_name)
    }

    pub fn list_live(&self) -> Vec<&CollabTask> {
        self.tasks.iter().filter(|t| t.status.is_live()).collect()
    }

    /// 登记新任务；若重名则追加后缀保证唯一。
    pub fn register_task(&mut self, mut task: CollabTask) -> String {
        let base = normalize_task_name(&task.task_name);
        let mut name = base.clone();
        let mut n = 2u32;
        while self.tasks.iter().any(|t| t.task_name == name) {
            name = format!("{base}_{n}");
            n += 1;
        }
        task.task_name = name.clone();
        self.tasks.push(task);
        name
    }

    pub fn mark_running(&mut self, task_name: &str) {
        if let Some(t) = self.get_mut(task_name) {
            t.status = CollabTaskStatus::Running;
        }
    }

    pub fn mark_completed(&mut self, task_name: &str, summary: &str, has_pending: bool) {
        if let Some(t) = self.get_mut(task_name) {
            t.status = CollabTaskStatus::Completed;
            t.summary = truncate_chars(summary, COLLAB_SUMMARY_MAX_CHARS);
            t.has_pending = has_pending;
        }
    }

    /// 门闩写库（提交或丢弃）后清除待入库标记，避免 `list_agents` 长期误报。
    pub fn clear_pending(&mut self, task_name: &str) {
        if let Some(t) = self.get_mut(task_name) {
            t.has_pending = false;
        }
    }

    pub fn mark_errored(&mut self, task_name: &str, err: &str) {
        if let Some(t) = self.get_mut(task_name) {
            t.status = CollabTaskStatus::Errored;
            t.summary = truncate_chars(err, COLLAB_SUMMARY_MAX_CHARS);
            t.has_pending = false;
        }
    }

    pub fn mark_interrupted(&mut self, task_name: &str) {
        if let Some(t) = self.get_mut(task_name) {
            if t.status.is_live() {
                t.status = CollabTaskStatus::Interrupted;
                if t.summary.is_empty() {
                    t.summary = "已中断".into();
                }
            }
        }
    }

    /// 中断所有 live 任务。
    pub fn interrupt_all_live(&mut self) {
        let names: Vec<String> = self
            .tasks
            .iter()
            .filter(|t| t.status.is_live())
            .map(|t| t.task_name.clone())
            .collect();
        for n in names {
            self.mark_interrupted(&n);
        }
    }
}

/// 校验 agent 是否在 spawn 白名单。
pub fn is_collab_spawn_agent(agent: &str) -> bool {
    let a = agent.trim();
    COLLAB_SPAWN_AGENTS.iter().any(|x| *x == a)
}

/// 规范化 task_name：小写、非 alnum → `_`，空则 `task`。
pub fn normalize_task_name(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.trim().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if c == '_' || c == '-' {
            if !out.ends_with('_') {
                out.push('_');
            }
        } else if c.is_alphanumeric() {
            // 保留中文等作为字面（便于人读）；仍压缩空白
            out.push(c);
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "task".into()
    } else {
        out.chars().take(64).collect()
    }
}

/// 解析 fork_turns：`none` | `all` | 正整数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForkTurns {
    None,
    All,
    LastN(usize),
}

impl ForkTurns {
    pub fn parse(s: &str) -> Result<Self, String> {
        let t = s.trim();
        if t.is_empty() || t.eq_ignore_ascii_case("none") {
            return Ok(Self::None);
        }
        if t.eq_ignore_ascii_case("all") {
            return Ok(Self::All);
        }
        let n: usize = t.parse().map_err(|_| {
            "fork_turns 须为 none、all 或正整数".to_string()
        })?;
        if n == 0 {
            return Err("fork_turns 正整数须 ≥ 1".into());
        }
        Ok(Self::LastN(n))
    }
}

/// clamp wait 超时。
pub fn clamp_wait_timeout_ms(ms: Option<u64>) -> u64 {
    let v = ms.unwrap_or(COLLAB_DEFAULT_WAIT_TIMEOUT_MS);
    v.clamp(COLLAB_MIN_WAIT_TIMEOUT_MS, COLLAB_MAX_WAIT_TIMEOUT_MS)
}

fn truncate_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_task_name_basic() {
        assert_eq!(normalize_task_name("Write Ch3"), "write_ch3");
        assert_eq!(normalize_task_name(""), "task");
        assert_eq!(normalize_task_name("  a__b  "), "a_b");
    }

    #[test]
    fn fork_turns_parse() {
        assert_eq!(ForkTurns::parse("none").unwrap(), ForkTurns::None);
        assert_eq!(ForkTurns::parse("all").unwrap(), ForkTurns::All);
        assert_eq!(ForkTurns::parse("3").unwrap(), ForkTurns::LastN(3));
        assert!(ForkTurns::parse("0").is_err());
        assert!(ForkTurns::parse("x").is_err());
    }

    #[test]
    fn clamp_timeout() {
        assert_eq!(clamp_wait_timeout_ms(None), COLLAB_DEFAULT_WAIT_TIMEOUT_MS);
        assert_eq!(clamp_wait_timeout_ms(Some(100)), COLLAB_MIN_WAIT_TIMEOUT_MS);
        assert_eq!(
            clamp_wait_timeout_ms(Some(999_999)),
            COLLAB_MAX_WAIT_TIMEOUT_MS
        );
    }

    #[test]
    fn register_unique_names() {
        let mut rt = CollabRuntime::default();
        let n1 = rt.register_task(CollabTask::new("foo", "drive", "写第1章", Some(1), "none"));
        let n2 = rt.register_task(CollabTask::new("foo", "drive", "写第2章", Some(2), "none"));
        assert_eq!(n1, "foo");
        assert_eq!(n2, "foo_2");
        assert_eq!(rt.live_count(), 2);
        assert!(rt.can_spawn());
        rt.mark_running("foo");
        rt.mark_completed("foo", "ok", true);
        assert_eq!(rt.live_count(), 1);
        assert!(rt.get("foo").unwrap().has_pending);
        assert!(rt.get("foo").unwrap().status.is_terminal());
    }

    #[test]
    fn spawn_agent_whitelist() {
        assert!(is_collab_spawn_agent("drive"));
        assert!(is_collab_spawn_agent("worldbuild"));
        assert!(!is_collab_spawn_agent("main"));
        assert!(!is_collab_spawn_agent("direct"));
        assert!(!is_collab_spawn_agent(""));
    }

    #[test]
    fn max_concurrent() {
        let mut rt = CollabRuntime {
            max_concurrent: 2,
            ..Default::default()
        };
        rt.register_task(CollabTask::new("a", "drive", "t", None, "none"));
        rt.register_task(CollabTask::new("b", "outline", "t", None, "none"));
        assert!(!rt.can_spawn());
    }
}
