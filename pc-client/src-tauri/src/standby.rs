// standby.rs — Pure Google Pixel Material You Expressive standby overlay for Zekam virtual camera.
// Warm sage-dark M3 surface (#121510), organic scalloped Cookie Badge (#B7F397), animated Aperture-Eye,
// and ONE clean rotating funny phrase — zero clutter or extra labels.

use fontdue::{Font, FontSettings};
use std::f32::consts::PI;
use std::sync::OnceLock;

static FONT_BOLD: OnceLock<Font> = OnceLock::new();

fn font_bold() -> &'static Font {
    FONT_BOLD.get_or_init(|| {
        let bytes = include_bytes!("../../public/fonts/onest_bold.ttf");
        Font::from_bytes(bytes.as_slice(), FontSettings::default())
            .expect("embedded onest_bold.ttf valid")
    })
}

const PHRASES: &[&str] = &[
    "Камера ушла за кофе",
    "Телефон под подушкой?",
    "Сигнала нет, но я красивый",
    "Режим стелс",
    "Здесь могло быть ваше лицо",
];

// Material 3 Expressive sage-mint palette (matching our Discord banner!)
const BG_RGB: (u8, u8, u8) = (18, 21, 16);         // #121510 M3 dark sage surface
const SHAPE_RGB: (u8, u8, u8) = (26, 32, 23);      // #1A2017 subtle organic M3 background shapes
const PILL_RGB: (u8, u8, u8) = (36, 43, 32);       // #242B20 M3 surfaceContainerHigh pill
const MINT_RGB: (u8, u8, u8) = (183, 243, 151);    // #B7F397 M3 Primary
const DARK_EYE: (u8, u8, u8) = (16, 21, 14);       // #10150E
const ARC_LIGHT: (u8, u8, u8) = (215, 245, 199);   // #D7F5C7
const ARC_SAGE: (u8, u8, u8) = (132, 206, 98);     // #84CE62
const TEXT_RGB: (u8, u8, u8) = (236, 239, 230);    // #ECEFE6

pub struct StandbyRenderer {
    width: u32,
    height: u32,
    cached_phrase_idx: usize,
    base_bgr: Vec<u8>,
    frame_bgr: Vec<u8>,
}

impl StandbyRenderer {
    pub fn new(width: u32, height: u32) -> Self {
        let len = (width as usize) * (height as usize) * 3;
        let mut r = Self {
            width,
            height,
            cached_phrase_idx: usize::MAX,
            base_bgr: vec![0u8; len],
            frame_bgr: vec![0u8; len],
        };
        r.rebuild_static_base(0);
        r
    }

    pub fn render_frame(&mut self, elapsed_secs: f32) -> &[u8] {
        let phrase_idx = ((elapsed_secs / 5.5) as usize) % PHRASES.len();
        if phrase_idx != self.cached_phrase_idx {
            self.rebuild_static_base(phrase_idx);
        }

        self.frame_bgr.copy_from_slice(&self.base_bgr);

        let scale = (self.height as f32) / 720.0;
        let cx = (self.width as f32) * 0.5;
        let cy = (self.height as f32) * 0.42;

        // 1. Expressive gently-rotating Mint Scalloped Cookie Badge (#B7F397)
        let cookie_r = 104.0 * scale;
        let cookie_amp = 9.5 * scale;
        let rot = elapsed_secs * 0.22;
        draw_cookie_aa(
            &mut self.frame_bgr,
            self.width,
            self.height,
            cx,
            cy,
            cookie_r,
            cookie_amp,
            12.0,
            rot,
            MINT_RGB,
            1.0,
        );

        // 2. Dark matte optic center inside the Cookie Badge
        let eye_r = 68.0 * scale;
        draw_circle_aa(
            &mut self.frame_bgr,
            self.width,
            self.height,
            cx,
            cy,
            eye_r,
            DARK_EYE,
            1.0,
        );
        draw_circle_aa(
            &mut self.frame_bgr,
            self.width,
            self.height,
            cx,
            cy,
            eye_r * 0.86,
            (24, 31, 21),
            1.0,
        );

        // Two counter-rotating shutter arcs
        let spin = -elapsed_secs * 0.75;
        draw_arc_aa(
            &mut self.frame_bgr,
            self.width,
            self.height,
            cx,
            cy,
            eye_r * 0.65,
            eye_r * 0.18,
            spin + 2.6,
            spin + 2.6 + 2.75,
            ARC_LIGHT,
        );
        draw_arc_aa(
            &mut self.frame_bgr,
            self.width,
            self.height,
            cx,
            cy,
            eye_r * 0.65,
            eye_r * 0.18,
            spin + 2.6 + PI,
            spin + 2.6 + PI + 2.75,
            ARC_SAGE,
        );

        // Inner dark iris
        draw_circle_aa(
            &mut self.frame_bgr,
            self.width,
            self.height,
            cx,
            cy,
            eye_r * 0.36,
            DARK_EYE,
            1.0,
        );

        // Curious looking-around + blinking mint pupil!
        let look_x = (elapsed_secs * 1.05).sin() * eye_r * 0.08;
        let look_y = (elapsed_secs * 0.65).cos() * eye_r * 0.05;
        let blink_cycle = elapsed_secs % 4.0;
        let eye_open = if blink_cycle > 3.76 && blink_cycle < 3.93 {
            let t = ((blink_cycle - 3.76) / 0.17 * PI).sin();
            (1.0 - t * 0.90).max(0.10)
        } else {
            1.0
        };
        draw_ellipse_aa(
            &mut self.frame_bgr,
            self.width,
            self.height,
            cx + look_x,
            cy + look_y,
            eye_r * 0.25,
            eye_r * 0.25 * eye_open,
            MINT_RGB,
            1.0,
        );
        if eye_open > 0.45 {
            draw_circle_aa(
                &mut self.frame_bgr,
                self.width,
                self.height,
                cx + look_x - eye_r * 0.09,
                cy + look_y - eye_r * 0.085,
                eye_r * 0.072,
                (255, 255, 255),
                0.96,
            );
        }

        &self.frame_bgr
    }

    fn rebuild_static_base(&mut self, phrase_idx: usize) {
        self.cached_phrase_idx = phrase_idx;
        let w = self.width;
        let h = self.height;
        let scale = (h as f32) / 720.0;

        // Flat warm Material 3 dark sage background (#121510)
        for chunk in self.base_bgr.chunks_exact_mut(3) {
            chunk[0] = BG_RGB.2;
            chunk[1] = BG_RGB.1;
            chunk[2] = BG_RGB.0;
        }

        // Two big subtle organic Material 3 Expressive corner shapes (zero borders!)
        draw_cookie_aa(
            &mut self.base_bgr,
            w,
            h,
            (w as f32) * 0.91,
            (h as f32) * 0.14,
            195.0 * scale,
            18.0 * scale,
            12.0,
            0.25,
            SHAPE_RGB,
            1.0,
        );
        draw_cookie_aa(
            &mut self.base_bgr,
            w,
            h,
            (w as f32) * 0.09,
            (h as f32) * 0.88,
            185.0 * scale,
            24.0 * scale,
            4.0,
            0.4,
            SHAPE_RGB,
            1.0,
        );

        // Single clean tactile Material You pill with the funny phrase — zero extra clutter!
        let phrase = PHRASES[phrase_idx];
        let font = font_bold();
        let font_px = 34.0 * scale;
        let mut text_w = 0.0f32;
        for ch in phrase.chars() {
            text_w += font.metrics(ch, font_px).advance_width;
        }
        let pad_x = (36.0 * scale) as i32;
        let pill_w = (text_w.ceil() as i32 + pad_x * 2).min(w as i32 - 48);
        let pill_h = (68.0 * scale) as i32;
        let pill_x = ((w as i32) - pill_w) / 2;
        let pill_y = ((h as f32) * 0.72) as i32 - pill_h / 2;

        draw_rounded_rect(
            &mut self.base_bgr,
            w,
            h,
            pill_x,
            pill_y,
            pill_w,
            pill_h,
            pill_h / 2,
            PILL_RGB,
            1.0,
        );

        draw_text_centered(
            &mut self.base_bgr,
            w,
            h,
            font,
            phrase,
            font_px,
            (w / 2) as i32,
            pill_y + pill_h / 2,
            TEXT_RGB,
            1.0,
        );
    }
}

#[inline]
fn blend_px(buf: &mut [u8], idx: usize, rgb: (u8, u8, u8), alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.001 {
        return;
    }
    let inv = 1.0 - a;
    buf[idx] = (buf[idx] as f32 * inv + rgb.2 as f32 * a) as u8;
    buf[idx + 1] = (buf[idx + 1] as f32 * inv + rgb.1 as f32 * a) as u8;
    buf[idx + 2] = (buf[idx + 2] as f32 * inv + rgb.0 as f32 * a) as u8;
}

fn draw_cookie_aa(
    buf: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    r_base: f32,
    amp: f32,
    lobes: f32,
    rot: f32,
    rgb: (u8, u8, u8),
    alpha: f32,
) {
    let max_r = r_base + amp + 2.0;
    let x0 = ((cx - max_r).floor() as i32).max(0);
    let x1 = ((cx + max_r).ceil() as i32).min(w as i32 - 1);
    let y0 = ((cy - max_r).floor() as i32).max(0);
    let y1 = ((cy + max_r).ceil() as i32).min(h as i32 - 1);
    for y in y0..=y1 {
        let dy = y as f32 - cy;
        for x in x0..=x1 {
            let dx = x as f32 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > max_r {
                continue;
            }
            let ang = dy.atan2(dx) - rot;
            let target_r = r_base + amp * (lobes * ang).cos();
            let cov = (target_r + 0.7 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                let idx = ((y as u32 * w + x as u32) * 3) as usize;
                blend_px(buf, idx, rgb, cov * alpha);
            }
        }
    }
}

fn draw_circle_aa(
    buf: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    r: f32,
    rgb: (u8, u8, u8),
    alpha: f32,
) {
    let x0 = ((cx - r - 1.5).floor() as i32).max(0);
    let x1 = ((cx + r + 1.5).ceil() as i32).min(w as i32 - 1);
    let y0 = ((cy - r - 1.5).floor() as i32).max(0);
    let y1 = ((cy + r + 1.5).ceil() as i32).min(h as i32 - 1);
    for y in y0..=y1 {
        let dy = y as f32 - cy;
        for x in x0..=x1 {
            let dx = x as f32 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            let cov = (r + 0.6 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                let idx = ((y as u32 * w + x as u32) * 3) as usize;
                blend_px(buf, idx, rgb, cov * alpha);
            }
        }
    }
}

fn draw_ellipse_aa(
    buf: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    rgb: (u8, u8, u8),
    alpha: f32,
) {
    let rx = rx.max(1.0);
    let ry = ry.max(1.0);
    let x0 = ((cx - rx - 1.5).floor() as i32).max(0);
    let x1 = ((cx + rx + 1.5).ceil() as i32).min(w as i32 - 1);
    let y0 = ((cy - ry - 1.5).floor() as i32).max(0);
    let y1 = ((cy + ry + 1.5).ceil() as i32).min(h as i32 - 1);
    let min_r = rx.min(ry);
    for y in y0..=y1 {
        let ny = (y as f32 - cy) / ry;
        for x in x0..=x1 {
            let nx = (x as f32 - cx) / rx;
            let d = (nx * nx + ny * ny).sqrt();
            let cov = ((1.0 - d) * min_r + 0.5).clamp(0.0, 1.0);
            if cov > 0.0 {
                let idx = ((y as u32 * w + x as u32) * 3) as usize;
                blend_px(buf, idx, rgb, cov * alpha);
            }
        }
    }
}

fn draw_arc_aa(
    buf: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    r: f32,
    thickness: f32,
    start_rad: f32,
    end_rad: f32,
    rgb: (u8, u8, u8),
) {
    let half = thickness * 0.5;
    let sweep = end_rad - start_rad;
    let s_norm = start_rad.rem_euclid(2.0 * PI);
    let cap1 = (cx + r * start_rad.cos(), cy + r * start_rad.sin());
    let cap2 = (cx + r * end_rad.cos(), cy + r * end_rad.sin());

    let x0 = ((cx - r - half - 2.0).floor() as i32).max(0);
    let x1 = ((cx + r + half + 2.0).ceil() as i32).min(w as i32 - 1);
    let y0 = ((cy - r - half - 2.0).floor() as i32).max(0);
    let y1 = ((cy + r + half + 2.0).ceil() as i32).min(h as i32 - 1);

    for y in y0..=y1 {
        let dy = y as f32 - cy;
        for x in x0..=x1 {
            let dx = x as f32 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            if (dist - r).abs() > half + 2.0 {
                continue;
            }
            let ang = dy.atan2(dx).rem_euclid(2.0 * PI);
            let rel = (ang - s_norm).rem_euclid(2.0 * PI);
            let d = if rel <= sweep {
                (dist - r).abs()
            } else {
                let d1 = ((x as f32 - cap1.0).powi(2) + (y as f32 - cap1.1).powi(2)).sqrt();
                let d2 = ((x as f32 - cap2.0).powi(2) + (y as f32 - cap2.1).powi(2)).sqrt();
                d1.min(d2)
            };
            let cov = (half + 0.6 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let idx = ((y as u32 * w + x as u32) * 3) as usize;
                blend_px(buf, idx, rgb, cov);
            }
        }
    }
}

fn draw_rounded_rect(
    buf: &mut [u8],
    w: u32,
    h: u32,
    rx: i32,
    ry: i32,
    rw: i32,
    rh: i32,
    radius: i32,
    rgb: (u8, u8, u8),
    alpha: f32,
) {
    let rad = (radius.min(rw / 2).min(rh / 2)).max(0) as f32;
    let x0 = rx.max(0);
    let x1 = (rx + rw - 1).min(w as i32 - 1);
    let y0 = ry.max(0);
    let y1 = (ry + rh - 1).min(h as i32 - 1);
    let cx = rx as f32 + rw as f32 * 0.5;
    let cy = ry as f32 + rh as f32 * 0.5;
    let bx = rw as f32 * 0.5 - rad;
    let by = rh as f32 * 0.5 - rad;

    for y in y0..=y1 {
        let qy = (y as f32 - cy).abs() - by;
        for x in x0..=x1 {
            let qx = (x as f32 - cx).abs() - bx;
            let ox = qx.max(0.0);
            let oy = qy.max(0.0);
            let sdf = (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - rad;
            let cov = (0.5 - sdf).clamp(0.0, 1.0);
            if cov > 0.0 {
                let idx = ((y as u32 * w + x as u32) * 3) as usize;
                blend_px(buf, idx, rgb, cov * alpha);
            }
        }
    }
}

fn draw_text_centered(
    buf: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    text: &str,
    px: f32,
    center_x: i32,
    center_y: i32,
    rgb: (u8, u8, u8),
    alpha: f32,
) {
    let mut total_w = 0.0f32;
    for ch in text.chars() {
        total_w += font.metrics(ch, px).advance_width;
    }
    let start_x = center_x - (total_w * 0.5).round() as i32;
    let baseline = center_y + (px * 0.34).round() as i32;
    let mut pen_x = start_x as f32;
    for ch in text.chars() {
        let (metrics, bitmap) = font.rasterize(ch, px);
        let gx0 = pen_x.round() as i32 + metrics.xmin;
        let gy0 = baseline - metrics.height as i32 - metrics.ymin;
        for row in 0..metrics.height {
            let py = gy0 + row as i32;
            if py < 0 || py >= h as i32 {
                continue;
            }
            for col in 0..metrics.width {
                let cov = bitmap[row * metrics.width + col];
                if cov == 0 {
                    continue;
                }
                let px_x = gx0 + col as i32;
                if px_x < 0 || px_x >= w as i32 {
                    continue;
                }
                let idx = ((py as u32 * w + px_x as u32) * 3) as usize;
                blend_px(buf, idx, rgb, (cov as f32 / 255.0) * alpha);
            }
        }
        pen_x += metrics.advance_width;
    }
}
