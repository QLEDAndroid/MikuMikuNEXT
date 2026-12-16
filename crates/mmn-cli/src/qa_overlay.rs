//! Burned-in debug telemetry HUD and rolling frame-time bar chart for `mmn qa`.
//!
//! Zero external font dependencies: uses an embedded 8x8 monochrome bitmap font
//! for printable ASCII and alpha-blends directly onto RGBA8 framebuffers.

#[derive(Debug, Clone)]
pub struct QaOverlayTelemetry<'a> {
    pub model_name: &'a str,
    pub adapter: &'a str,
    pub msaa_samples: u32,
    pub frame: u32,
    pub total_frames: u32,
    pub instant_fps: f64,
    pub avg_fps: f64,
    pub total_ms_avg: f64,
    pub total_ms_p95: f64,
    pub vmd_ms: f64,
    pub fk_ik_ms: f64,
    pub phys_ms: f64,
    pub render_ms: f64,
    pub rigid_body_count: usize,
    pub joint_count: usize,
    pub max_drift: f32,
    pub locked_stretch: f32,
    pub nan_count: u64,
    pub exploded_frames: u64,
    pub recent_frame_ms: &'a [f64],
}

#[derive(Debug, Clone, Copy)]
struct Rgba(u8, u8, u8, u8);

const BG_CARD: Rgba = Rgba(0x14, 0x16, 0x1A, 204); // #14161A @ 80% alpha
const BORDER_CARD: Rgba = Rgba(0x2D, 0x33, 0x3F, 230);
const TEXT_PRIMARY: Rgba = Rgba(0xEB, 0xEF, 0xF5, 255);
const TEXT_MUTED: Rgba = Rgba(0x9C, 0xA3, 0xAF, 255);
const COLOR_GREEN: Rgba = Rgba(0x34, 0xD3, 0x99, 255);
const COLOR_AMBER: Rgba = Rgba(0xFB, 0xBF, 0x24, 255);
const COLOR_RED: Rgba = Rgba(0xF8, 0x71, 0x71, 255);
const CHART_BG: Rgba = Rgba(0x0D, 0x0F, 0x12, 220);

/// Draws the semi-transparent telemetry HUD onto an RGBA8 buffer (`width * height * 4`).
/// Safely clips or no-ops on tiny buffers without panicking.
pub fn draw_qa_overlay(rgba: &mut [u8], width: u32, height: u32, t: &QaOverlayTelemetry<'_>) {
    let expected_len = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    if width < 16 || height < 16 || rgba.len() < expected_len {
        return;
    }

    let margin = 8i32;
    let card_x = margin;
    let card_y = margin;
    let card_w = (width as i32 - margin * 2).min(496);
    let card_h = (height as i32 - margin * 2).min(116);
    if card_w <= 4 || card_h <= 4 {
        return;
    }

    fill_rect(rgba, width, height, card_x, card_y, card_w, card_h, BG_CARD);
    stroke_rect(
        rgba,
        width,
        height,
        card_x,
        card_y,
        card_w,
        card_h,
        BORDER_CARD,
    );

    let tx = card_x + 6;
    let mut ty = card_y + 6;
    let line_step = 10i32;
    let max_chars = ((card_w - 12).max(0) / 8) as usize;

    // Line 1: Model + Frame
    let model_short = truncate_ascii(t.model_name, max_chars.saturating_sub(24).max(8));
    let line1 = format!(
        "MODEL: {model_short}  FRAME {:04}/{:04}",
        t.frame, t.total_frames
    );
    draw_text_clipped(rgba, width, height, tx, ty, &line1, TEXT_PRIMARY, max_chars);
    ty += line_step;

    // Line 2: GPU Adapter + Resolution/MSAA
    let res_tag = format!("{}x{} MSAA {}x", width, height, t.msaa_samples);
    let gpu_budget = max_chars.saturating_sub(res_tag.len() + 7).max(8);
    let gpu_short = truncate_ascii(t.adapter, gpu_budget);
    let line2 = format!("GPU: {gpu_short}  {res_tag}");
    draw_text_clipped(rgba, width, height, tx, ty, &line2, TEXT_MUTED, max_chars);
    ty += line_step;

    // Line 3: FPS + Total ms
    let line3 = format!(
        "FPS: {:5.1} (INST {:5.1})  TOT: {:5.1}ms (P95 {:5.1})",
        t.avg_fps, t.instant_fps, t.total_ms_avg, t.total_ms_p95
    );
    draw_text_clipped(rgba, width, height, tx, ty, &line3, TEXT_PRIMARY, max_chars);
    ty += line_step;

    // Line 4: Breakdown
    let line4 = format!(
        "VMD {:4.2}  FK/IK {:4.2}  PHYS {:5.2}  REND {:5.2} ms",
        t.vmd_ms, t.fk_ik_ms, t.phys_ms, t.render_ms
    );
    draw_text_clipped(rgba, width, height, tx, ty, &line4, TEXT_MUTED, max_chars);
    ty += line_step;

    // Line 5: Physics counts + drift + color-coded stretch
    let prefix5 = format!(
        "RB: {:3}  JNT: {:3}  DRIFT: {:4.2}  STRETCH: ",
        t.rigid_body_count, t.joint_count, t.max_drift
    );
    draw_text_clipped(
        rgba,
        width,
        height,
        tx,
        ty,
        &prefix5,
        TEXT_PRIMARY,
        max_chars,
    );
    let stretch_color = if t.locked_stretch < 1.0 {
        COLOR_GREEN
    } else if t.locked_stretch <= 2.0 {
        COLOR_AMBER
    } else {
        COLOR_RED
    };
    let stretch_str = format!("{:.4}", t.locked_stretch);
    let stretch_x = tx + (prefix5.len() as i32) * 8;
    let rem_chars = max_chars.saturating_sub(prefix5.len());
    draw_text_clipped(
        rgba,
        width,
        height,
        stretch_x,
        ty,
        &stretch_str,
        stretch_color,
        rem_chars,
    );
    ty += line_step;

    // Line 6: Integrity counts
    let nan_color = if t.nan_count == 0 && t.exploded_frames == 0 {
        COLOR_GREEN
    } else {
        COLOR_RED
    };
    let line6 = format!("NAN: {}  EXPLODED: {}", t.nan_count, t.exploded_frames);
    draw_text_clipped(rgba, width, height, tx, ty, &line6, nan_color, max_chars);
    ty += line_step + 2;

    // Rolling 60-frame bar chart
    let chart_h = (card_y + card_h - 6 - ty).max(0);
    let chart_w = (card_w - 12).max(0);
    if chart_h >= 12 && chart_w >= 60 {
        draw_frame_chart(
            rgba,
            width,
            height,
            tx,
            ty,
            chart_w,
            chart_h,
            t.recent_frame_ms,
        );
    }
}

fn draw_frame_chart(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    samples: &[f64],
) {
    fill_rect(rgba, width, height, x, y, w, h, CHART_BG);
    stroke_rect(rgba, width, height, x, y, w, h, BORDER_CARD);

    let label_reserve = 56;
    let plot_w = (w - label_reserve - 4).max(1);
    let plot_x = x + 2;
    let plot_y = y + 2;
    let plot_h = (h - 4).max(1);

    let window_len = 60usize;
    let slice = if samples.len() > window_len {
        &samples[samples.len() - window_len..]
    } else {
        samples
    };

    let max_ms = slice
        .iter()
        .copied()
        .fold(
            40.0f64,
            |acc, v| if v.is_finite() { acc.max(v) } else { acc },
        )
        .min(250.0);

    // Reference lines: 16.6ms (60 FPS) and 33.3ms (30 FPS)
    let y_16 = plot_y + plot_h - ((16.667 / max_ms) * plot_h as f64).round() as i32;
    let y_33 = plot_y + plot_h - ((33.333 / max_ms) * plot_h as f64).round() as i32;

    if y_16 >= plot_y && y_16 < plot_y + plot_h {
        fill_rect(
            rgba,
            width,
            height,
            plot_x,
            y_16,
            plot_w,
            1,
            Rgba(0x34, 0xD3, 0x99, 140),
        );
    }
    if y_33 >= plot_y && y_33 < plot_y + plot_h {
        fill_rect(
            rgba,
            width,
            height,
            plot_x,
            y_33,
            plot_w,
            1,
            Rgba(0xFB, 0xBF, 0x24, 140),
        );
    }

    // Bars (up to 60)
    let bar_slot = (plot_w / window_len as i32).max(1);
    let bar_w = (bar_slot - 1).max(1);
    for (idx, &ms) in slice.iter().enumerate() {
        let clamped_ms = if ms.is_finite() { ms.max(0.0) } else { max_ms };
        let bar_h = ((clamped_ms / max_ms) * plot_h as f64)
            .round()
            .clamp(1.0, plot_h as f64) as i32;
        let bx = plot_x + (idx as i32) * bar_slot;
        if bx + bar_w > plot_x + plot_w {
            break;
        }
        let by = plot_y + plot_h - bar_h;
        let color = if clamped_ms <= 16.667 {
            COLOR_GREEN
        } else if clamped_ms <= 33.333 {
            COLOR_AMBER
        } else {
            COLOR_RED
        };
        fill_rect(rgba, width, height, bx, by, bar_w, bar_h, color);
    }

    // Right-hand legend for 16.6ms and 33.3ms
    let lx = plot_x + plot_w + 4;
    if h >= 20 {
        draw_text_clipped(rgba, width, height, lx, y + 3, "33.3ms", COLOR_AMBER, 6);
        draw_text_clipped(
            rgba,
            width,
            height,
            lx,
            y + h - 11,
            "16.6ms",
            COLOR_GREEN,
            6,
        );
    }
}

fn truncate_ascii(s: &str, max_len: usize) -> String {
    if s.chars().count() <= max_len {
        return s.to_string();
    }
    if max_len <= 3 {
        return s.chars().take(max_len).collect();
    }
    let mut out: String = s.chars().take(max_len - 3).collect();
    out.push_str("...");
    out
}

#[inline]
fn blend_pixel(rgba: &mut [u8], width: u32, height: u32, x: i32, y: i32, src: Rgba) {
    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
        return;
    }
    let idx = ((y as usize) * (width as usize) + (x as usize)) * 4;
    if idx + 3 >= rgba.len() {
        return;
    }
    if src.3 == 255 {
        rgba[idx] = src.0;
        rgba[idx + 1] = src.1;
        rgba[idx + 2] = src.2;
        rgba[idx + 3] = 255;
        return;
    }
    let a = src.3 as u16;
    let inv_a = 255 - a;
    rgba[idx] = ((src.0 as u16 * a + rgba[idx] as u16 * inv_a) / 255) as u8;
    rgba[idx + 1] = ((src.1 as u16 * a + rgba[idx + 1] as u16 * inv_a) / 255) as u8;
    rgba[idx + 2] = ((src.2 as u16 * a + rgba[idx + 2] as u16 * inv_a) / 255) as u8;
    rgba[idx + 3] = 255;
}

fn fill_rect(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: Rgba,
) {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(width as i32);
    let y1 = (y + h).min(height as i32);
    for py in y0..y1 {
        for px in x0..x1 {
            blend_pixel(rgba, width, height, px, py, color);
        }
    }
}

fn stroke_rect(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: Rgba,
) {
    if w <= 0 || h <= 0 {
        return;
    }
    fill_rect(rgba, width, height, x, y, w, 1, color);
    fill_rect(rgba, width, height, x, y + h - 1, w, 1, color);
    fill_rect(rgba, width, height, x, y, 1, h, color);
    fill_rect(rgba, width, height, x + w - 1, y, 1, h, color);
}

fn draw_text_clipped(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    text: &str,
    color: Rgba,
    max_chars: usize,
) {
    for (i, ch) in text.chars().take(max_chars).enumerate() {
        let gx = x + (i as i32) * 8;
        if gx + 8 <= 0 || gx >= width as i32 {
            continue;
        }
        let glyph = glyph_8x8(ch);
        for (row, &bits) in glyph.iter().enumerate() {
            if bits == 0 {
                continue;
            }
            for col in 0..8 {
                if (bits & (0x80 >> col)) != 0 {
                    blend_pixel(rgba, width, height, gx + col, y + row as i32, color);
                }
            }
        }
    }
}

/// Embedded 8x8 bitmap font (MSB-left) for printable ASCII.
fn glyph_8x8(ch: char) -> [u8; 8] {
    match ch {
        ' ' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        '!' => [0x18, 0x18, 0x18, 0x18, 0x18, 0x00, 0x18, 0x00],
        '"' => [0x66, 0x66, 0x24, 0x00, 0x00, 0x00, 0x00, 0x00],
        '#' => [0x24, 0x7E, 0x24, 0x24, 0x7E, 0x24, 0x00, 0x00],
        '%' => [0x62, 0x64, 0x08, 0x10, 0x26, 0x46, 0x00, 0x00],
        '(' => [0x0C, 0x18, 0x30, 0x30, 0x30, 0x18, 0x0C, 0x00],
        ')' => [0x30, 0x18, 0x0C, 0x0C, 0x0C, 0x18, 0x30, 0x00],
        '+' => [0x00, 0x18, 0x18, 0x7E, 0x18, 0x18, 0x00, 0x00],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x30],
        '-' => [0x00, 0x00, 0x00, 0x7E, 0x00, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x00],
        '/' => [0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x00, 0x00],
        '0' => [0x3C, 0x66, 0x6E, 0x76, 0x66, 0x66, 0x3C, 0x00],
        '1' => [0x18, 0x38, 0x18, 0x18, 0x18, 0x18, 0x7E, 0x00],
        '2' => [0x3C, 0x66, 0x06, 0x1C, 0x30, 0x60, 0x7E, 0x00],
        '3' => [0x3C, 0x66, 0x06, 0x1C, 0x06, 0x66, 0x3C, 0x00],
        '4' => [0x0C, 0x1C, 0x3C, 0x6C, 0x7E, 0x0C, 0x0C, 0x00],
        '5' => [0x7E, 0x60, 0x7C, 0x06, 0x06, 0x66, 0x3C, 0x00],
        '6' => [0x3C, 0x60, 0x7C, 0x66, 0x66, 0x66, 0x3C, 0x00],
        '7' => [0x7E, 0x06, 0x0C, 0x18, 0x30, 0x30, 0x30, 0x00],
        '8' => [0x3C, 0x66, 0x66, 0x3C, 0x66, 0x66, 0x3C, 0x00],
        '9' => [0x3C, 0x66, 0x66, 0x3E, 0x06, 0x0C, 0x38, 0x00],
        ':' => [0x00, 0x18, 0x18, 0x00, 0x18, 0x18, 0x00, 0x00],
        '=' => [0x00, 0x00, 0x7E, 0x00, 0x7E, 0x00, 0x00, 0x00],
        '?' => [0x3C, 0x66, 0x06, 0x0C, 0x18, 0x00, 0x18, 0x00],
        'A' => [0x18, 0x3C, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x00],
        'B' => [0x7C, 0x66, 0x66, 0x7C, 0x66, 0x66, 0x7C, 0x00],
        'C' => [0x3C, 0x66, 0x60, 0x60, 0x60, 0x66, 0x3C, 0x00],
        'D' => [0x78, 0x6C, 0x66, 0x66, 0x66, 0x6C, 0x78, 0x00],
        'E' => [0x7E, 0x60, 0x60, 0x7C, 0x60, 0x60, 0x7E, 0x00],
        'F' => [0x7E, 0x60, 0x60, 0x7C, 0x60, 0x60, 0x60, 0x00],
        'G' => [0x3C, 0x66, 0x60, 0x6E, 0x66, 0x66, 0x3E, 0x00],
        'H' => [0x66, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x66, 0x00],
        'I' => [0x3C, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00],
        'J' => [0x1E, 0x0C, 0x0C, 0x0C, 0x6C, 0x6C, 0x38, 0x00],
        'K' => [0x66, 0x6C, 0x78, 0x70, 0x78, 0x6C, 0x66, 0x00],
        'L' => [0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x7E, 0x00],
        'M' => [0x63, 0x77, 0x7F, 0x6B, 0x63, 0x63, 0x63, 0x00],
        'N' => [0x66, 0x76, 0x7E, 0x7E, 0x6E, 0x66, 0x66, 0x00],
        'O' => [0x3C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x00],
        'P' => [0x7C, 0x66, 0x66, 0x7C, 0x60, 0x60, 0x60, 0x00],
        'Q' => [0x3C, 0x66, 0x66, 0x66, 0x6A, 0x6C, 0x36, 0x00],
        'R' => [0x7C, 0x66, 0x66, 0x7C, 0x6C, 0x66, 0x66, 0x00],
        'S' => [0x3C, 0x66, 0x60, 0x3C, 0x06, 0x66, 0x3C, 0x00],
        'T' => [0x7E, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00],
        'U' => [0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x00],
        'V' => [0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x18, 0x00],
        'W' => [0x63, 0x63, 0x63, 0x6B, 0x7F, 0x77, 0x63, 0x00],
        'X' => [0x66, 0x66, 0x3C, 0x18, 0x3C, 0x66, 0x66, 0x00],
        'Y' => [0x66, 0x66, 0x66, 0x3C, 0x18, 0x18, 0x18, 0x00],
        'Z' => [0x7E, 0x06, 0x0C, 0x18, 0x30, 0x60, 0x7E, 0x00],
        '[' => [0x3C, 0x30, 0x30, 0x30, 0x30, 0x30, 0x3C, 0x00],
        ']' => [0x3C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x3C, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x7E, 0x00],
        'a' => [0x00, 0x00, 0x3C, 0x06, 0x3E, 0x66, 0x3E, 0x00],
        'b' => [0x60, 0x60, 0x7C, 0x66, 0x66, 0x66, 0x7C, 0x00],
        'c' => [0x00, 0x00, 0x3C, 0x60, 0x60, 0x60, 0x3C, 0x00],
        'd' => [0x06, 0x06, 0x3E, 0x66, 0x66, 0x66, 0x3E, 0x00],
        'e' => [0x00, 0x00, 0x3C, 0x66, 0x7E, 0x60, 0x3C, 0x00],
        'f' => [0x1C, 0x30, 0x7C, 0x30, 0x30, 0x30, 0x30, 0x00],
        'g' => [0x00, 0x00, 0x3E, 0x66, 0x66, 0x3E, 0x06, 0x3C],
        'h' => [0x60, 0x60, 0x7C, 0x66, 0x66, 0x66, 0x66, 0x00],
        'i' => [0x18, 0x00, 0x38, 0x18, 0x18, 0x18, 0x3C, 0x00],
        'j' => [0x0C, 0x00, 0x1C, 0x0C, 0x0C, 0x6C, 0x38, 0x00],
        'k' => [0x60, 0x60, 0x66, 0x6C, 0x78, 0x6C, 0x66, 0x00],
        'l' => [0x38, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00],
        'm' => [0x00, 0x00, 0x66, 0x7F, 0x6B, 0x63, 0x63, 0x00],
        'n' => [0x00, 0x00, 0x7C, 0x66, 0x66, 0x66, 0x66, 0x00],
        'o' => [0x00, 0x00, 0x3C, 0x66, 0x66, 0x66, 0x3C, 0x00],
        'p' => [0x00, 0x00, 0x7C, 0x66, 0x66, 0x7C, 0x60, 0x60],
        'q' => [0x00, 0x00, 0x3E, 0x66, 0x66, 0x3E, 0x06, 0x06],
        'r' => [0x00, 0x00, 0x7C, 0x66, 0x60, 0x60, 0x60, 0x00],
        's' => [0x00, 0x00, 0x3E, 0x60, 0x3C, 0x06, 0x7C, 0x00],
        't' => [0x30, 0x30, 0x7C, 0x30, 0x30, 0x30, 0x1C, 0x00],
        'u' => [0x00, 0x00, 0x66, 0x66, 0x66, 0x66, 0x3E, 0x00],
        'v' => [0x00, 0x00, 0x66, 0x66, 0x66, 0x3C, 0x18, 0x00],
        'w' => [0x00, 0x00, 0x63, 0x63, 0x6B, 0x7F, 0x36, 0x00],
        'x' => [0x00, 0x00, 0x66, 0x3C, 0x18, 0x3C, 0x66, 0x00],
        'y' => [0x00, 0x00, 0x66, 0x66, 0x66, 0x3E, 0x06, 0x3C],
        'z' => [0x00, 0x00, 0x7E, 0x0C, 0x18, 0x30, 0x7E, 0x00],
        '|' => [0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00],
        _ => [0x3C, 0x66, 0x06, 0x0C, 0x18, 0x00, 0x18, 0x00],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qa_overlay_renders_non_empty_hud_safely_on_small_and_standard_frames() {
        let samples = [10.0, 16.5, 22.0, 35.0, 14.2];
        let telemetry = QaOverlayTelemetry {
            model_name: "YYB_Miku_10th.pmx",
            adapter: "AMD Radeon (Vulkan)",
            msaa_samples: 4,
            frame: 30,
            total_frames: 150,
            instant_fps: 45.0,
            avg_fps: 40.0,
            total_ms_avg: 25.0,
            total_ms_p95: 35.0,
            vmd_ms: 0.12,
            fk_ik_ms: 0.45,
            phys_ms: 18.2,
            render_ms: 6.23,
            rigid_body_count: 120,
            joint_count: 118,
            max_drift: 1.25,
            locked_stretch: 0.85,
            nan_count: 0,
            exploded_frames: 0,
            recent_frame_ms: &samples,
        };

        // Standard 512x512 frame: must draw non-zero HUD pixels.
        let mut standard = vec![0u8; 512 * 512 * 4];
        draw_qa_overlay(&mut standard, 512, 512, &telemetry);
        assert!(
            standard.chunks_exact(4).any(|p| p != [0, 0, 0, 0]),
            "standard 512x512 frame should have non-empty HUD pixels"
        );

        // Small frames (0x0, 12x12, 64x64): must never panic.
        let mut zero = Vec::new();
        draw_qa_overlay(&mut zero, 0, 0, &telemetry);

        let mut tiny = vec![0u8; 12 * 12 * 4];
        draw_qa_overlay(&mut tiny, 12, 12, &telemetry);

        let mut small = vec![0u8; 64 * 64 * 4];
        draw_qa_overlay(&mut small, 64, 64, &telemetry);
        assert!(
            small.chunks_exact(4).any(|p| p != [0, 0, 0, 0]),
            "64x64 frame should still draw clipped HUD safely"
        );
    }
}
