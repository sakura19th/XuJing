//! Narrative Agent：Tool Loop（可选）→ 阶段1流式叙事 + 阶段2状态提取 → pending。

use crate::{tool::ToolRegistry, tool_loop::run_tool_loop, AgentConfig, ToolCallSummary};
use futures::StreamExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use xujing_context::{AssembleRequest, AssembledContext, ContextAssembler};
use xujing_core::PendingWriteback;
use xujing_llm::{is_benign_stream_eof_msg, ChatMessage, LlmProvider, LlmRequest, Role};
mod types;
pub use types::*;
mod prompt;
mod turn;
pub use prompt::*;
mod extract_legacy;
use extract_legacy::*;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::{StubCraftLookup, StubDbQuery, StubDbWrite};
    use xujing_context::StubAssembler;
    use xujing_llm::StubProvider;

    #[test]
    fn system_prompt_uses_template_or_fallback() {
        let ctx = AssembledContext {
            system_prompt: String::new(),
            scene_description: "酒馆".into(),
            characters_block: "艾伦".into(),
            events_block: "无".into(),
            crafts_block: "技法A".into(),
            lore_block: "规则".into(),
            worldbuild_block: "in_progress".into(),
            project_instructions: "硬约束".into(),
            ..Default::default()
        };
        let cfg = AgentConfig::default();
        let prompt = build_system_prompt(&ctx, &cfg, None);
        assert!(prompt.contains("酒馆") || prompt.contains("硬约束"));
        assert!(prompt.contains("艾伦") || prompt.contains("技法"));
        assert!(
            prompt.contains("工具调用") && prompt.contains("db_query"),
            "system prompt must include tool-calling guidance"
        );
    }

    #[test]
    fn tools_guidance_lists_agent_tools_only() {
        let mut cfg = AgentConfig::default();
        cfg.tools = vec!["db_query".into(), "outline_progress".into()];
        let g = tools_guidance_block(&cfg);
        assert!(g.contains("db_query"));
        assert!(g.contains("outline_progress"));
        assert!(!g.contains("craft_lookup"));
        assert!(!g.contains("db_write"));
    }

    #[test]
    fn tools_guidance_follows_effective_tools_list() {
        let mut with_gc = AgentConfig::default();
        with_gc.tools = vec![
            "db_query".into(),
            "global_crafts_list".into(),
            "global_crafts_get".into(),
        ];
        let g = tools_guidance_block(&with_gc);
        assert!(g.contains("global_crafts_list"));
        assert!(g.contains("只 list 本线程工作方式点名的 domain"));

        let mut no_gc = with_gc.clone();
        no_gc.tools = vec!["db_query".into(), "reference_read".into()];
        let g2 = tools_guidance_block(&no_gc);
        assert!(!g2.contains("global_crafts_list"));
        assert!(g2.contains("reference_read") || g2.contains("db_query"));
    }

    #[test]
    fn drive_system_hides_forced_crafts_when_tools_disabled() {
        let ctx = AssembledContext {
            system_prompt: String::new(),
            writing_block: "第1章".into(),
            current_chapter_block: "章纲".into(),
            crafts_block: "".into(),
            style_reference_block: "范文".into(),
            project_instructions: "".into(),
            ..Default::default()
        };
        let mut cfg = AgentConfig::default();
        cfg.agent_id = "drive".into();
        cfg.system_prompt_template = "drive_system.jinja".into();
        cfg.role_definition = "drive".into();
        // 模拟正文/改稿轮：有效 tool 无 global_crafts_*
        cfg.tools = vec!["db_query".into(), "reference_read".into()];
        let prompt = build_system_prompt(&ctx, &cfg, None);
        assert!(
            prompt.contains("本轮未开放技法 tool") || prompt.contains("未开放技法"),
            "drive system without global_crafts_list must say crafts tools are closed"
        );
        assert!(
            !prompt.contains("技法选型仅在细纲生成轮"),
            "must not show forced list/get selection when crafts tools disabled"
        );

        cfg.tools = vec![
            "db_query".into(),
            "global_crafts_list".into(),
            "global_crafts_get".into(),
            "reference_read".into(),
            "writing_progress".into(),
            "craft_lookup".into(),
        ];
        let prompt_gen = build_system_prompt(&ctx, &cfg, None);
        assert!(
            prompt_gen.contains("技法选型仅在细纲生成轮"),
            "GenBeats effective tools must keep forced crafts selection"
        );
        assert!(!prompt_gen.contains("本轮未开放技法 tool"));
    }

    #[test]
    fn worldbuild_system_has_write_block_format_and_confirm_turn_rules() {
        let ctx = AssembledContext {
            system_prompt: String::new(),
            scene_description: "酒馆".into(),
            characters_block: "艾伦".into(),
            events_block: "无".into(),
            crafts_block: "".into(),
            lore_block: "规则".into(),
            worldbuild_block: "in_progress".into(),
            project_instructions: "".into(),
            ..Default::default()
        };
        let mut cfg = AgentConfig::default();
        cfg.agent_id = "worldbuild".into();
        cfg.system_prompt_template = "worldbuild_system.jinja".into();
        cfg.tools = vec!["db_query".into(), "worldbuild_progress".into()];
        let prompt = build_system_prompt(&ctx, &cfg, None);
        assert!(prompt.contains("【本轮拟写入】"));
        assert!(prompt.contains("【拟写入结束】"));
        assert!(
            prompt.contains("禁止同轮") || prompt.contains("下一维必须"),
            "system prompt should forbid advancing next dimension in confirm turn"
        );
        assert!(
            prompt.contains("本轮已写入") && prompt.contains("禁止"),
            "system prompt should forbid 【本轮已写入】 wording"
        );
        assert!(
            prompt.contains("worldbuild_progress") && prompt.contains("tool calling"),
            "worldbuild system prompt must teach tool calling"
        );
    }

    #[test]
    fn body_system_includes_simple_anti_ai_self_check() {
        let ctx = AssembledContext {
            system_prompt: String::new(),
            writing_block: "第1章".into(),
            current_chapter_block: "章纲".into(),
            prev_chapters_block: "上章".into(),
            world_delta_block: "状态".into(),
            lore_block: "设定".into(),
            outline_block: "大纲".into(),
            crafts_block: "技法".into(),
            project_instructions: "".into(),
            ..Default::default()
        };
        let mut cfg = AgentConfig::default();
        cfg.agent_id = "body".into();
        cfg.system_prompt_template = "body_system.jinja".into();
        cfg.tools = vec!["db_query".into(), "body_audit".into()];
        let prompt = build_system_prompt(&ctx, &cfg, None);
        assert!(
            prompt.contains("简易抗AI") || prompt.contains("仿佛"),
            "body system must inject simple anti-AI self check"
        );
        assert!(
            prompt.contains("style_reference") || prompt.contains("文风参考"),
            "body system must keep style_reference as highest priority"
        );
        assert!(
            prompt.contains("【技法】") && prompt.contains("技法自检"),
            "body system must require craft self-check block"
        );
        assert!(
            prompt.contains("全知") || prompt.contains("信息边界"),
            "body system must require epistemic self-check"
        );
        assert!(
            prompt.contains("先否后肯") || prompt.contains("比喻"),
            "body system simple self-check should mention anti-AI points"
        );
        assert!(
            prompt.contains("【修改】") && prompt.contains("定点回改"),
            "body system must document B4 revise format"
        );
    }

    #[test]
    fn body_near_nudge_revise_after_audit() {
        let hist = vec![
            ChatMessage::user("写正文"),
            ChatMessage::assistant("【审计】第1章审计\n【AI味定点】1.…\n【审计结束】"),
        ];
        let revise = body_near_nudge("body", &hist, "按定点改").expect("nudge");
        assert!(revise.contains("定点回改") || revise.contains("【修改】"));
        let fresh = body_near_nudge("body", &[], "写第1章").expect("nudge");
        assert!(fresh.contains("本轮写作提示") || fresh.contains("style_reference"));
        let after_confirm = body_near_nudge("body", &hist, "通过").expect("nudge");
        assert!(
            after_confirm.contains("本轮写作提示") || after_confirm.contains("body_audit"),
            "body non-revise nudge should point to audit gatekeeping"
        );
        assert!(body_near_nudge("outline", &hist, "改").is_none());
    }

    #[test]
    fn body_turn_messages_inject_iron_nudge_after_history() {
        let history = vec![
            ChatMessage::user("写第1章"),
            ChatMessage::assistant("好的，先出写作卡"),
        ];
        let nudge = xujing_templates::render_deai_iron_nudge(None);
        assert!(nudge.contains("本轮写作铁律"));
        let msgs = build_turn_messages(
            "SYSTEM_FULL",
            &history,
            "确认，写正文",
            Some(nudge.as_str()),
        );
        // system + 2 history + iron + user
        assert_eq!(
            msgs.len(),
            5,
            "roles={:?}",
            msgs.iter()
                .map(|m| format!("{:?}", m.role))
                .collect::<Vec<_>>()
        );
        assert!(matches!(msgs[0].role, Role::System));
        assert_eq!(msgs[0].content, "SYSTEM_FULL");
        assert!(matches!(msgs[1].role, Role::User));
        assert!(matches!(msgs[2].role, Role::Assistant));
        assert!(matches!(msgs[3].role, Role::System));
        assert!(msgs[3].content.contains("本轮写作铁律"));
        assert!(matches!(msgs[4].role, Role::User));
        assert_eq!(msgs[4].content, "确认，写正文");
        // 空 nudge 不插入：system + 2 history + user
        let plain = build_turn_messages("S", &history, "hi", Some("   "));
        assert_eq!(
            plain.len(),
            4,
            "roles={:?}",
            plain
                .iter()
                .map(|m| format!("{:?}", m.role))
                .collect::<Vec<_>>()
        );
        assert!(matches!(plain.last().unwrap().role, Role::User));
        let none_nudge = build_turn_messages("S", &[], "only", None);
        assert_eq!(none_nudge.len(), 2);
    }

    #[test]
    fn worldbuild_extract_includes_user_and_full_content_rule() {
        let recent = "用户：定这个力量体系\n\n助手：灵阶分九层……硬限制……";
        let narrative = "【本轮拟写入】\nentity: lore_entry\nentry_type: power_system\ntitle: 灵阶\ncontent:\n灵阶分九层\n【拟写入结束】";
        let prompt = render_worldbuild_extract("确认写入力量体系", narrative, recent);
        assert!(prompt.contains("确认写入力量体系"));
        assert!(prompt.contains("【本轮拟写入】"));
        assert!(prompt.contains("【拟写入结束】"));
        assert!(prompt.contains("灵阶分九层"));
        assert!(
            prompt.contains("详实") || prompt.contains("完整") || prompt.contains("禁止"),
            "extract prompt should demand full content"
        );
        assert!(
            prompt.contains("白名单") || prompt.contains("仅供补全") || prompt.contains("块外"),
            "extract prompt should explain allowlist vs recent dialogue"
        );
    }

    #[test]
    fn worldbuild_extract_locks_to_write_block_only() {
        let prompt = render_worldbuild_extract(
            "可以",
            "【本轮拟写入】\nentity: lore_entry\nentry_type: geography\ntitle: 大陆\ncontent:\n西岸港城\n【拟写入结束】\n接下来讨论冲突种子……",
            "助手：势力盟敌制衡……",
        );
        assert!(prompt.contains("【拟写入结束】"));
        assert!(
            prompt.contains("块外") || prompt.contains("一律忽略"),
            "extract must ignore text outside write block"
        );
        assert!(
            (prompt.contains("近期对话") && prompt.contains("禁止"))
                || prompt.contains("无完整起止")
                || prompt.contains("白名单"),
            "extract must lock to write block only (no recent-dialogue backfill)"
        );
    }

    #[test]
    fn format_recent_dialogue_takes_tail_and_keeps_full_text() {
        let long = "甲".repeat(200);
        let history = vec![
            ChatMessage::system("应跳过"),
            ChatMessage::user("u0"),
            ChatMessage::assistant("a0"),
            ChatMessage::user("u1"),
            ChatMessage::assistant(long.clone()),
            ChatMessage::user("u2"),
            ChatMessage::assistant("a2"),
        ];
        let s = format_recent_dialogue(&history, 4);
        assert!(!s.contains("应跳过"));
        assert!(!s.contains("u0"));
        assert!(!s.contains("a0"));
        assert!(s.contains("用户：u1"));
        assert!(s.contains(&format!("助手：{long}")));
        assert!(s.contains("用户：u2"));
        assert!(s.contains("助手：a2"));
        // 不按字数截断：长消息全文保留
        assert_eq!(s.matches('甲').count(), 200);
    }

    #[test]
    fn format_recent_dialogue_empty_when_no_msgs() {
        assert!(format_recent_dialogue(&[], 8).is_empty());
        let only_sys = vec![ChatMessage::system("x")];
        assert!(format_recent_dialogue(&only_sys, 8).is_empty());
    }

    #[tokio::test]
    async fn narrative_turn_two_phase() {
        let agent = NarrativeAgent::new(AgentConfig::default());
        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(StubDbQuery));
        tools.register(Arc::new(StubDbWrite));
        tools.register(Arc::new(StubCraftLookup));

        let mut chunks = 0usize;
        let mut phases = Vec::new();
        let result = agent
            .run_turn(
                "请查库里的总纲后再写一段",
                &[],
                AssembleRequest {
                    project_instructions: "测试指令".into(),
                    project_id: "p1".into(),
                    window_tokens: 128_000,
                    budget_ratio: 0.55,
                    prev_chapters: 10,
                    inject_full_world_delta: true,
                    agent_id: "narrative".into(),
                    chapter_no: None,
                    outline_near: false,
                },
                Arc::new(StubAssembler),
                Arc::new(StubProvider::new()),
                &tools,
                8,
                None,
                |_| {
                    chunks += 1;
                },
                |p| phases.push(p),
                |_| {},
                |_| async { None },
                |_| async {
                    crate::tool::CollabToolResult {
                        summary: "协作未启用".into(),
                    }
                },
                true,
                None,
                None,
            )
            .await
            .expect("turn");

        assert!(!result.narrative.is_empty());
        assert!(!result.cancelled);
        assert!(chunks > 0);
        assert!(!result.pending.committed);
        assert!(!result.tool_summaries.is_empty());
        assert!(result
            .tool_summaries
            .iter()
            .all(|s| !s.text.contains("SELECT")));
        assert!(phases.contains(&TurnPhase::ToolCalling));
        assert!(phases.contains(&TurnPhase::Streaming));
        assert!(phases.contains(&TurnPhase::Extracting));
    }

    #[tokio::test]
    async fn narrative_turn_with_history() {
        let agent = NarrativeAgent::new(AgentConfig::default());
        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(StubDbQuery));
        tools.register(Arc::new(StubDbWrite));

        let history = vec![
            ChatMessage::user("上一句"),
            ChatMessage::assistant("上一答"),
        ];
        let result = agent
            .run_turn(
                "下一句",
                &history,
                AssembleRequest {
                    project_instructions: String::new(),
                    project_id: "p1".into(),
                    window_tokens: 128_000,
                    budget_ratio: 0.55,
                    prev_chapters: 10,
                    inject_full_world_delta: true,
                    agent_id: "narrative".into(),
                    chapter_no: None,
                    outline_near: false,
                },
                Arc::new(StubAssembler),
                Arc::new(StubProvider::new()),
                &tools,
                8,
                None,
                |_| {},
                |_| {},
                |_| {},
                |_| async { None },
                |_| async {
                    crate::tool::CollabToolResult {
                        summary: "协作未启用".into(),
                    }
                },
                true,
                None,
                None,
            )
            .await
            .expect("turn");
        assert!(!result.narrative.is_empty());
        assert!(result.prompt_tokens_est > 0);
    }

    /// 进入 Extracting 时置 cancel → 不调用 phase2 complete，cancelled=true。
    #[tokio::test]
    async fn cancel_before_phase2_skips_extract() {
        use async_trait::async_trait;
        use std::sync::atomic::AtomicUsize;
        use xujing_llm::{LlmCompleteResult, LlmError, LlmRequest, LlmStream};

        struct CountingProvider {
            complete_calls: AtomicUsize,
            inner: StubProvider,
        }

        #[async_trait]
        impl LlmProvider for CountingProvider {
            fn name(&self) -> &str {
                "counting"
            }
            async fn complete(&self, request: &LlmRequest) -> Result<LlmCompleteResult, LlmError> {
                self.complete_calls.fetch_add(1, Ordering::SeqCst);
                self.inner.complete(request).await
            }
            async fn stream(&self, request: &LlmRequest) -> Result<LlmStream, LlmError> {
                self.inner.stream(request).await
            }
        }

        let provider = Arc::new(CountingProvider {
            complete_calls: AtomicUsize::new(0),
            inner: StubProvider::new(),
        });
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_flag = cancel.clone();
        let mut cfg = AgentConfig::default();
        cfg.tools.clear(); // 跳过 Tool Loop，直接 stream
        let agent = NarrativeAgent::new(cfg);
        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(StubDbQuery));
        tools.register(Arc::new(StubDbWrite));

        let result = agent
            .run_turn(
                "测试取消提取",
                &[],
                AssembleRequest {
                    project_instructions: String::new(),
                    project_id: "p1".into(),
                    window_tokens: 128_000,
                    budget_ratio: 0.55,
                    prev_chapters: 10,
                    inject_full_world_delta: true,
                    agent_id: "narrative".into(),
                    chapter_no: None,
                    outline_near: false,
                },
                Arc::new(StubAssembler),
                provider.clone(),
                &tools,
                8,
                Some(cancel),
                |_| {},
                |phase| {
                    if phase == TurnPhase::Extracting {
                        cancel_flag.store(true, Ordering::SeqCst);
                    }
                },
                |_| {},
                |_| async { None },
                |_| async {
                    crate::tool::CollabToolResult {
                        summary: "协作未启用".into(),
                    }
                },
                true,
                None,
                None,
            )
            .await
            .expect("turn");

        assert!(result.cancelled);
        assert!(!result.narrative.is_empty());
        assert!(result.pending.state_changes.changes.is_empty());
        assert_eq!(provider.complete_calls.load(Ordering::SeqCst), 0);
    }

    /// sampling_override 覆盖本轮 model，不改 AgentConfig 常驻值。
    #[tokio::test]
    async fn sampling_override_uses_model_without_mutating_config() {
        use async_trait::async_trait;
        use std::sync::Mutex;
        use xujing_llm::{LlmCompleteResult, LlmError, LlmRequest, LlmStream};

        struct CaptureModelProvider {
            last_model: Mutex<String>,
            inner: StubProvider,
        }

        #[async_trait]
        impl LlmProvider for CaptureModelProvider {
            fn name(&self) -> &str {
                "capture"
            }
            async fn complete(&self, request: &LlmRequest) -> Result<LlmCompleteResult, LlmError> {
                *self.last_model.lock().unwrap() = request.model.clone();
                self.inner.complete(request).await
            }
            async fn stream(&self, request: &LlmRequest) -> Result<LlmStream, LlmError> {
                *self.last_model.lock().unwrap() = request.model.clone();
                self.inner.stream(request).await
            }
        }

        let provider = Arc::new(CaptureModelProvider {
            last_model: Mutex::new(String::new()),
            inner: StubProvider::new(),
        });
        let mut cfg = AgentConfig::default();
        cfg.model = "agent-default-model".into();
        cfg.tools.clear();
        let agent = NarrativeAgent::new(cfg);
        let tools = ToolRegistry::new();
        let ov = TurnSampling {
            model: "drive-prose-model".into(),
            temperature: Some(0.2),
            extra_body: None,
        };
        let _ = agent
            .run_turn(
                "写一段",
                &[],
                AssembleRequest {
                    project_instructions: String::new(),
                    project_id: "p1".into(),
                    window_tokens: 128_000,
                    budget_ratio: 0.55,
                    prev_chapters: 10,
                    inject_full_world_delta: true,
                    agent_id: "drive".into(),
                    chapter_no: None,
                    outline_near: false,
                },
                Arc::new(StubAssembler),
                provider.clone(),
                &tools,
                8,
                None,
                |_| {},
                |_| {},
                |_| {},
                |_| async { None },
                |_| async {
                    crate::tool::CollabToolResult {
                        summary: "协作未启用".into(),
                    }
                },
                true,
                Some(&[]),
                Some(&ov),
            )
            .await
            .expect("turn");
        assert_eq!(
            provider.last_model.lock().unwrap().as_str(),
            "drive-prose-model"
        );
        assert_eq!(agent.config().model, "agent-default-model");
    }
}
