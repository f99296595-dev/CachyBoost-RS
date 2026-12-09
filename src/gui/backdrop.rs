//! Cached low-RAM (~256 KiB) ambient orb backdrop for Liquid Glass mode (BGRA channel order).

use tiny_skia::{
    Color, GradientStop, Paint, Pixmap, PixmapMut, Point, RadialGradient, Rect as SkRect,
    SpreadMode, Transform,
};

use crate::theme::{Rgba, ThemePalette};

#[derive(Default)]
pub struct GlassBackdrop {
    key: (String, bool),
    small: Option<Pixmap>,
    cached_dw: usize,
    x_lerp: Vec<(usize, usize, u32)>, // (off0, off1, frac 0..256)
}

impl GlassBackdrop {
    pub fn render_into(&mut self, dst: &mut PixmapMut<'_>, palette: &ThemePalette, is_glass: bool) {
        if !is_glass {
            dst.fill(palette.bg_main.skia_bgra());
            self.small = None;
            return;
        }

        let want_key = (palette.id.to_string(), true);
        if self.small.is_none() || self.key != want_key {
            let Some(mut pm) = Pixmap::new(320, 200) else {
                dst.fill(palette.bg_main.skia_bgra());
                return;
            };
            pm.fill(palette.bg_main.skia_bgra());
            let alpha1 = if palette.is_dark { 62 } else { 42 };
            let alpha2 = if palette.is_dark { 52 } else { 36 };
            draw_orb_bgra(&mut pm, 255.0, 32.0, 125.0, palette.accent_primary.with_alpha(alpha1));
            draw_orb_bgra(&mut pm, 105.0, 172.0, 130.0, palette.accent_secondary.with_alpha(alpha2));
            draw_orb_bgra(
                &mut pm,
                285.0,
                165.0,
                95.0,
                palette.accent_secondary.with_alpha(alpha2 / 2),
            );
            self.small = Some(pm);
            self.key = want_key;
        }

        let Some(ref sm) = self.small else { return };
        // Smooth 2-tap horizontal linear interp on 200 unique rows + memcpy row replication (<0.5ms).
        let dw = dst.width() as usize;
        let dh = dst.height() as usize;
        let sw = sm.width() as usize;
        let sh = sm.height() as usize;
        if dw == 0 || dh == 0 {
            return;
        }

        if self.cached_dw != dw {
            self.x_lerp.clear();
            self.x_lerp.reserve(dw);
            let max_x = sw.saturating_sub(1);
            for dx in 0..dw {
                let fx = (dx * max_x * 256) / dw;
                let x0 = (fx >> 8).min(max_x);
                let x1 = (x0 + 1).min(max_x);
                self.x_lerp.push((x0 * 4, x1 * 4, (fx & 255) as u32));
            }
            self.cached_dw = dw;
        }

        let src = sm.data();
        let out = dst.data_mut();
        let row_bytes = dw * 4;
        let mut prev_sy = usize::MAX;
        let mut prev_row_start = 0usize;

        for dy in 0..dh {
            let sy = (dy * sh) / dh;
            let dst_start = dy * row_bytes;
            if sy == prev_sy {
                out.copy_within(prev_row_start..prev_row_start + row_bytes, dst_start);
            } else {
                let srow = &src[sy * sw * 4..(sy + 1) * sw * 4];
                let drow = &mut out[dst_start..dst_start + row_bytes];
                for (px, &(o0, o1, f)) in drow.chunks_exact_mut(4).zip(self.x_lerp.iter()) {
                    let inv = 256u32.wrapping_sub(f);
                    let p0 = &srow[o0..o0 + 3];
                    let p1 = &srow[o1..o1 + 3];
                    px[0] = ((p0[0] as u32).wrapping_mul(inv).wrapping_add((p1[0] as u32).wrapping_mul(f)) >> 8) as u8;
                    px[1] = ((p0[1] as u32).wrapping_mul(inv).wrapping_add((p1[1] as u32).wrapping_mul(f)) >> 8) as u8;
                    px[2] = ((p0[2] as u32).wrapping_mul(inv).wrapping_add((p1[2] as u32).wrapping_mul(f)) >> 8) as u8;
                    px[3] = 255;
                }
                prev_sy = sy;
                prev_row_start = dst_start;
            }
        }
    }
}

/// Swap R and B channels in-place when exporting a BGRA pixmap to an RGBA PNG screenshot.
pub fn swap_rb_in_place(bytes: &mut [u8]) {
    for px in bytes.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
}

fn draw_orb_bgra(pm: &mut Pixmap, cx: f32, cy: f32, rad: f32, color: Rgba) {
    let Some(grad) = RadialGradient::new(
        Point::from_xy(cx, cy),
        Point::from_xy(cx, cy),
        rad,
        vec![
            GradientStop::new(0.0, color.skia_bgra()),
            GradientStop::new(1.0, Color::from_rgba8(color.2, color.1, color.0, 0)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) else {
        return;
    };
    let paint = Paint {
        shader: grad,
        ..Paint::default()
    };
    if let Some(rect) = SkRect::from_xywh(0.0, 0.0, pm.width() as f32, pm.height() as f32) {
        pm.fill_rect(rect, &paint, Transform::identity(), None);
    }
}
