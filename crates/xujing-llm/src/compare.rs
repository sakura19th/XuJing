//! 模型对照：同提示词并行生成 → 全部完成后一次汇总横评选最佳。

use crate::{ChatMessage, LlmProvider, LlmRequest, LlmStreamEvent};
use async_trait::async_trait;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::mpsc::UnboundedSender;

pub const MIN_GENERATORS: usize = 2;
pub const MAX_GENERATORS: usize = 6;

#[derive(Debug, Error)]
pub enum CompareError {
    #[error("{0}")]
    Message(String),
}

/// 单路生成配置（已构建好的 provider）。
#[derive(Clone)]
pub struct CompareGenerator {
    pub profile_name: String,
    pub model: String,
    pub temperature: Option<f64>,
    pub extra_body: Option<Value>,
    pub provider: Arc<dyn LlmProvider>,
}

/// 审计配置。
#[derive(Clone)]
pub struct CompareAuditor {
    pub profile_name: String,
    pub model: String,
    pub temperature: Option<f64>,
    pub extra_body: Option<Value>,
    pub provider: Arc<dyn LlmProvider>,
}

/// 单路对照生成上下文。引擎只应发送 `CandidateDelta` / `CandidateTool`；
/// `CandidateStarted` / `CandidateDone` 由 `run_compare` 统一发出。
pub struct CompareGenerateCtx {
    pub index: usize,
    pub generator: CompareGenerator,
    pub system: String,
    pub prompt: String,
    pub events: UnboundedSender<CompareEvent>,
}

/// 可插拔单路生成（对照台只读 Tool Loop 由 xujing-agent 实现）。
/// `None` 时 `run_compare` 走单次 stream（不处理 tool_calls）。
#[async_trait]
pub trait CompareCandidateEngine: Send + Sync {
    async fn generate(&self, ctx: CompareGenerateCtx) -> Result<String, String>;
}

#[derive(Clone)]
pub struct CompareInput {
    /// 用户提示词。
    pub prompt: String,
    /// 生成用 system（已渲染）。
    pub system: String,
    /// 审计用 system（已渲染）。
    pub audit_system: String,
    pub generators: Vec<CompareGenerator>,
    pub auditor: CompareAuditor,
    /// 有值则每路走引擎（可含 Tool Loop）；空则单次 stream。
    pub engine: Option<Arc<dyn CompareCandidateEngine>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CompareScore {
    pub overall: f64,
    #[serde(default)]
    pub scores: Value,
    #[serde(default)]
    pub strengths: Vec<String>,
    #[serde(default)]
    pub weaknesses: Vec<String>,
    #[serde(default)]
    pub comment: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BatchAuditCandidate {
    /// 审计包内下标（候选1 → 0），映射到 generator index 由调用方完成。
    pub index: usize,
    pub score: CompareScore,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BatchAuditResult {
    /// 审计包内最佳下标。
    pub best_index: usize,
    /// 从优到劣的审计包内下标。
    pub ranking: Vec<usize>,
    pub verdict: String,
    pub candidates: Vec<BatchAuditCandidate>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CompareEvent {
    CandidateStarted {
        index: usize,
        profile: String,
    },
    CandidateDelta {
        index: usize,
        text: String,
    },
    CandidateDone {
        index: usize,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// 只读 tool 摘要（非正式正文，不进横评语料）。
    CandidateTool {
        index: usize,
        summary: String,
    },
    /// 汇总横评开始（全部生成完成之后）。
    AuditStarted {},
    /// 汇总横评结束；index 均为真实 generator index。
    AuditDone {
        #[serde(skip_serializing_if = "Option::is_none")]
        best_index: Option<usize>,
        #[serde(default)]
        ranking: Vec<usize>,
        #[serde(default)]
        verdict: String,
        #[serde(default)]
        candidates: Vec<BatchAuditCandidate>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    RunDone {
        /// 从优到劣的真实 generator index。
        ranking: Vec<usize>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CandidateSnapshot {
    pub index: usize,
    pub profile: String,
    pub model: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<CompareScore>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audit_error: Option<String>,
    /// 本路 tool 摘要（旧快照缺省为空）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_summaries: Vec<String>,
}

fn validate_input(input: &CompareInput) -> Result<(), CompareError> {
    if input.prompt.trim().is_empty() {
        return Err(CompareError::Message("提示词不能为空".into()));
    }
    let n = input.generators.len();
    if !(MIN_GENERATORS..=MAX_GENERATORS).contains(&n) {
        return Err(CompareError::Message(format!(
            "生成模型数量须在 {MIN_GENERATORS}..={MAX_GENERATORS}，当前 {n}"
        )));
    }
    let mut names: Vec<_> = input
        .generators
        .iter()
        .map(|g| g.profile_name.as_str())
        .collect();
    names.sort_unstable();
    names.dedup();
    if names.len() != input.generators.len() {
        return Err(CompareError::Message("生成 profile 不可重复".into()));
    }
    Ok(())
}

/// 把生成阶段事件写进快照。返回是否为本路 `CandidateDone`。
fn apply_generate_event(snapshots: &mut [CandidateSnapshot], ev: &CompareEvent) -> bool {
    match ev {
        CompareEvent::CandidateDelta { index, text } => {
            if let Some(s) = snapshots.get_mut(*index) {
                s.text.push_str(text);
            }
            false
        }
        CompareEvent::CandidateTool { index, summary } => {
            if let Some(s) = snapshots.get_mut(*index) {
                if !summary.is_empty() {
                    s.tool_summaries.push(summary.clone());
                }
            }
            false
        }
        CompareEvent::CandidateDone { index, text, error } => {
            if let Some(s) = snapshots.get_mut(*index) {
                if !text.is_empty() {
                    s.text = text.clone();
                }
                s.error = error.clone();
                s.done = true;
            }
            true
        }
        _ => false,
    }
}

/// 流式拉取全文；失败返回 Err。
async fn stream_to_text(
    provider: &dyn LlmProvider,
    request: LlmRequest,
    mut on_delta: impl FnMut(&str),
) -> Result<String, String> {
    let mut stream = provider.stream(&request).await.map_err(|e| e.to_string())?;
    let mut acc = String::new();
    while let Some(ev) = stream.next().await {
        match ev.map_err(|e| e.to_string())? {
            LlmStreamEvent::ContentDelta { text } => {
                if !text.is_empty() {
                    acc.push_str(&text);
                    on_delta(&text);
                }
            }
            LlmStreamEvent::Finished { .. } => break,
            LlmStreamEvent::ReasoningDelta { .. } | LlmStreamEvent::ToolCallDelta { .. } => {}
        }
    }
    if acc.trim().is_empty() {
        Err("模型返回空正文".into())
    } else {
        Ok(acc)
    }
}

/// 汇总审计 user：提示词 + 全部成功候选（不暴露 profile 名）。
fn build_batch_audit_user(prompt: &str, pack: &[(usize, &str)]) -> String {
    let mut out = format!("用户提示词：\n---\n{prompt}\n---\n\n");
    for (pack_i, (_gen_i, body)) in pack.iter().enumerate() {
        out.push_str(&format!(
            "候选{}正文（index={}）：\n---\n{body}\n---\n\n",
            pack_i + 1,
            pack_i,
            body = body
        ));
    }
    out.push_str("请横向比较以上全部候选，按 system 要求只输出合法 JSON（含 best_index / ranking / verdict / candidates）。");
    out
}

/// 从模型输出中抠出 JSON 对象。
pub fn extract_json_object(s: &str) -> Option<&str> {
    let start = s.find('{')?;
    let end = s.rfind('}')?;
    if end >= start {
        Some(&s[start..=end])
    } else {
        None
    }
}

fn score_from_value(v: &Value) -> Result<CompareScore, String> {
    let overall = v
        .get("overall")
        .and_then(|x| x.as_f64().or_else(|| x.as_i64().map(|n| n as f64)))
        .ok_or_else(|| "候选缺少 overall".to_string())?;
    Ok(CompareScore {
        overall,
        scores: v
            .get("scores")
            .cloned()
            .unwrap_or(Value::Object(Default::default())),
        strengths: v
            .get("strengths")
            .and_then(|x| serde_json::from_value(x.clone()).ok())
            .unwrap_or_default(),
        weaknesses: v
            .get("weaknesses")
            .and_then(|x| serde_json::from_value(x.clone()).ok())
            .unwrap_or_default(),
        comment: v
            .get("comment")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

/// 解析单篇分数（兼容旧格式 / 测试）。
pub fn parse_compare_score(raw: &str) -> Result<CompareScore, String> {
    let trimmed = raw.trim();
    let json_str = extract_json_object(trimmed).unwrap_or(trimmed);
    let v: Value =
        serde_json::from_str(json_str).map_err(|e| format!("审计 JSON 解析失败: {e}"))?;
    score_from_value(&v)
}

/// 解析汇总横评 JSON。
pub fn parse_batch_audit(raw: &str, pack_len: usize) -> Result<BatchAuditResult, String> {
    if pack_len == 0 {
        return Err("无可审计候选".into());
    }
    let trimmed = raw.trim();
    let json_str = extract_json_object(trimmed).unwrap_or(trimmed);
    let v: Value =
        serde_json::from_str(json_str).map_err(|e| format!("汇总审计 JSON 解析失败: {e}"))?;

    let best_index = v
        .get("best_index")
        .and_then(|x| x.as_u64().or_else(|| x.as_i64().map(|n| n as u64)))
        .ok_or_else(|| "缺少 best_index".to_string())? as usize;
    if best_index >= pack_len {
        return Err(format!("best_index={best_index} 越界（候选数 {pack_len}）"));
    }

    let mut ranking: Vec<usize> = v
        .get("ranking")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| {
                    x.as_u64()
                        .or_else(|| x.as_i64().map(|n| n as u64))
                        .map(|n| n as usize)
                })
                .filter(|i| *i < pack_len)
                .collect()
        })
        .unwrap_or_default();
    // 补全缺失下标
    for i in 0..pack_len {
        if !ranking.contains(&i) {
            ranking.push(i);
        }
    }
    // 确保 best 在首位
    if let Some(pos) = ranking.iter().position(|&i| i == best_index) {
        if pos != 0 {
            ranking.remove(pos);
            ranking.insert(0, best_index);
        }
    }

    let verdict = v
        .get("verdict")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();

    let mut candidates = Vec::new();
    if let Some(arr) = v.get("candidates").and_then(|x| x.as_array()) {
        for item in arr {
            let idx = item
                .get("index")
                .and_then(|x| x.as_u64().or_else(|| x.as_i64().map(|n| n as u64)))
                .map(|n| n as usize)
                .unwrap_or(usize::MAX);
            if idx >= pack_len {
                continue;
            }
            let score = score_from_value(item)?;
            candidates.push(BatchAuditCandidate { index: idx, score });
        }
    }
    // 若模型漏写某些候选，用占位分补齐
    for i in 0..pack_len {
        if !candidates.iter().any(|c| c.index == i) {
            candidates.push(BatchAuditCandidate {
                index: i,
                score: CompareScore {
                    overall: if i == best_index { 7.0 } else { 5.0 },
                    scores: Value::Object(Default::default()),
                    strengths: vec![],
                    weaknesses: vec![],
                    comment: "（审计未给出该候选分项）".into(),
                },
            });
        }
    }
    candidates.sort_by_key(|c| c.index);

    Ok(BatchAuditResult {
        best_index,
        ranking,
        verdict,
        candidates,
    })
}

/// 执行一轮对照；通过 `on_event` 推送进度（供 SSE）。
pub async fn run_compare(
    input: CompareInput,
    mut on_event: impl FnMut(CompareEvent),
) -> Result<Vec<CandidateSnapshot>, CompareError> {
    validate_input(&input)?;

    let n = input.generators.len();
    let mut snapshots: Vec<CandidateSnapshot> = input
        .generators
        .iter()
        .enumerate()
        .map(|(i, g)| CandidateSnapshot {
            index: i,
            profile: g.profile_name.clone(),
            model: g.model.clone(),
            ..Default::default()
        })
        .collect();

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<CompareEvent>();
    let mut gen_handles = Vec::with_capacity(n);

    for (i, g) in input.generators.iter().enumerate() {
        let _ = tx.send(CompareEvent::CandidateStarted {
            index: i,
            profile: g.profile_name.clone(),
        });
        let gen = g.clone();
        let system = input.system.clone();
        let prompt = input.prompt.clone();
        let engine = input.engine.clone();
        let tx = tx.clone();
        gen_handles.push(tokio::spawn(async move {
            let result = if let Some(engine) = engine {
                engine
                    .generate(CompareGenerateCtx {
                        index: i,
                        generator: gen,
                        system,
                        prompt,
                        events: tx.clone(),
                    })
                    .await
            } else {
                let messages = vec![ChatMessage::system(system), ChatMessage::user(prompt)];
                let mut req = LlmRequest::simple(messages, gen.model.clone(), true);
                req.temperature = gen.temperature;
                req.extra_body = gen.extra_body.clone();
                stream_to_text(gen.provider.as_ref(), req, |delta| {
                    let _ = tx.send(CompareEvent::CandidateDelta {
                        index: i,
                        text: delta.to_string(),
                    });
                })
                .await
            };
            match result {
                Ok(text) => {
                    let _ = tx.send(CompareEvent::CandidateDone {
                        index: i,
                        text: text.clone(),
                        error: None,
                    });
                    Ok::<_, String>(text)
                }
                Err(e) => {
                    let _ = tx.send(CompareEvent::CandidateDone {
                        index: i,
                        text: String::new(),
                        error: Some(e.clone()),
                    });
                    Err(e)
                }
            }
        }));
    }
    drop(tx);

    let mut finished_gens = 0;
    while let Some(ev) = rx.recv().await {
        if apply_generate_event(&mut snapshots, &ev) {
            finished_gens += 1;
        }
        on_event(ev);
        if finished_gens >= n {
            while let Ok(ev) = rx.try_recv() {
                apply_generate_event(&mut snapshots, &ev);
                on_event(ev);
            }
            break;
        }
    }
    for h in gen_handles {
        let _ = h.await;
    }

    // 全部生成完成 → 一次汇总横评（仅成功正文；包内下标 0..K-1 映射 gen index）
    let pack: Vec<(usize, String)> = snapshots
        .iter()
        .filter(|s| s.error.is_none() && !s.text.trim().is_empty())
        .map(|s| (s.index, s.text.clone()))
        .collect();

    let mut ranking: Vec<usize> = Vec::new();

    if pack.is_empty() {
        on_event(CompareEvent::AuditDone {
            best_index: None,
            ranking: vec![],
            verdict: String::new(),
            candidates: vec![],
            error: Some("没有可审计的成功正文".into()),
        });
    } else {
        on_event(CompareEvent::AuditStarted {});
        let pack_refs: Vec<(usize, &str)> = pack.iter().map(|(i, t)| (*i, t.as_str())).collect();
        let user = build_batch_audit_user(&input.prompt, &pack_refs);
        let messages = vec![
            ChatMessage::system(input.audit_system.clone()),
            ChatMessage::user(user),
        ];
        let mut req = LlmRequest::simple(messages, input.auditor.model.clone(), false);
        req.temperature = input.auditor.temperature.or(Some(0.2));
        req.extra_body = input.auditor.extra_body.clone();

        let audit_result = match input.auditor.provider.complete(&req).await {
            Ok(r) => parse_batch_audit(&r.content, pack.len()),
            Err(e) => Err(e.to_string()),
        };

        match audit_result {
            Ok(batch) => {
                // 包内下标 → 真实 generator index
                let map_gen = |pack_i: usize| pack.get(pack_i).map(|(g, _)| *g);
                let best_gen = map_gen(batch.best_index);
                let mut mapped_ranking: Vec<usize> =
                    batch.ranking.iter().filter_map(|pi| map_gen(*pi)).collect();
                // 失败候选垫底
                for s in &snapshots {
                    if !mapped_ranking.contains(&s.index) {
                        mapped_ranking.push(s.index);
                    }
                }
                ranking = mapped_ranking.clone();

                let mut mapped_cands = Vec::new();
                for c in &batch.candidates {
                    if let Some(gen_i) = map_gen(c.index) {
                        if let Some(snap) = snapshots.get_mut(gen_i) {
                            snap.score = Some(c.score.clone());
                            snap.audit_error = None;
                        }
                        mapped_cands.push(BatchAuditCandidate {
                            index: gen_i,
                            score: c.score.clone(),
                        });
                    }
                }

                on_event(CompareEvent::AuditDone {
                    best_index: best_gen,
                    ranking: mapped_ranking,
                    verdict: batch.verdict,
                    candidates: mapped_cands,
                    error: None,
                });
            }
            Err(e) => {
                for s in &mut snapshots {
                    if s.error.is_none() && !s.text.trim().is_empty() {
                        s.audit_error = Some(e.clone());
                    }
                }
                on_event(CompareEvent::AuditDone {
                    best_index: None,
                    ranking: vec![],
                    verdict: String::new(),
                    candidates: vec![],
                    error: Some(e),
                });
            }
        }
    }

    if ranking.is_empty() {
        ranking = snapshots.iter().map(|s| s.index).collect();
    }
    on_event(CompareEvent::RunDone {
        ranking: ranking.clone(),
    });

    Ok(snapshots)
}

/// 默认生成 system（模板缺失时回退）。
pub fn fallback_generate_system() -> &'static str {
    "你是小说正文写作者。请严格按用户提示词写一段叙事正文，只输出正文，不要解释、不要标题元数据。"
}

/// 默认汇总审计 system（模板缺失时回退）。
pub fn fallback_audit_system() -> &'static str {
    r#"你是模型横评审计官。请在全部候选正文都已给出后做一次横向汇总比较，并选出最好的一篇。
不要猜测或提及具体模型厂商名；只评文本质量。候选以「候选1/候选2」编号，JSON index 从 0 起。

评分维度（各 1–10）：语言质感、叙事节奏、画面构建、人物与对白、读者代入感、抗AI味。

只输出合法 JSON：
{
  "best_index": 0,
  "ranking": [0, 1],
  "verdict": "为何选该稿 2-4 句",
  "candidates": [
    {
      "index": 0,
      "overall": 8,
      "scores": {
        "语言质感": 8,
        "叙事节奏": 7,
        "画面构建": 8,
        "人物与对白": 7,
        "读者代入感": 8,
        "抗AI味": 7
      },
      "strengths": ["优点"],
      "weaknesses": ["不足"],
      "comment": "该候选短评"
    }
  ]
}"#
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StubProvider;

    #[tokio::test]
    async fn compare_two_stubs_batch_audit() {
        let gen_a = CompareGenerator {
            profile_name: "a".into(),
            model: "stub-a".into(),
            temperature: None,
            extra_body: None,
            provider: Arc::new(StubProvider::new()),
        };
        let gen_b = CompareGenerator {
            profile_name: "b".into(),
            model: "stub-b".into(),
            temperature: None,
            extra_body: None,
            provider: Arc::new(StubProvider::new()),
        };
        let auditor = CompareAuditor {
            profile_name: "judge".into(),
            model: "stub-judge".into(),
            temperature: Some(0.1),
            extra_body: None,
            provider: Arc::new(StubProvider::new()),
        };
        let input = CompareInput {
            prompt: "写一段夜色开场".into(),
            system: fallback_generate_system().into(),
            audit_system: fallback_audit_system().into(),
            generators: vec![gen_a, gen_b],
            auditor,
            engine: None,
        };
        let mut events = Vec::new();
        let snaps = run_compare(input, |e| events.push(e)).await.expect("run");
        assert_eq!(snaps.len(), 2);
        assert!(snaps.iter().all(|s| s.done && s.error.is_none()));
        assert!(snaps.iter().all(|s| s.score.is_some()));

        let audit_starts = events
            .iter()
            .filter(|e| matches!(e, CompareEvent::AuditStarted {}))
            .count();
        assert_eq!(audit_starts, 1, "应只汇总审计一次");

        let best = events.iter().find_map(|e| match e {
            CompareEvent::AuditDone {
                best_index,
                error: None,
                ..
            } => *best_index,
            _ => None,
        });
        assert!(best.is_some(), "应有 best_index");
        assert!(events
            .iter()
            .any(|e| matches!(e, CompareEvent::RunDone { .. })));
    }

    struct FakeToolEngine;

    #[async_trait]
    impl CompareCandidateEngine for FakeToolEngine {
        async fn generate(&self, ctx: CompareGenerateCtx) -> Result<String, String> {
            let _ = ctx.events.send(CompareEvent::CandidateTool {
                index: ctx.index,
                summary: format!("调用了 db_query · index={}", ctx.index),
            });
            let _ = ctx.events.send(CompareEvent::CandidateDelta {
                index: ctx.index,
                text: "中间稿".into(),
            });
            Ok(format!("定稿{}", ctx.index))
        }
    }

    #[tokio::test]
    async fn compare_engine_records_tool_summaries_and_final_text() {
        let stub = || CompareGenerator {
            profile_name: "a".into(),
            model: "stub".into(),
            temperature: None,
            extra_body: None,
            provider: Arc::new(StubProvider::new()),
        };
        let mut gen_b = stub();
        gen_b.profile_name = "b".into();
        let auditor = CompareAuditor {
            profile_name: "judge".into(),
            model: "stub-judge".into(),
            temperature: Some(0.1),
            extra_body: None,
            provider: Arc::new(StubProvider::new()),
        };
        let input = CompareInput {
            prompt: "写一段夜色开场".into(),
            system: fallback_generate_system().into(),
            audit_system: fallback_audit_system().into(),
            generators: vec![stub(), gen_b],
            auditor,
            engine: Some(Arc::new(FakeToolEngine)),
        };
        let snaps = run_compare(input, |_| {}).await.expect("run");
        assert_eq!(snaps.len(), 2);
        assert_eq!(snaps[0].text, "定稿0");
        assert_eq!(snaps[1].text, "定稿1");
        assert_eq!(
            snaps[0].tool_summaries,
            vec!["调用了 db_query · index=0".to_string()]
        );
        assert_eq!(
            snaps[1].tool_summaries,
            vec!["调用了 db_query · index=1".to_string()]
        );
    }

    #[test]
    fn parse_batch_from_fenced() {
        let raw = r#"```json
{"best_index":1,"ranking":[1,0],"verdict":"乙更好","candidates":[
  {"index":0,"overall":6,"scores":{},"strengths":[],"weaknesses":[],"comment":"甲"},
  {"index":1,"overall":8,"scores":{"语言质感":8},"strengths":[],"weaknesses":[],"comment":"乙"}
]}
```"#;
        let b = parse_batch_audit(raw, 2).unwrap();
        assert_eq!(b.best_index, 1);
        assert_eq!(b.ranking[0], 1);
        assert_eq!(b.candidates.len(), 2);
    }

    #[test]
    fn parse_score_from_fenced() {
        let raw = "```json\n{\"overall\":8,\"scores\":{\"语言质感\":8},\"strengths\":[],\"weaknesses\":[],\"comment\":\"好\"}\n```";
        let s = parse_compare_score(raw).unwrap();
        assert_eq!(s.overall, 8.0);
    }
}
