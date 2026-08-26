//! 无头门闩邮箱：`--gate dsh` 模式下，把每一张问答卡片落盘，轮询等待 DSH 的答案文件。
//!
//! 只序列化「卡片」（`UserInputRequest`，纯数据）与「答案」（choice index + note）；
//! 门闩的 `UserInputPurpose`（含 pending、oneshot、AtomicBool 等不可序列化对象）始终留在
//! 活进程内，由调用方（headless / gen_pump）在拿到 `UserInputResponse` 后走与人类点击
//! 相同的 `apply_user_input_response` 路径，因此不绕过任何写库/审计/铁律门闩。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::time::sleep;
use xujing_agent::{
    UserInputAnswer, UserInputRequest, UserInputResponse, OTHER_OPTION_LABEL, USER_NOTE_PREFIX,
};

/// 无头门闩模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GateMode {
    /// 现状：`/goal` 改写为无人值守（LLM 代确认）。
    Auto,
    /// DSH 逐张门闩卡片决策：`/goal` 保持 Assist，卡片落盘等答案。
    Dsh,
}

impl GateMode {
    pub(crate) fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "dsh" => Ok(Self::Dsh),
            other => Err(format!("--gate 须为 auto|dsh，收到：{other}")),
        }
    }
}

/// 单张门闩卡片等待 DSH 决定的超时（秒）。
/// DSH 侧受轮询纪律限制（间隔 ≥1 分钟）且常等用户指令，600s 常被审计轮+人工确认挤爆，
/// 导致「正文门闩卡已落盘但未及作答」→ 超时暂停 Goal。放宽到 3600s，仍在 4h 总时限内。
pub(crate) const GATE_TIMEOUT_SECS: u64 = 3600;

/// 门闩邮箱：`<project>/.xujing/gate.json`（卡片）与 `gate.answer.json`（答案）。
pub(crate) struct GateSink {
    gate_path: PathBuf,
    answer_path: PathBuf,
    session_id: String,
    seq: AtomicU64,
    timeout: Duration,
}

impl GateSink {
    pub(crate) fn new(project_root: &Path, session_id: String) -> Self {
        let dir = project_root.join(".xujing");
        Self {
            gate_path: dir.join("gate.json"),
            answer_path: dir.join("gate.answer.json"),
            session_id,
            seq: AtomicU64::new(0),
            timeout: Duration::from_secs(GATE_TIMEOUT_SECS),
        }
    }

    /// 启动前清理上次崩溃残留的卡片/答案，避免脏答案串门。
    pub(crate) fn clear_stale(&self) {
        let _ = std::fs::remove_file(&self.gate_path);
        let _ = std::fs::remove_file(&self.answer_path);
    }

    /// 写卡片 → 轮询答案 → 构造响应。超时返回 `None`（调用方决定暂停/取消）。
    pub(crate) async fn await_answer(
        &self,
        request: &UserInputRequest,
        kind: &str,
        objective: &str,
        checklist: &str,
        summary: &str,
    ) -> Option<UserInputResponse> {
        // gate_id 加进程 PID 前缀：同一 session 可能被多个 exec 进程先后 resume（如超时残留），
        // 各自 seq 都从 0 起，若仅用 session-seq 会撞 id，导致新进程的答案被旧进程误消费。
        let gate_id = format!(
            "{}-{}-{}",
            self.session_id,
            std::process::id(),
            self.seq.fetch_add(1, Ordering::SeqCst)
        );
        let questions_value =
            serde_json::to_value(&request.questions).unwrap_or(serde_json::Value::Null);
        let card = serde_json::json!({
            "gate_id": &gate_id,
            "kind": kind,
            "questions": questions_value,
            "context": {
                "objective": objective,
                "checklist": checklist,
                "summary": summary,
            },
        });
        write_json_atomic(&self.gate_path, &card);

        let deadline = tokio::time::Instant::now() + self.timeout;
        loop {
            if let Some(resp) = self.try_read_answer(&gate_id, request) {
                let _ = std::fs::remove_file(&self.gate_path);
                let _ = std::fs::remove_file(&self.answer_path);
                return Some(resp);
            }
            if tokio::time::Instant::now() >= deadline {
                let _ = std::fs::remove_file(&self.gate_path);
                return None;
            }
            sleep(Duration::from_millis(200)).await;
        }
    }

    /// 若答案文件存在且 `gate_id` 匹配，则解析为响应；否则 `None`（继续等）。
    fn try_read_answer(
        &self,
        gate_id: &str,
        request: &UserInputRequest,
    ) -> Option<UserInputResponse> {
        let text = std::fs::read_to_string(&self.answer_path).ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        if v.get("gate_id").and_then(|s| s.as_str()) != Some(gate_id) {
            return None;
        }
        let answers = v.get("answers").and_then(|a| a.as_array())?;
        let mut map: HashMap<String, (usize, String)> = HashMap::new();
        for a in answers {
            let qid = a.get("question_id").and_then(|s| s.as_str())?.to_string();
            let idx = a.get("choice_index").and_then(|n| n.as_u64())? as usize;
            let note = a
                .get("note")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string();
            map.insert(qid, (idx, note));
        }
        if map.is_empty() {
            return None;
        }
        // 漏答任一题视为无效答案，继续等（不默认第一项，避免静默误选）。
        if !request
            .questions
            .iter()
            .all(|q| map.contains_key(&q.id))
        {
            return None;
        }
        Some(response_from_answers(request, &map))
    }
}

/// 由 `question_id → (choice_index, note)` 构造 `UserInputResponse`。
/// 调用方须先校验答案覆盖全部问题（`try_read_answer` 漏答即拒）；
/// `choice_index` 越界（≥ options.len()）当作「其它」自由输入；note 非空时附 `user_note: …`。
/// 与 `OverlayState::build_response` 的语义一致。
pub(crate) fn response_from_answers(
    request: &UserInputRequest,
    answers: &HashMap<String, (usize, String)>,
) -> UserInputResponse {
    let mut out = HashMap::new();
    for q in &request.questions {
        let (idx, note) = answers
            .get(&q.id)
            .cloned()
            .unwrap_or_else(|| (0, String::new()));
        let mut entries = Vec::new();
        if idx < q.options.len() {
            entries.push(q.options[idx].label.clone());
        } else {
            entries.push(OTHER_OPTION_LABEL.to_string());
        }
        let note = note.trim().to_string();
        if !note.is_empty() {
            entries.push(format!("{USER_NOTE_PREFIX}{note}"));
        }
        out.insert(
            q.id.clone(),
            UserInputAnswer { answers: entries },
        );
    }
    UserInputResponse { answers: out }
}

fn write_json_atomic(path: &Path, value: &serde_json::Value) {
    let tmp = path.with_extension("json.tmp");
    if let Ok(s) = serde_json::to_string_pretty(value) {
        let _ = std::fs::write(&tmp, s);
        // Windows 下 rename 覆盖已有文件会失败，先删旧文件再改名。
        let _ = std::fs::remove_file(path);
        let _ = std::fs::rename(&tmp, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xujing_agent::{UserQuestion, UserQuestionOption};

    fn req() -> UserInputRequest {
        UserInputRequest {
            questions: vec![UserQuestion {
                id: "pending".into(),
                header: "写库".into(),
                question: "是否写库？".into(),
                options: vec![
                    UserQuestionOption { label: "是".into(), description: "入库".into() },
                    UserQuestionOption { label: "跳过".into(), description: "不写".into() },
                ],
                is_other: true,
            }],
        }
    }

    #[test]
    fn response_from_choice_index_and_note() {
        let mut map = HashMap::new();
        map.insert("pending".to_string(), (1usize, "这章再想想".to_string()));
        let resp = response_from_answers(&req(), &map);
        let a = resp.answers.get("pending").unwrap();
        assert_eq!(a.answers, vec!["跳过", "user_note: 这章再想想"]);
    }

    #[test]
    fn response_out_of_range_maps_to_other() {
        let mut map = HashMap::new();
        map.insert("pending".to_string(), (5usize, "自由".to_string()));
        let resp = response_from_answers(&req(), &map);
        assert_eq!(resp.answers.get("pending").unwrap().answers[0], "其它");
    }

    #[test]
    fn gate_mode_parse() {
        assert_eq!(GateMode::parse("dsh").unwrap(), GateMode::Dsh);
        assert_eq!(GateMode::parse("AUTO").unwrap(), GateMode::Auto);
        assert!(GateMode::parse("bad").is_err());
    }

    #[test]
    fn try_read_answer_rejects_mismatched_gate_id() {
        let dir = std::env::temp_dir().join(format!("xujing-gate-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".xujing")).unwrap();
        let sink = GateSink::new(&dir, "sess-1".into());
        std::fs::write(
            &sink.answer_path,
            r#"{"gate_id":"sess-other","answers":[{"question_id":"pending","choice_index":0}]}"#,
        )
        .unwrap();
        assert!(sink.try_read_answer("sess-1", &req()).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn try_read_answer_rejects_missing_question_answer() {
        let dir = std::env::temp_dir().join(format!("xujing-gate-miss-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".xujing")).unwrap();
        let sink = GateSink::new(&dir, "sess-1".into());
        // 答案漏掉 pending 题：视为无效，继续等而不是默认第一项。
        std::fs::write(
            &sink.answer_path,
            r#"{"gate_id":"sess-1-0","answers":[{"question_id":"other","choice_index":0}]}"#,
        )
        .unwrap();
        assert!(sink.try_read_answer("sess-1-0", &req()).is_none());
        // 补齐后可解析。
        std::fs::write(
            &sink.answer_path,
            r#"{"gate_id":"sess-1-0","answers":[{"question_id":"pending","choice_index":1}]}"#,
        )
        .unwrap();
        let resp = sink.try_read_answer("sess-1-0", &req()).unwrap();
        assert_eq!(
            resp.answers.get("pending").unwrap().answers,
            vec!["跳过".to_string()]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
