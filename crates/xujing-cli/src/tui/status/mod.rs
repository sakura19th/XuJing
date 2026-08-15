//! 状态栏与 slash 命令：handle_slash、状态刷新、resume/rewind。
use super::*;

mod slash_session;
mod slash_agent;
mod slash_goal_model;
mod slash_extract_gc;
mod slash_style_sample;
mod refresh;

pub(crate) use slash_session::*;
pub(crate) use slash_agent::*;
pub(crate) use slash_goal_model::*;
pub(crate) use slash_extract_gc::*;
pub(crate) use slash_style_sample::*;
pub(crate) use refresh::*;

pub(crate) async fn handle_slash(
    message: &str,
    lines: &mut Vec<ChatLine>,
    params: &mut RunParams,
    turn: &mut u32,
    ui_mode: &mut UiMode,
    follow_bottom: &mut bool,
    gen_tx: &mpsc::UnboundedSender<GenMsg>,
) {
    if handle_slash_session(message, lines, params, turn, ui_mode, follow_bottom, gen_tx).await {
        return;
    }
    if handle_slash_agent(message, lines, params, turn, ui_mode, follow_bottom, gen_tx).await {
        return;
    }
    if handle_slash_goal_model(message, lines, params, turn, ui_mode, follow_bottom, gen_tx).await {
        return;
    }
    if handle_slash_extract_gc(message, lines, params, turn, ui_mode, follow_bottom, gen_tx).await {
        return;
    }
    if handle_slash_style_sample(message, lines, params, ui_mode).await {
        return;
    }
    lines.push(sys(message.to_string()));
}
