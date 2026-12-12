//! Crisp Retina-scaled vector icons drawn directly with `tiny-skia` (zero icon-font dependencies).

use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Stroke};

use crate::theme::Rgba;

use super::canvas::{UiCanvas, UiRect};
use super::state::Page;

impl<'a> UiCanvas<'a> {
    /// Crisp 14x14 Retina-scaled vector icon for each sidebar page.
    pub fn draw_nav_icon(&mut self, page: Page, x: f32, y: f32, col: Rgba) {
        let tx = self.tx();
        match page {
            Page::Overview => {
                // 2x2 rounded grid
                self.fill_rounded_rect(UiRect::new(x + 1.0, y + 1.0, 5.0, 5.0), 1.2, col);
                self.fill_rounded_rect(UiRect::new(x + 8.0, y + 1.0, 5.0, 5.0), 1.2, col);
                self.fill_rounded_rect(UiRect::new(x + 1.0, y + 8.0, 5.0, 5.0), 1.2, col);
                self.fill_rounded_rect(UiRect::new(x + 8.0, y + 8.0, 5.0, 5.0), 1.2, col);
            }
            Page::Monitor => {
                let points = [
                    (0.5, 7.0),
                    (3.5, 7.0),
                    (5.5, 1.5),
                    (8.5, 12.5),
                    (10.5, 7.0),
                    (13.5, 7.0),
                ];
                for pair in points.windows(2) {
                    let [(x0, y0), (x1, y1)] = [pair[0], pair[1]];
                    self.draw_line(x + x0, y + y0, x + x1, y + y1, col, 1.5);
                }
            }
            Page::Cpu => {
                // Microchip with pins
                self.stroke_rounded_rect(UiRect::new(x + 3.0, y + 3.0, 8.0, 8.0), 1.5, col, 1.4);
                self.fill_rect(UiRect::new(x + 5.5, y + 5.5, 3.0, 3.0), col);
                for o in [5.0, 9.0] {
                    self.draw_line(x + o, y + 0.5, x + o, y + 2.5, col, 1.3);
                    self.draw_line(x + o, y + 11.5, x + o, y + 13.5, col, 1.3);
                    self.draw_line(x + 0.5, y + o, x + 2.5, y + o, col, 1.3);
                    self.draw_line(x + 11.5, y + o, x + 13.5, y + o, col, 1.3);
                }
            }
            Page::Gpu => {
                // Card frame + fan circle
                self.stroke_rounded_rect(UiRect::new(x + 1.0, y + 3.0, 12.0, 8.0), 1.6, col, 1.4);
                self.stroke_circle(x + 5.5, y + 7.0, 2.3, col, 1.2);
                self.draw_line(x + 10.0, y + 5.2, x + 10.0, y + 8.8, col, 1.4);
            }
            Page::Memory => {
                // RAM stick
                self.stroke_rounded_rect(UiRect::new(x + 1.0, y + 3.0, 12.0, 7.0), 1.5, col, 1.4);
                for o in [3.5, 6.5, 9.5] {
                    self.fill_rect(UiRect::new(x + o, y + 5.0, 1.6, 3.0), col);
                }
                self.draw_line(x + 3.0, y + 11.5, x + 11.0, y + 11.5, col, 1.4);
            }
            Page::Storage => {
                // Drive enclosure + status LED
                self.stroke_rounded_rect(UiRect::new(x + 1.5, y + 2.5, 11.0, 9.0), 2.0, col, 1.4);
                self.draw_line(x + 2.5, y + 8.0, x + 11.5, y + 8.0, col, 1.2);
                self.draw_circle(x + 9.5, y + 9.8, 1.0, col);
            }
            Page::Processes => {
                // 3 list rows
                for ry in [3.0, 7.0, 11.0] {
                    self.draw_circle(x + 2.2, y + ry, 1.1, col);
                    self.draw_line(x + 5.0, y + ry, x + 12.5, y + ry, col, 1.5);
                }
            }
            Page::Robux => {
                self.stroke_circle(x + 7.0, y + 7.0, 5.8, col, 1.4);
                self.draw_text("$", x + 4.0, y + 1.5, 10.0, true, col);
            }
            Page::Gaming => {
                // Gamepad controller
                self.stroke_rounded_rect(UiRect::new(x + 1.0, y + 3.0, 12.0, 8.0), 3.2, col, 1.4);
                self.draw_line(x + 4.5, y + 5.5, x + 4.5, y + 8.5, col, 1.3);
                self.draw_line(x + 3.0, y + 7.0, x + 6.0, y + 7.0, col, 1.3);
                self.draw_circle(x + 9.4, y + 6.2, 0.9, col);
                self.draw_circle(x + 10.8, y + 7.8, 0.9, col);
            }
            Page::Performance => {
                // Lightning bolt
                let mut pb = PathBuilder::new();
                pb.move_to(x + 8.2, y + 0.8);
                pb.line_to(x + 2.8, y + 7.6);
                pb.line_to(x + 6.8, y + 7.6);
                pb.line_to(x + 5.5, y + 13.2);
                pb.line_to(x + 11.4, y + 6.0);
                pb.line_to(x + 7.4, y + 6.0);
                pb.close();
                if let Some(path) = pb.finish() {
                    let mut paint = Paint::default();
                    paint.set_color(col.skia_bgra());
                    paint.anti_alias = true;
                    self.pixmap.fill_path(&path, &paint, FillRule::Winding, tx, None);
                }
            }
            Page::System => {
                // Terminal box >_
                self.stroke_rounded_rect(UiRect::new(x + 1.0, y + 2.0, 12.0, 10.0), 2.0, col, 1.4);
                self.draw_line(x + 3.5, y + 5.0, x + 6.0, y + 7.0, col, 1.4);
                self.draw_line(x + 6.0, y + 7.0, x + 3.5, y + 9.0, col, 1.4);
                self.draw_line(x + 7.5, y + 9.0, x + 10.5, y + 9.0, col, 1.4);
            }
            Page::Benchmarks => {
                // Speedometer dial
                self.stroke_arc((x + 7.0, y + 8.5), 5.5, 165.0, 210.0, col, 1.5);
                self.draw_line(x + 7.0, y + 8.5, x + 10.5, y + 5.2, col, 1.5);
                self.draw_circle(x + 7.0, y + 8.5, 1.4, col);
            }
            Page::Diagnostics => {
                // Pulse ECG waveform
                let mut pb = PathBuilder::new();
                pb.move_to(x + 1.0, y + 7.5);
                pb.line_to(x + 4.0, y + 7.5);
                pb.line_to(x + 5.6, y + 3.0);
                pb.line_to(x + 8.2, y + 11.5);
                pb.line_to(x + 10.0, y + 7.5);
                pb.line_to(x + 13.0, y + 7.5);
                if let Some(path) = pb.finish() {
                    let mut paint = Paint::default();
                    paint.set_color(col.skia_bgra());
                    paint.anti_alias = true;
                    let stroke = Stroke {
                        width: 1.5,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Stroke::default()
                    };
                    self.pixmap.stroke_path(&path, &paint, &stroke, tx, None);
                }
            }
            Page::Settings => {
                // Gear
                self.stroke_circle(x + 7.0, y + 7.0, 4.0, col, 1.6);
                self.draw_circle(x + 7.0, y + 7.0, 1.5, col);
                for deg in [0.0f32, 60.0, 120.0, 180.0, 240.0, 300.0] {
                    let a = deg.to_radians();
                    self.draw_line(
                        x + 7.0 + 4.3 * a.cos(),
                        y + 7.0 + 4.3 * a.sin(),
                        x + 7.0 + 6.2 * a.cos(),
                        y + 7.0 + 6.2 * a.sin(),
                        col,
                        1.5,
                    );
                }
            }
        }
    }

    pub fn draw_arrow_ne(&mut self, x: f32, y: f32, col: Rgba) {
        self.draw_line(x + 1.0, y + 8.0, x + 8.0, y + 1.0, col, 1.5);
        self.draw_line(x + 3.0, y + 1.0, x + 8.0, y + 1.0, col, 1.5);
        self.draw_line(x + 8.0, y + 1.0, x + 8.0, y + 6.0, col, 1.5);
    }

    pub fn draw_check(&mut self, x: f32, y: f32, col: Rgba) {
        self.draw_line(x + 1.0, y + 5.5, x + 4.5, y + 9.0, col, 2.0);
        self.draw_line(x + 4.5, y + 9.0, x + 10.5, y + 2.0, col, 2.0);
    }

    pub fn draw_lock(&mut self, x: f32, y: f32, locked: bool, col: Rgba) {
        self.fill_rounded_rect(UiRect::new(x + 1.5, y + 6.0, 10.0, 7.5), 1.8, col);
        let shackle_x = if locked { x + 6.5 } else { x + 9.0 };
        self.stroke_arc((shackle_x, y + 5.8), 3.0, 180.0, 180.0, col, 1.6);
    }

    pub fn draw_sort_arrow(&mut self, x: f32, y: f32, desc: bool, col: Rgba) {
        let mut pb = PathBuilder::new();
        if desc {
            pb.move_to(x, y + 2.0);
            pb.line_to(x + 7.0, y + 2.0);
            pb.line_to(x + 3.5, y + 7.5);
        } else {
            pb.move_to(x + 3.5, y + 1.5);
            pb.line_to(x + 7.0, y + 7.0);
            pb.line_to(x, y + 7.0);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(col.skia_bgra());
            paint.anti_alias = true;
            let tx = self.tx();
            self.pixmap.fill_path(&path, &paint, FillRule::Winding, tx, None);
        }
    }

    pub fn draw_shield(&mut self, x: f32, y: f32, col: Rgba) {
        let mut pb = PathBuilder::new();
        pb.move_to(x + 5.0, y + 0.5);
        pb.line_to(x + 9.5, y + 2.5);
        pb.line_to(x + 9.0, y + 7.2);
        pb.line_to(x + 5.0, y + 10.5);
        pb.line_to(x + 1.0, y + 7.2);
        pb.line_to(x + 0.5, y + 2.5);
        pb.close();
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(col.skia_bgra());
            paint.anti_alias = true;
            let stroke = Stroke {
                width: 1.3,
                ..Stroke::default()
            };
            let tx = self.tx();
            self.pixmap.stroke_path(&path, &paint, &stroke, tx, None);
        }
    }

    pub fn draw_search_icon(&mut self, x: f32, y: f32, col: Rgba) {
        self.stroke_circle(x + 5.0, y + 5.0, 3.8, col, 1.5);
        self.draw_line(x + 7.8, y + 7.8, x + 11.2, y + 11.2, col, 1.6);
    }

    pub fn draw_hud_icon(&mut self, x: f32, y: f32, col: Rgba) {
        self.stroke_rounded_rect(UiRect::new(x, y + 1.0, 12.0, 9.5), 1.8, col, 1.3);
        self.fill_rounded_rect(UiRect::new(x + 5.5, y + 5.0, 5.0, 4.0), 1.0, col);
    }
}
