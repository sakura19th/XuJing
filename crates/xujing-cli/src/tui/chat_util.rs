//! TUI 辅助（从 mod 拆出）。
use super::*;

pub(crate) fn open_or_refresh_popup(input: &mut InputState, params: &RunParams) {
    let resume_sessions: Vec<(String, String, u32)> = params
        .session_store
        .list()
        .unwrap_or_default()
        .into_iter()
        .map(|m| (m.id, m.last_user_preview, m.turn_count))
        .collect();
    let Some(suggest) = complete::suggest(
        &input.text,
        input.cursor,
        &params.commands,
        &params.llm_profiles,
        &params.conn,
        &params.project_id,
        &resume_sessions,
        &params.project_root,
        &params.extractor_dir,
    ) else {
        input.popup = None;
        return;
    };
    input.popup = CompletionPopup::from_suggest(suggest);
}

pub(crate) fn event_to_line(ev: &TranscriptEvent) -> ChatLine {
    match ev.kind {
        TranscriptKind::User => user_line(&ev.text),
        TranscriptKind::AssistantNarrative => ChatLine::new(LineKind::Narrative, ev.text.clone()),
        TranscriptKind::ToolSummary => ChatLine::new(LineKind::Tool, ev.text.clone()),
        _ => sys(ev.text.clone()),
    }
}

pub(crate) fn sys(t: impl Into<String>) -> ChatLine {
    ChatLine::new(LineKind::System, t.into())
}
pub(crate) fn err(t: impl Into<String>) -> ChatLine {
    ChatLine::new(LineKind::Error, t.into())
}
pub(crate) fn user_line(t: &str) -> ChatLine {
    ChatLine::new(LineKind::User, t.to_string())
}

