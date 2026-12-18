//! Top-level GUI page router dispatching all screens + floating overlays.

pub(crate) mod gaming;
mod hardware;
mod monitor;
mod overview;
mod processes;
pub(crate) mod robux;
mod tools;
mod tuning;

use super::canvas::{UiCanvas, UiRect};
use super::chrome::{render_header, render_mini_hud, render_sidebar, render_toast, HEADER_H, SIDEBAR_W};
use super::palette::render_command_palette;
use super::state::{AppUiState, Page, RenderCtx};

pub fn render_app(c: &mut UiCanvas<'_>, state: &mut AppUiState, ctx: &RenderCtx<'_>) {
    state.proc_row_rects.clear();

    if state.mini_hud {
        render_mini_hud(c, ctx);
        return;
    }

    render_sidebar(c, state, ctx);
    render_header(c, state, ctx);

    let pad = if ctx.cfg.compact_density { 12.0 } else { 18.0 };
    let content = UiRect::new(
        SIDEBAR_W + pad,
        HEADER_H + if ctx.cfg.compact_density { 10.0 } else { 14.0 },
        (c.width() - SIDEBAR_W - pad * 2.0).max(400.0),
        (c.height() - HEADER_H - pad * 1.5).max(300.0),
    );

    match state.page {
        Page::Overview => overview::render(c, content, state, ctx),
        Page::Monitor => monitor::render(c, content, state, ctx),
        Page::Cpu => hardware::render_cpu(c, content, ctx),
        Page::Gpu => hardware::render_gpu(c, content, ctx),
        Page::Memory => hardware::render_memory(c, content, ctx),
        Page::Storage => hardware::render_storage(c, content, ctx),
        Page::Processes => processes::render(c, content, state, ctx),
        Page::Robux => robux::render(c, content, &state.robux, ctx),
        Page::Gaming => gaming::render(c, content, state, ctx),
        Page::Performance => tuning::render_performance(c, content, state, ctx),
        Page::System => tuning::render_system(c, content, state, ctx),
        Page::Benchmarks => tools::render_benchmarks(c, content, state, ctx),
        Page::Diagnostics => tools::render_diagnostics(c, content, state, ctx),
        Page::Settings => tools::render_settings(c, content, state, ctx),
    }

    if let Some(menu) = state.proc_ctx_menu.clone() {
        processes::render_context_menu(c, &menu, ctx);
    }

    if state.palette_open {
        render_command_palette(c, state, ctx.cfg, ctx.integ);
    }

    if let Some(ref msg) = state.status_toast {
        render_toast(c, msg);
    }
}
