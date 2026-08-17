//! 会话 transcript 与 SessionStore。

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use thiserror::Error;
use uuid::Uuid;

const USER_PREVIEW_MAX_CHARS: usize = 40;

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Message(String),
}

/// 会话 / 对照快照 id 仅允许 UUID 形态（`[0-9a-f-]+`，长度有界），防止路径穿越。
pub fn is_safe_path_id(id: &str) -> bool {
    let id = id.trim();
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b'-')
}

fn require_safe_path_id(id: &str) -> Result<(), SessionError> {
    if is_safe_path_id(id) {
        Ok(())
    } else {
        Err(SessionError::Message(format!(
            "非法会话 id：须为 UUID 形态（仅 0-9a-f 与 -）"
        )))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptKind {
    User,
    AssistantNarrative,
    ToolSummary,
    System,
    CompactMarker,
    /// 成功 commit 后记录快照绑定。
    SnapshotBound,
    /// Goal 编排注入的阶段指令：进 LLM 作本轮 user，但不计用户实质输入。
    GoalNudge,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptEvent {
    pub id: String,
    pub turn: u32,
    pub kind: TranscriptKind,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<String>,
    pub ts: String,
}

impl TranscriptEvent {
    pub fn new(turn: u32, kind: TranscriptKind, text: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            turn,
            kind,
            text: text.into(),
            snapshot_id: None,
            ts: chrono_like_now(),
        }
    }

    pub fn with_snapshot(mut self, snapshot_id: impl Into<String>) -> Self {
        self.snapshot_id = Some(snapshot_id.into());
        self
    }
}

fn chrono_like_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{millis}")
}

fn file_mtime_millis(path: &Path) -> Option<u64> {
    use std::time::UNIX_EPOCH;
    fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
}

/// 截断用户输入为列表预览。
pub fn truncate_user_preview(text: &str) -> String {
    let t = text.trim();
    if t.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = t.chars().collect();
    if chars.len() <= USER_PREVIEW_MAX_CHARS {
        chars.into_iter().collect()
    } else {
        chars
            .into_iter()
            .take(USER_PREVIEW_MAX_CHARS)
            .collect::<String>()
            + "…"
    }
}

/// 将存储的毫秒时间戳格式化为本地 `YYYY-MM-DD HH:MM:SS`。
pub fn format_session_time(updated_at: &str) -> String {
    let Some(ms) = parse_ts(updated_at) else {
        return if updated_at.trim().is_empty() {
            "-".into()
        } else {
            updated_at.to_string()
        };
    };
    let secs = (ms / 1000) as i64;
    let Some(dt) = chrono::DateTime::from_timestamp(secs, 0) else {
        return "-".into();
    };
    dt.with_timezone(&chrono::Local)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionMeta {
    pub id: String,
    pub project_id: String,
    pub path: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub parent_session_id: Option<String>,
    #[serde(default)]
    pub current_snapshot_id: Option<String>,
    #[serde(default)]
    pub turn_count: u32,
    /// Unix 毫秒时间戳字符串；旧 meta 缺省为空。
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    /// 最新一条非空用户输入摘要（截断）。
    #[serde(default)]
    pub last_user_preview: String,
    /// 上次使用的 agent 线程（main / worldbuild / lore）；空 = 未记录。
    #[serde(default)]
    pub agent_thread: String,
    /// 会话级 Goal（跨域编排）；旧 meta 缺省为 None。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<crate::goal::ThreadGoal>,
    /// Drive 闭环草稿与阶段；旧 meta 缺省为 None。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drive: Option<crate::drive::DriveRuntime>,
    /// Main 协作委派子任务表；旧 meta 缺省为 None。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collab: Option<crate::collab::CollabRuntime>,
}

impl SessionMeta {
    /// 排序键：updated_at → created_at → 0。
    pub fn sort_ts(&self) -> u64 {
        parse_ts(&self.updated_at)
            .or_else(|| parse_ts(&self.created_at))
            .unwrap_or(0)
    }

    pub fn has_substance(&self) -> bool {
        !self.last_user_preview.trim().is_empty()
    }
}

fn parse_ts(s: &str) -> Option<u64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    s.parse::<u64>().ok()
}

pub fn events_have_user_substance(events: &[TranscriptEvent]) -> bool {
    events.iter().any(|e| {
        e.kind == TranscriptKind::User && !e.text.trim().is_empty()
    })
}

pub fn last_user_preview_from_events(events: &[TranscriptEvent]) -> String {
    events
        .iter()
        .rev()
        .find(|e| e.kind == TranscriptKind::User && !e.text.trim().is_empty())
        .map(|e| truncate_user_preview(&e.text))
        .unwrap_or_default()
}

pub trait SessionStore: Send + Sync {
    fn create(&self, project_id: &str, title: &str) -> Result<SessionMeta, SessionError>;
    fn append(&self, session_id: &str, event: &TranscriptEvent) -> Result<(), SessionError>;
    fn load(&self, session_id: &str) -> Result<(SessionMeta, Vec<TranscriptEvent>), SessionError>;
    fn list(&self) -> Result<Vec<SessionMeta>, SessionError>;
    fn save_meta(&self, meta: &SessionMeta) -> Result<(), SessionError>;
    fn delete(&self, session_id: &str) -> Result<(), SessionError>;
    fn fork_from(
        &self,
        source_session_id: &str,
        from_turn: u32,
        title: &str,
    ) -> Result<(SessionMeta, Vec<TranscriptEvent>), SessionError>;
    /// 同会话回退到 `to_turn`（含）：截断 transcript，更新 meta。
    fn rewind_to(
        &self,
        session_id: &str,
        to_turn: u32,
    ) -> Result<(SessionMeta, Vec<TranscriptEvent>), SessionError>;
    fn rewrite_events(
        &self,
        session_id: &str,
        events: &[TranscriptEvent],
        meta: &SessionMeta,
    ) -> Result<(), SessionError>;
}

/// 项目 `.xujing/sessions/<id>.jsonl` + `<id>.meta.json`
pub struct JsonlSessionStore {
    root: PathBuf,
}

impl JsonlSessionStore {
    pub fn new(project_xujing_dir: impl AsRef<Path>) -> Result<Self, SessionError> {
        let root = project_xujing_dir.as_ref().join("sessions");
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    fn meta_path(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.meta.json"))
    }

    fn jsonl_path(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.jsonl"))
    }

    /// 删除无实质内容的会话；`keep` 指定的 id 一律保留（避免误删当前会话）。
    pub fn gc_empty_except(&self, keep: Option<&str>) -> Result<usize, SessionError> {
        if !self.root.exists() {
            return Ok(0);
        }
        let mut removed = 0usize;
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let Some(id) = name.strip_suffix(".meta.json") else {
                continue;
            };
            if keep.is_some_and(|k| k == id) {
                continue;
            }
            match self.read_meta(id) {
                Ok(m) if !m.has_substance() => {
                    // 若 jsonl 里其实已有用户内容，回填 preview 而非删除
                    if let Ok(events) = self.read_events(id) {
                        if events_have_user_substance(&events) {
                            let mut m = m;
                            m.last_user_preview = last_user_preview_from_events(&events);
                            let _ = self.write_meta(&m);
                            continue;
                        }
                    }
                    if self.delete(id).is_ok() {
                        removed += 1;
                    }
                }
                _ => {}
            }
        }
        Ok(removed)
    }

    fn read_events(&self, id: &str) -> Result<Vec<TranscriptEvent>, SessionError> {
        require_safe_path_id(id)?;
        let path = self.jsonl_path(id);
        let mut events = Vec::new();
        if !path.exists() {
            return Ok(events);
        }
        let f = File::open(&path)?;
        for line in BufReader::new(f).lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            events.push(serde_json::from_str(&line)?);
        }
        Ok(events)
    }

    fn read_meta(&self, id: &str) -> Result<SessionMeta, SessionError> {
        let mut meta = self.read_meta_quick(id)?;
        // 旧会话无 preview：从 jsonl 回填（写回磁盘便于下次）
        if meta.last_user_preview.is_empty() {
            if let Ok(events) = self.read_events(id) {
                let preview = last_user_preview_from_events(&events);
                if !preview.is_empty() {
                    meta.last_user_preview = preview;
                    let _ = self.write_meta(&meta);
                }
            }
        }
        Ok(meta)
    }

    /// 轻量读取：仅解析 JSON meta + 从文件 mtime 填充时间戳，不触发 events 回填写盘。
    /// 用于 `list()` 避免对每个会话做全文件解析 + 磁盘写入。
    fn read_meta_quick(&self, id: &str) -> Result<SessionMeta, SessionError> {
        require_safe_path_id(id)?;
        let path = self.meta_path(id);
        if !path.exists() {
            return Err(SessionError::NotFound(id.to_string()));
        }
        let text = fs::read_to_string(&path)?;
        let mut meta: SessionMeta = serde_json::from_str(&text)?;
        if meta.updated_at.is_empty() {
            if let Some(ms) = file_mtime_millis(&path)
                .or_else(|| file_mtime_millis(&self.jsonl_path(id)))
            {
                meta.updated_at = format!("{ms}");
                if meta.created_at.is_empty() {
                    meta.created_at = meta.updated_at.clone();
                }
            }
        }
        Ok(meta)
    }

    fn write_meta(&self, meta: &SessionMeta) -> Result<(), SessionError> {
        let text = serde_json::to_string_pretty(meta)?;
        fs::write(self.meta_path(&meta.id), text)?;
        Ok(())
    }
}

impl SessionStore for JsonlSessionStore {
    fn create(&self, project_id: &str, title: &str) -> Result<SessionMeta, SessionError> {
        let id = Uuid::new_v4().to_string();
        let path = self.jsonl_path(&id);
        File::create(&path)?;
        let now = chrono_like_now();
        let meta = SessionMeta {
            id: id.clone(),
            project_id: project_id.to_string(),
            path: path.to_string_lossy().to_string(),
            title: title.to_string(),
            parent_session_id: None,
            current_snapshot_id: None,
            turn_count: 0,
            created_at: now.clone(),
            updated_at: now,
            last_user_preview: String::new(),
            agent_thread: String::new(),
            goal: None,
            drive: None,
            collab: None,
        };
        self.write_meta(&meta)?;
        Ok(meta)
    }

    fn append(&self, session_id: &str, event: &TranscriptEvent) -> Result<(), SessionError> {
        let mut meta = self.read_meta(session_id)?;
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.jsonl_path(session_id))?;
        writeln!(f, "{}", serde_json::to_string(event)?)?;
        if event.turn > meta.turn_count {
            meta.turn_count = event.turn;
        }
        if let Some(ref sid) = event.snapshot_id {
            meta.current_snapshot_id = Some(sid.clone());
        }
        if event.kind == TranscriptKind::User {
            let preview = truncate_user_preview(&event.text);
            if !preview.is_empty() {
                meta.last_user_preview = preview;
            }
        }
        meta.updated_at = chrono_like_now();
        if meta.created_at.is_empty() {
            meta.created_at = meta.updated_at.clone();
        }
        self.write_meta(&meta)?;
        Ok(())
    }

    fn load(&self, session_id: &str) -> Result<(SessionMeta, Vec<TranscriptEvent>), SessionError> {
        let meta = self.read_meta(session_id)?;
        let events = self.read_events(session_id)?;
        Ok((meta, events))
    }

    fn list(&self) -> Result<Vec<SessionMeta>, SessionError> {
        let mut out = Vec::new();
        if !self.root.exists() {
            return Ok(out);
        }
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if let Some(id) = name.strip_suffix(".meta.json") {
                match self.read_meta_quick(id) {
                    Ok(m) if m.has_substance() => out.push(m),
                    Ok(_) => {}
                    Err(_) => {}
                }
            }
        }
        out.sort_by(|a, b| match b.sort_ts().cmp(&a.sort_ts()) {
            Ordering::Equal => b.id.cmp(&a.id),
            o => o,
        });
        Ok(out)
    }

    fn save_meta(&self, meta: &SessionMeta) -> Result<(), SessionError> {
        let mut meta = meta.clone();
        meta.updated_at = chrono_like_now();
        if meta.created_at.is_empty() {
            meta.created_at = meta.updated_at.clone();
        }
        self.write_meta(&meta)
    }

    fn delete(&self, session_id: &str) -> Result<(), SessionError> {
        require_safe_path_id(session_id)?;
        let meta = self.meta_path(session_id);
        let jsonl = self.jsonl_path(session_id);
        if meta.exists() {
            fs::remove_file(&meta)?;
        }
        if jsonl.exists() {
            fs::remove_file(&jsonl)?;
        }
        Ok(())
    }

    fn fork_from(
        &self,
        source_session_id: &str,
        from_turn: u32,
        title: &str,
    ) -> Result<(SessionMeta, Vec<TranscriptEvent>), SessionError> {
        let (src_meta, src_events) = self.load(source_session_id)?;
        let kept: Vec<_> = src_events
            .into_iter()
            .filter(|e| e.turn <= from_turn)
            .collect();
        let snap = kept
            .iter()
            .rev()
            .find_map(|e| e.snapshot_id.clone())
            .or(src_meta.current_snapshot_id.clone());

        let mut meta = self.create(&src_meta.project_id, title)?;
        meta.parent_session_id = Some(source_session_id.to_string());
        meta.current_snapshot_id = snap;
        meta.turn_count = from_turn;
        meta.last_user_preview = last_user_preview_from_events(&kept);
        meta.agent_thread = src_meta.agent_thread;
        meta.updated_at = chrono_like_now();
        self.write_meta(&meta)?;
        self.rewrite_events(&meta.id, &kept, &meta)?;
        Ok((meta, kept))
    }

    fn rewind_to(
        &self,
        session_id: &str,
        to_turn: u32,
    ) -> Result<(SessionMeta, Vec<TranscriptEvent>), SessionError> {
        let (mut meta, src_events) = self.load(session_id)?;
        let has_user = src_events.iter().any(|e| {
            e.turn == to_turn && e.kind == TranscriptKind::User && !e.text.trim().is_empty()
        });
        if !has_user {
            return Err(SessionError::Message(format!(
                "回合 {to_turn} 没有可回退的用户消息"
            )));
        }
        let kept: Vec<_> = src_events
            .into_iter()
            .filter(|e| e.turn < to_turn)
            .collect();
        // 只用 kept 内快照，避免指向被砍掉的未来世界
        let snap = kept.iter().rev().find_map(|e| e.snapshot_id.clone());
        meta.current_snapshot_id = snap;
        meta.turn_count = kept.iter().map(|e| e.turn).max().unwrap_or(0);
        meta.last_user_preview = last_user_preview_from_events(&kept);
        meta.updated_at = chrono_like_now();
        self.rewrite_events(session_id, &kept, &meta)?;
        Ok((meta, kept))
    }

    fn rewrite_events(
        &self,
        session_id: &str,
        events: &[TranscriptEvent],
        meta: &SessionMeta,
    ) -> Result<(), SessionError> {
        require_safe_path_id(session_id)?;
        let path = self.jsonl_path(session_id);
        let mut f = File::create(&path)?;
        for e in events {
            writeln!(f, "{}", serde_json::to_string(e)?)?;
        }
        let mut meta = meta.clone();
        if meta.last_user_preview.is_empty() {
            meta.last_user_preview = last_user_preview_from_events(events);
        }
        meta.updated_at = chrono_like_now();
        if meta.created_at.is_empty() {
            meta.created_at = meta.updated_at.clone();
        }
        self.write_meta(&meta)?;
        Ok(())
    }
}

/// 当前会话是否有实质内容（至少一条非空用户输入）。
pub fn session_has_substance(store: &dyn SessionStore, session_id: &str) -> bool {
    match store.load(session_id) {
        Ok((meta, events)) => {
            meta.has_substance() || events_have_user_substance(&events)
        }
        Err(_) => false,
    }
}

/// 选择器选中索引钳制。
pub fn clamp_session_selection(selected: usize, len: usize) -> usize {
    if len == 0 {
        0
    } else {
        selected.min(len - 1)
    }
}

pub fn move_session_selection(selected: usize, len: usize, delta: i32) -> usize {
    if len == 0 {
        return 0;
    }
    let cur = selected.min(len - 1) as i32;
    let next = (cur + delta).clamp(0, (len - 1) as i32);
    next as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::Duration;
    use tempfile::tempdir;

    #[test]
    fn jsonl_append_load_fork() {
        let dir = tempdir().unwrap();
        let store = JsonlSessionStore::new(dir.path()).unwrap();
        let meta = store.create("proj1", "test").unwrap();
        assert!(!meta.created_at.is_empty());
        assert!(!meta.updated_at.is_empty());
        store
            .append(
                &meta.id,
                &TranscriptEvent::new(1, TranscriptKind::User, "你好"),
            )
            .unwrap();
        store
            .append(
                &meta.id,
                &TranscriptEvent::new(1, TranscriptKind::AssistantNarrative, "世界")
                    .with_snapshot("snap-1"),
            )
            .unwrap();
        let (m, events) = store.load(&meta.id).unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(m.current_snapshot_id.as_deref(), Some("snap-1"));
        assert_eq!(m.last_user_preview, "你好");

        let (forked, fe) = store.fork_from(&meta.id, 1, "fork").unwrap();
        assert_eq!(fe.len(), 2);
        assert_eq!(forked.parent_session_id.as_deref(), Some(meta.id.as_str()));
        assert_eq!(forked.last_user_preview, "你好");
        assert_eq!(store.load(&meta.id).unwrap().1.len(), 2);
    }

    #[test]
    fn list_newest_first_by_updated_at() {
        let dir = tempdir().unwrap();
        let store = JsonlSessionStore::new(dir.path()).unwrap();
        let a = store.create("p", "old").unwrap();
        thread::sleep(Duration::from_millis(20));
        let b = store.create("p", "new").unwrap();
        store
            .append(
                &b.id,
                &TranscriptEvent::new(1, TranscriptKind::User, "先写b"),
            )
            .unwrap();
        thread::sleep(Duration::from_millis(20));
        store
            .append(
                &a.id,
                &TranscriptEvent::new(1, TranscriptKind::User, "再写a"),
            )
            .unwrap();

        let list = store.list().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, a.id, "最近更新的应排第一");
        assert_eq!(list[0].last_user_preview, "再写a");
        assert_eq!(list[1].id, b.id);
    }

    #[test]
    fn empty_session_not_listed_but_kept_until_gc() {
        let dir = tempdir().unwrap();
        let store = JsonlSessionStore::new(dir.path()).unwrap();
        let empty = store.create("p", "empty").unwrap();
        let kept = store.create("p", "kept").unwrap();
        store
            .append(
                &kept.id,
                &TranscriptEvent::new(1, TranscriptKind::User, "有内容"),
            )
            .unwrap();

        // list 不删除空会话文件
        let list = store.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, kept.id);
        assert!(store.meta_path(&empty.id).exists());
        assert!(store.jsonl_path(&empty.id).exists());

        // 再次 list 仍不删
        let _ = store.list().unwrap();
        assert!(store.meta_path(&empty.id).exists());
    }

    #[test]
    fn gc_empty_except_protects_keep_id() {
        let dir = tempdir().unwrap();
        let store = JsonlSessionStore::new(dir.path()).unwrap();
        let current = store.create("p", "current").unwrap();
        let orphan = store.create("p", "orphan").unwrap();
        let kept = store.create("p", "kept").unwrap();
        store
            .append(
                &kept.id,
                &TranscriptEvent::new(1, TranscriptKind::User, "有内容"),
            )
            .unwrap();

        let n = store.gc_empty_except(Some(&current.id)).unwrap();
        assert_eq!(n, 1);
        assert!(store.meta_path(&current.id).exists());
        assert!(!store.meta_path(&orphan.id).exists());
        assert!(store.meta_path(&kept.id).exists());
    }

    #[test]
    fn rewind_to_truncates_same_session() {
        let dir = tempdir().unwrap();
        let store = JsonlSessionStore::new(dir.path()).unwrap();
        let meta = store.create("p", "rew").unwrap();
        let id = meta.id.clone();
        store
            .append(
                &id,
                &TranscriptEvent::new(1, TranscriptKind::User, "第一句"),
            )
            .unwrap();
        store
            .append(
                &id,
                &TranscriptEvent::new(1, TranscriptKind::AssistantNarrative, "答一"),
            )
            .unwrap();
        store
            .append(
                &id,
                &TranscriptEvent::new(2, TranscriptKind::User, "第二句")
                    .with_snapshot("snap-early"),
            )
            .unwrap();
        // SnapshotBound-style: snapshot on event
        store
            .append(
                &id,
                &TranscriptEvent::new(2, TranscriptKind::SnapshotBound, "snap")
                    .with_snapshot("snap-t2"),
            )
            .unwrap();
        store
            .append(
                &id,
                &TranscriptEvent::new(3, TranscriptKind::User, "第三句"),
            )
            .unwrap();
        store
            .append(
                &id,
                &TranscriptEvent::new(3, TranscriptKind::AssistantNarrative, "答三"),
            )
            .unwrap();

        let (m, kept) = store.rewind_to(&id, 2).unwrap();
        assert_eq!(m.id, id);
        // 回到 turn2 发送前：只保留 turn1
        assert_eq!(m.turn_count, 1);
        assert_eq!(m.last_user_preview, "第一句");
        assert!(m.current_snapshot_id.is_none());
        assert_eq!(kept.len(), 2); // u1, a1
        assert!(!kept.iter().any(|e| e.turn >= 2));

        let (m2, ev2) = store.load(&id).unwrap();
        assert_eq!(m2.id, id);
        assert_eq!(ev2.len(), 2);

        // 再回退到第一句发送前 → 清空用户内容
        let (m3, kept3) = store.rewind_to(&id, 1).unwrap();
        assert_eq!(m3.turn_count, 0);
        assert!(m3.last_user_preview.is_empty());
        assert!(kept3.is_empty());

        let err = store.rewind_to(&id, 9).unwrap_err();
        assert!(err.to_string().contains("没有可回退"));
    }

    #[test]
    fn format_session_time_shape() {
        // 2026-07-15 00:00:00 UTC ≈ 对应本地时区字符串含分隔符
        let s = format_session_time("1752537600000");
        assert!(s.contains('-') && s.contains(':'), "got {s}");
        assert_eq!(s.len(), 19);
        assert_eq!(format_session_time(""), "-");
    }

    #[test]
    fn truncate_preview() {
        let long = "字".repeat(50);
        let p = truncate_user_preview(&long);
        assert!(p.ends_with('…'));
        assert_eq!(p.chars().count(), USER_PREVIEW_MAX_CHARS + 1);
    }

    #[test]
    fn legacy_meta_without_timestamps_lists_ok() {
        let dir = tempdir().unwrap();
        let store = JsonlSessionStore::new(dir.path()).unwrap();
        let meta = store.create("p", "legacy").unwrap();
        store
            .append(
                &meta.id,
                &TranscriptEvent::new(1, TranscriptKind::User, "旧会话"),
            )
            .unwrap();
        let path = store.meta_path(&meta.id);
        let raw = format!(
            r#"{{"id":"{}","project_id":"p","path":"{}","title":"legacy","turn_count":1}}"#,
            meta.id,
            meta.path.replace('\\', "\\\\")
        );
        fs::write(&path, raw).unwrap();
        // list() 用 read_meta_quick（不回填 preview）；旧 meta 无 preview → has_substance false → 不列出
        let list = store.list().unwrap();
        assert_eq!(list.len(), 0);
        // 但 load() 回填 preview（写回磁盘），且时间戳从 mtime 填充
        let (loaded, _) = store.load(&meta.id).unwrap();
        assert_eq!(loaded.last_user_preview, "旧会话");
        assert!(!loaded.updated_at.is_empty());
        // 回填后 list() 能列出
        let list = store.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].last_user_preview, "旧会话");
        assert!(!list[0].updated_at.is_empty());
    }

    #[test]
    fn selection_helpers() {
        assert_eq!(clamp_session_selection(5, 3), 2);
        assert_eq!(clamp_session_selection(0, 0), 0);
        assert_eq!(move_session_selection(0, 3, -1), 0);
        assert_eq!(move_session_selection(0, 3, 1), 1);
        assert_eq!(move_session_selection(2, 3, 1), 2);
    }

    #[test]
    fn session_has_substance_helper() {
        let dir = tempdir().unwrap();
        let store = JsonlSessionStore::new(dir.path()).unwrap();
        let m = store.create("p", "t").unwrap();
        assert!(!session_has_substance(&store, &m.id));
        store
            .append(
                &m.id,
                &TranscriptEvent::new(1, TranscriptKind::User, "hi"),
            )
            .unwrap();
        assert!(session_has_substance(&store, &m.id));
    }

    #[test]
    fn reject_unsafe_session_id() {
        assert!(is_safe_path_id("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"));
        assert!(!is_safe_path_id("../etc/passwd"));
        assert!(!is_safe_path_id("foo/bar"));
        let dir = tempdir().unwrap();
        let store = JsonlSessionStore::new(dir.path()).unwrap();
        let err = store.load("../etc/passwd").unwrap_err();
        assert!(
            matches!(err, SessionError::Message(_)) || matches!(err, SessionError::NotFound(_)),
            "{err}"
        );
    }
}
