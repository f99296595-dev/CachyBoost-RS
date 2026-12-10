//! Processes page: live `/proc` table, search, grouping, pause, detail inspector & context menu.

use crate::processes::{aggregate_by_app, ProcEntry};
use crate::sysfs::fmt_bytes;
use crate::theme::Rgba;

use crate::gui::actions::Action;
use crate::gui::canvas::{ButtonStyle, UiCanvas, UiRect};
use crate::gui::state::{AppUiState, ProcContextMenu, ProcSortCol, RenderCtx};

pub fn render(c: &mut UiCanvas<'_>, area: UiRect, state: &mut AppUiState, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let cfg = ctx.cfg;

    // Toolbar card
    let tb = UiRect::new(area.x, area.y, area.w, 46.0);
    c.draw_card(tb, false);

    let sr = UiRect::new(tb.x + 10.0, tb.y + 8.0, 250.0, 30.0);
    c.fill_rounded_rect(sr, c.btn_radius(), p.bg_elevated);
    c.stroke_rounded_rect(
        sr,
        c.btn_radius(),
        if state.search_focused { p.accent_primary } else { p.border },
        if state.search_focused { 1.5 } else { 1.0 },
    );

    let placeholder = ctx.tr("Search process... (click & type)", "Поиск процесса... (клик и ввод)");
    let (search_disp, search_col) = if state.search_focused {
        (format!("{}|", state.search_query), p.text_primary)
    } else if state.search_query.is_empty() {
        (placeholder.to_string(), p.text_muted)
    } else {
        (state.search_query.clone(), p.text_primary)
    };
    c.draw_text_clipped(&search_disp, (sr.x + 10.0, sr.y + 8.0), 12.0, false, search_col, sr.w - 30.0);
    c.register_hit(sr, Action::FocusSearch);

    if !state.search_query.is_empty() {
        let clr = UiRect::new(sr.x + sr.w - 24.0, sr.y + 4.0, 20.0, 22.0);
        c.draw_text("x", clr.x + 5.0, clr.y + 3.0, 13.0, true, p.text_muted);
        c.register_hit(clr, Action::ClearSearch);
    }

    c.draw_button(
        UiRect::new(sr.x + sr.w + 10.0, tb.y + 8.0, 136.0, 30.0),
        ctx.tr("Group by App", "Группировать"),
        ButtonStyle::toggle(cfg.group_processes),
        Some(Action::ToggleGroupProcs),
    );
    let pause_lbl = if state.proc_paused {
        ctx.tr("Paused", "На паузе")
    } else {
        ctx.tr("Pause (Space)", "Пауза (Space)")
    };
    c.draw_button(
        UiRect::new(sr.x + sr.w + 154.0, tb.y + 8.0, 118.0, 30.0),
        pause_lbl,
        ButtonStyle::toggle(state.proc_paused),
        Some(Action::TogglePauseProcs),
    );

    let can_act = !cfg.safe_mode && state.selected_pid.is_some();
    let bx = tb.x + tb.w - 10.0;
    c.draw_button(
        UiRect::new(bx - 88.0, tb.y + 8.0, 88.0, 30.0),
        if cfg!(windows) { "Force Kill" } else { "SIGKILL" },
        ButtonStyle::normal_if(can_act),
        Some(Action::ProcKill),
    );
    c.draw_button(
        UiRect::new(bx - 184.0, tb.y + 8.0, 90.0, 30.0),
        if cfg!(windows) { "End Task" } else { "SIGTERM" },
        ButtonStyle::normal_if(can_act),
        Some(Action::ProcTerm),
    );
    c.draw_button(
        UiRect::new(bx - 274.0, tb.y + 8.0, 84.0, 30.0),
        if cfg!(windows) { "Low Prio" } else { "nice +5" },
        ButtonStyle::normal_if(can_act),
        Some(Action::ProcRenice),
    );

    // Filter + sort process rows
    let base = if cfg.group_processes {
        aggregate_by_app(ctx.procs)
    } else {
        ctx.procs.to_vec()
    };
    let q = state.search_query.to_lowercase();
    let mut rows: Vec<ProcEntry> = if q.is_empty() {
        base
    } else {
        base.into_iter()
            .filter(|e| {
                e.name.to_lowercase().contains(&q)
                    || e.pid.to_string().contains(&q)
                    || e.user.to_lowercase().contains(&q)
            })
            .collect()
    };

    rows.sort_by(|a, b| {
        let ord = match state.proc_sort_col {
            ProcSortCol::Cpu => a.cpu_pct.total_cmp(&b.cpu_pct).then_with(|| a.rss_bytes.cmp(&b.rss_bytes)),
            ProcSortCol::Memory => a.rss_bytes.cmp(&b.rss_bytes),
            ProcSortCol::Pid => a.pid.cmp(&b.pid),
            ProcSortCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        };
        if state.proc_sort_desc { ord.reverse() } else { ord }
    });

    // Table card
    let tc = UiRect::new(area.x, area.y + 58.0, area.w, area.h - 58.0);
    c.draw_card(tc, false);

    let hy = tc.y + 10.0;
    let cols = [
        (14.0, 72.0, "PID", Some(ProcSortCol::Pid)),
        (92.0, 260.0, ctx.tr("Process", "Процесс"), Some(ProcSortCol::Name)),
        (360.0, 100.0, ctx.tr("User", "Юзер"), None),
        (468.0, 84.0, "CPU %", Some(ProcSortCol::Cpu)),
        (560.0, 110.0, "RAM", Some(ProcSortCol::Memory)),
        (678.0, 68.0, "THR", None),
        (750.0, 80.0, ctx.tr("State", "Статус"), None),
    ];
    for (ox, w, lbl, sort_col) in cols {
        let r = UiRect::new(tc.x + ox, hy - 2.0, w, 22.0);
        let active = sort_col == Some(state.proc_sort_col);
        c.draw_text(lbl, r.x, hy, 11.5, true, if active { p.accent_primary } else { p.text_muted });
        if active {
            let lw = c.measure(lbl, 11.5, true);
            c.draw_sort_arrow(r.x + lw + 5.0, hy + 2.0, state.proc_sort_desc, p.accent_primary);
        }
        if let Some(sc) = sort_col {
            c.register_hit(r, Action::SortProcs(sc));
        }
    }
    c.draw_line(tc.x + 10.0, tc.y + 34.0, tc.x + tc.w - 10.0, tc.y + 34.0, p.border, 1.0);

    let detail_h = if state.selected_proc_detail.is_some() { 56.0 } else { 0.0 };
    let row_h = 26.0;
    let visible = ((tc.h - 62.0 - detail_h) / row_h).floor().max(1.0) as usize;
    state.proc_scroll = state.proc_scroll.min(rows.len().saturating_sub(visible));
    let mut ry = tc.y + 40.0;

    for (idx, e) in rows.iter().skip(state.proc_scroll).take(visible).enumerate() {
        let rr = UiRect::new(tc.x + 8.0, ry, tc.w - 16.0, row_h - 2.0);
        let selected = state.selected_pid == Some(e.pid);
        if selected {
            c.fill_rounded_rect(rr, 5.0, p.accent_primary.with_alpha(48));
            c.stroke_rounded_rect(rr, 5.0, p.accent_primary, 1.0);
        } else if idx % 2 == 1 {
            let stripe = p.bg_elevated.with_alpha(if p.is_dark { 85 } else { 110 });
            c.fill_rounded_rect(rr, 4.0, stripe);
        }
        c.register_hit(rr, Action::SelectProcPid(e.pid));
        state.proc_row_rects.push((rr, e.pid, e.name.clone(), e.is_protected));

        let ty = ry + 5.0;
        c.draw_text(&e.pid.to_string(), tc.x + 14.0, ty, 11.5, false, p.text_muted);
        let name_col = if e.is_protected { p.text_secondary } else { p.text_primary };
        if e.is_protected {
            c.draw_shield(tc.x + 92.0, ty + 1.5, p.text_muted);
            c.draw_text_clipped(&e.name, (tc.x + 107.0, ty), 12.0, selected, name_col, 245.0);
        } else {
            c.draw_text_clipped(&e.name, (tc.x + 92.0, ty), 12.0, selected, name_col, 260.0);
        }
        c.draw_text_clipped(&e.user, (tc.x + 360.0, ty), 11.5, false, p.text_muted, 96.0);
        let cpu_col = if e.cpu_pct >= 25.0 { p.accent_primary } else { p.text_primary };
        c.draw_text(&format!("{:5.1}%", e.cpu_pct), tc.x + 468.0, ty, 12.0, e.cpu_pct >= 10.0, cpu_col);
        c.draw_text(&fmt_bytes(e.rss_bytes), tc.x + 560.0, ty, 12.0, false, p.accent_secondary);
        c.draw_text(&e.threads.to_string(), tc.x + 678.0, ty, 11.5, false, p.text_muted);
        c.draw_text(e.status, tc.x + 750.0, ty, 11.5, false, p.text_muted);
        ry += row_h;
    }

    // Selected Process Detail Inspector bar
    if let Some(ref d) = state.selected_proc_detail {
        let dr = UiRect::new(tc.x + 10.0, tc.y + tc.h - 76.0, tc.w - 20.0, 50.0);
        c.fill_rounded_rect(dr, 7.0, p.bg_elevated.with_alpha(if c.is_glass() { 205 } else { 255 }));
        c.stroke_rounded_rect(dr, 7.0, p.accent_primary.with_alpha(110), 1.0);

        let mem_str = rows
            .iter()
            .find(|e| e.pid == d.pid)
            .map(|e| format!("  ·  RAM {:.1}%", e.mem_pct))
            .unwrap_or_default();
        let io_str = match (d.io_read_bytes, d.io_write_bytes) {
            (Some(r), Some(w)) => format!("  ·  I/O R {} / W {}", fmt_bytes(r), fmt_bytes(w)),
            _ => String::new(),
        };
        let cwd_str = if d.cwd.is_empty() {
            String::new()
        } else {
            format!("  ·  cwd: {}", d.cwd)
        };
        let meta = format!("PID {}  ·  PPID {}{}{}{}", d.pid, d.ppid, mem_str, io_str, cwd_str);
        c.draw_text_clipped(&meta, (dr.x + 10.0, dr.y + 7.0), 11.0, true, p.accent_secondary, dr.w - 20.0);
        c.draw_text_clipped(
            &format!("CMD: {}", d.cmdline),
            (dr.x + 10.0, dr.y + 26.0),
            11.0,
            false,
            p.text_primary,
            dr.w - 20.0,
        );
    }

    let hint = if cfg.safe_mode {
        if cfg!(windows) {
            ctx.tr(
                "Right-click row for menu · unlock Safe Mode in Performance for End Task / Force Kill",
                "ПКМ по строке = меню · разблокируйте защиту в «Производительности» для завершения процессов",
            )
        } else {
            ctx.tr(
                "Right-click row for menu · unlock Safe Mode in Performance for SIGTERM/SIGKILL",
                "ПКМ по строке = меню · разблокируйте защиту в «Производительности» для SIGTERM/SIGKILL",
            )
        }
    } else {
        ctx.tr(
            "Right-click row for quick menu · Scroll wheel to browse · Shield = protected process",
            "ПКМ по строке = быстрое меню · Колесо мыши = прокрутка · Щит = защищённый процесс",
        )
    };
    let footer = format!("{}: {}   ·   {}", ctx.tr("Total", "Всего"), rows.len(), hint);
    c.draw_text_clipped(&footer, (tc.x + 14.0, tc.y + tc.h - 21.0), 11.0, false, p.text_muted, tc.w - 28.0);
}

pub fn render_context_menu(c: &mut UiCanvas<'_>, menu: &ProcContextMenu, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let (mw, mh) = (216.0, 152.0);
    let mx = menu.x.min(c.width() - mw - 12.0).max(12.0);
    let my = menu.y.min(c.height() - mh - 12.0).max(12.0);
    let mr = UiRect::new(mx, my, mw, mh);

    // Clicking outside dismisses the context menu.
    c.register_hit(UiRect::new(0.0, 0.0, c.width(), c.height()), Action::CloseContextMenu);

    c.fill_rounded_rect(UiRect::new(mr.x + 2.0, mr.y + 4.0, mr.w, mr.h), 10.0, Rgba(0, 0, 0, 95));
    c.fill_rounded_rect(mr, 10.0, p.bg_card.with_alpha(248));
    c.stroke_rounded_rect(mr, 10.0, p.accent_primary.with_alpha(180), 1.3);

    c.draw_text_clipped(
        &format!("{} ({})", menu.name, menu.pid),
        (mr.x + 12.0, mr.y + 9.0),
        11.5,
        true,
        p.accent_primary,
        mr.w - 24.0,
    );
    c.draw_line(mr.x + 8.0, mr.y + 29.0, mr.x + mr.w - 8.0, mr.y + 29.0, p.border, 1.0);

    let can_sig = !ctx.cfg.safe_mode && !menu.is_protected;
    let items = if cfg!(windows) {
        [
            (ctx.tr("Copy PID", "Копировать PID"), Action::ProcCopyPid(menu.pid), true),
            (ctx.tr("Lower Priority", "Понизить приоритет"), Action::ProcRenice, can_sig),
            (ctx.tr("End Task (Graceful)", "Закрыть окно (End Task)"), Action::ProcTerm, can_sig),
            (ctx.tr("Force Kill Process", "Убить принудительно"), Action::ProcKill, can_sig),
        ]
    } else {
        [
            (ctx.tr("Copy PID", "Копировать PID"), Action::ProcCopyPid(menu.pid), true),
            (ctx.tr("Lower Priority (nice +5)", "Понизить приоритет (nice +5)"), Action::ProcRenice, can_sig),
            (ctx.tr("Terminate (SIGTERM)", "Завершить (SIGTERM)"), Action::ProcTerm, can_sig),
            (ctx.tr("Force Kill (SIGKILL)", "Убить принудительно (SIGKILL)"), Action::ProcKill, can_sig),
        ]
    };

    let mut iy = mr.y + 34.0;
    for (lbl, act, enabled) in items {
        let ir = UiRect::new(mr.x + 6.0, iy, mr.w - 12.0, 27.0);
        let hov = enabled && c.hovered(ir);
        if hov {
            c.fill_rounded_rect(ir, 6.0, p.accent_primary.with_alpha(45));
        }
        let col = if !enabled {
            p.text_muted
        } else if matches!(act, Action::ProcKill) {
            p.status_crit
        } else {
            p.text_primary
        };
        c.draw_text_clipped(lbl, (ir.x + 8.0, ir.y + 6.5), 11.5, hov, col, ir.w - 16.0);
        if enabled {
            c.register_hit(ir, act);
        }
        iy += 28.0;
    }
}
