//! 卡片渲染：微信会话列表风格
//!
//! 两遍渲染：内容（文字/头像）画在不透明的 32bppRGB 位图上，避免 GDI+ 在带 alpha
//! 的位图上绘制文字时把 alpha 吞掉；圆角与阴影单独画成 alpha 蒙版，最后合成。

use crate::gdiplus::*;

pub const SHADOW: i32 = 14; // 阴影留白
pub const AVATAR: f32 = 48.0;

// 微信配色
pub const C_NAME: (u8, u8, u8) = (25, 25, 25);
pub const C_MSG: (u8, u8, u8) = (154, 154, 159);
pub const C_TIME: (u8, u8, u8) = (178, 178, 178);
pub const C_RED: (u8, u8, u8) = (250, 81, 81);
pub const C_GREEN: (u8, u8, u8) = (7, 193, 96);

pub const FALLBACK_COLORS: [(u8, u8, u8); 10] = [
    (0x4A, 0x90, 0xD9), (0x7B, 0x68, 0xEE), (0xE0, 0x66, 0x66), (0xD9, 0xA4, 0x41),
    (0x3F, 0xAE, 0x7A), (0x4F, 0xB3, 0xC4), (0xC7, 0x65, 0x65), (0x5B, 0x6E, 0xE1),
    (0x2F, 0xA3, 0xA0), (0xD9, 0x80, 0x3F),
];

#[derive(Clone, Debug, Default)]
pub struct Card {
    pub contact: String,
    pub message: String,
    pub time: String,
    pub unread: i32,
    pub avatar: Option<String>,
}

#[derive(Clone, Copy)]
pub struct CardStyle {
    pub width: i32,
    pub height: i32,
    pub radius: f32,
    pub avatar_radius: f32,
    /// 0 = 微信风格，1 = macOS 通知风格
    pub theme: i32,
}

/// 一套视觉参数，微信风 / macOS 风只换这里
struct Skin {
    bg: u32,
    border: u32,
    name: u32,
    msg: u32,
    time: u32,
    name_px: f32,
    msg_px: f32,
    time_px: f32,
    pad: f32,
    name_y: f32,
    msg_y: f32,
    avatar: f32,
    shadow_rgb: (u8, u8, u8),
    shadow_alpha: u8,
    shadow_spread: f32,
    badge_h: f32,
    badge_px: f32,
}

fn skin(theme: i32) -> Skin {
    if theme == 1 {
        // macOS 通知：无描边、带一点通透感、更柔和的大阴影、字号层级更弱
        Skin {
            bg: argb(255, 252, 252, 253),
            border: 0,
            name: rgb((28, 28, 30)),
            msg: rgb((108, 108, 112)),
            time: rgb((176, 176, 181)),
            name_px: 14.0,
            msg_px: 12.5,
            time_px: 11.0,
            pad: 16.0,
            name_y: 20.0,
            msg_y: 45.0,
            avatar: 44.0,
            shadow_rgb: (0, 0, 0),
            shadow_alpha: 3,
            shadow_spread: 1.1,
            badge_h: 17.0,
            badge_px: 9.5,
        }
    } else {
        Skin {
            bg: argb(255, 255, 255, 255),
            border: argb(18, 0, 0, 0),
            name: rgb(C_NAME),
            msg: rgb(C_MSG),
            time: rgb(C_TIME),
            name_px: 15.0,
            msg_px: 13.0,
            time_px: 12.0,
            pad: 14.0,
            name_y: 17.0,
            msg_y: 44.0,
            avatar: AVATAR,
            shadow_rgb: (15, 25, 6),
            shadow_alpha: 15,
            shadow_spread: 1.0,
            badge_h: 18.0,
            badge_px: 10.0,
        }
    }
}

pub fn crc32(s: &str) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for b in s.as_bytes() {
        crc ^= *b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn initial(contact: &str) -> String {
    for ch in contact.chars() {
        if ('\u{4e00}'..='\u{9fff}').contains(&ch) {
            return ch.to_string();
        }
    }
    for ch in contact.chars() {
        if !ch.is_whitespace() {
            return ch.to_uppercase().to_string();
        }
    }
    "微".to_string()
}

fn rgb(c: (u8, u8, u8)) -> u32 {
    argb(255, c.0, c.1, c.2)
}

/// 画一张卡片，返回预乘 alpha 的位图（可直接送 UpdateLayeredWindow）
pub fn render(gp_family: &FontFamily, style: CardStyle, card: &Card, hover: bool) -> Option<Bitmap> {
    let bw = style.width;
    let bh = style.height;
    let w = (bw + 2 * SHADOW) as u32;
    let h = (bh + 2 * SHADOW) as u32;
    let m = SHADOW as f32;
    let sk = skin(style.theme);

    let content = Bitmap::new_rgb(w, h)?;
    let body = Path::rounded_rect(m, m, bw as f32, bh as f32, style.radius)?;

    // ---- 卡片底
    let white = Brush::solid(sk.bg)?;
    content.fill_path(&white, &body);

    let pad = sk.pad;
    // 卡片变矮时头像跟着缩，保证上下留白一致
    let av = (bh as f32 - pad * 2.0).clamp(30.0, sk.avatar);
    let ax = m + pad;
    let ay = m + (bh as f32 - av) / 2.0;

    // ---- 头像
    let av_path = Path::rounded_rect(ax, ay, av, av, style.avatar_radius)?;
    content.clip_path(&av_path);
    let mut drew = false;
    if let Some(p) = &card.avatar {
        if let Some(img) = Image::from_file(p) {
            drew = content.draw_image_cover(&img, ax, ay, av, av);
        }
    }
    if !drew {
        let color = if card.contact == "微信" || card.contact == "WeChat" {
            C_GREEN
        } else {
            FALLBACK_COLORS[(crc32(&card.contact) as usize) % FALLBACK_COLORS.len()]
        };
        let fb = Brush::solid(rgb(color))?;
        content.fill_path(&fb, &av_path);
        if let Some(font) = make_font(gp_family, 20.0, true) {
            let fmt = StringFormat::new(STRING_ALIGN_CENTER, STRING_LINE_ALIGN_CENTER, 0)?;
            let tb = Brush::solid(argb(255, 255, 255, 255))?;
            content.draw_text(&initial(&card.contact), &font,
                              RectF::new(ax, ay + 1.0, av, av), &fmt, &tb);
        }
    }
    content.reset_clip();

    // ---- 未读角标
    let unread = card.unread.max(0);
    if unread > 0 {
        let txt = if unread < 100 { unread.to_string() } else { "99+".to_string() };
        if let Some(font) = make_font(gp_family, sk.badge_px, true) {
            let fmt = StringFormat::new(STRING_ALIGN_CENTER, STRING_LINE_ALIGN_CENTER, 0)?;
            let probe = content.measure_text(&txt, &font, RectF::new(0.0, 0.0, 60.0, 18.0), &fmt);
            let bwd = (probe.w.ceil() + 10.0).max(sk.badge_h);
            let bh2 = sk.badge_h;
            let bx = ax + av - bwd / 2.0 - 4.0;
            let by = ay - 5.0;
            if let Some(bp) = Path::rounded_rect(bx, by, bwd, bh2, bh2 / 2.0) {
                let red = Brush::solid(rgb(C_RED))?;
                content.fill_path(&red, &bp);
            }
            let wt = Brush::solid(argb(255, 255, 255, 255))?;
            content.draw_text(&txt, &font, RectF::new(bx, by, bwd, bh2), &fmt, &wt);
        }
    }

    // ---- 姓名 / 时间 / 消息
    let tx = ax + av + 12.0;
    // 两行文字（姓名 + 消息）在卡片里垂直居中，改高度不会顶到边
    let name_y = ((bh as f32 - 36.0) / 2.0).max(4.0);
    let msg_y = name_y + 22.0;
    let right = m + bw as f32 - pad;
    if let Some(font) = make_font(gp_family, sk.name_px, true) {
        let fmt = StringFormat::new(STRING_ALIGN_NEAR, STRING_LINE_ALIGN_CENTER, STRING_TRIMMING_ELLIPSIS_WORD)?;
        let nb = Brush::solid(sk.name)?;
        content.draw_text(&card.contact, &font, RectF::new(tx, m + name_y, right - tx - 58.0, 22.0), &fmt, &nb);
    }
    if hover {
        if let Some(xfont) = make_font(gp_family, 16.0, false) {
            let xfmt = StringFormat::new(STRING_ALIGN_CENTER, STRING_LINE_ALIGN_CENTER, 0)?;
            let xb = Brush::solid(rgb((191, 191, 191)))?;
            content.draw_text("×", &xfont, RectF::new(right - 18.0, m + name_y + 2.0, 18.0, 20.0), &xfmt, &xb);
        }
    } else if !card.time.is_empty() {
        if let Some(tfont) = make_font(gp_family, sk.time_px, false) {
            let tfmt = StringFormat::new(STRING_ALIGN_FAR, STRING_LINE_ALIGN_CENTER, 0)?;
            let tb = Brush::solid(sk.time)?;
            content.draw_text(&card.time, &tfont,
                              RectF::new(right - 58.0, m + name_y + 2.0, 58.0, 18.0), &tfmt, &tb);
        }
    }
    if let Some(mfont) = make_font(gp_family, sk.msg_px, false) {
        let mfmt = StringFormat::new(STRING_ALIGN_NEAR, STRING_LINE_ALIGN_NEAR, STRING_TRIMMING_ELLIPSIS_WORD)?;
        let mb = Brush::solid(sk.msg)?;
        let msg = if card.message.is_empty() { "[新消息]".to_string() } else { card.message.clone() };
        let mh = (bh as f32 - msg_y - 8.0).clamp(16.0, 40.0);
        content.draw_text(&msg, &mfont, RectF::new(tx, m + msg_y, right - tx, mh), &mfmt, &mb);
    }

    // ---- 描边（macOS 风格不画）
    if sk.border != 0 {
        if let Some(border) = Pen::new(sk.border, 1.0) {
            content.draw_path(&border, &body);
        }
    }

    // ---- alpha 蒙版：阴影 + 卡片本体（2 倍超采样后再缩小，圆角和阴影边缘更顺滑）
    const SS: f32 = 2.0;
    let mask_big = Bitmap::new((w as f32 * SS) as u32, (h as f32 * SS) as u32)?;
    let shadow_brush = Brush::solid(argb(
        sk.shadow_alpha,
        sk.shadow_rgb.0,
        sk.shadow_rgb.1,
        sk.shadow_rgb.2,
    ))?;
    let big_body = Path::rounded_rect(
        m * SS, m * SS, bw as f32 * SS, bh as f32 * SS, style.radius * SS,
    )?;
    for i in (1..=SHADOW).rev() {
        let fi = i as f32 * sk.shadow_spread;
        if let Some(p) = Path::rounded_rect(
            (m - fi * 0.5) * SS,
            (m - fi * 0.2) * SS,
            (bw as f32 + fi) * SS,
            (bh as f32 + fi * 0.9) * SS,
            (style.radius + fi * 0.4) * SS,
        ) {
            mask_big.fill_path(&shadow_brush, &p);
        }
    }
    let solid = Brush::solid(argb(255, 0, 0, 0))?;
    mask_big.fill_path(&solid, &big_body);
    let mask = mask_big.scale_to(w, h)?;

    Bitmap::compose(&content, &mask)
}

/// 消息是否会占两行（决定卡片要不要加高）
pub fn needs_two_lines(family: &FontFamily, text: &str, width: f32) -> bool {
    if text.is_empty() {
        return false;
    }
    let Some(probe) = Bitmap::new_rgb(8, 8) else { return false };
    let Some(font) = make_font(family, 13.0, false) else { return false };
    let Some(fmt) = StringFormat::new(STRING_ALIGN_NEAR, STRING_LINE_ALIGN_NEAR, 0) else { return false };
    let b = probe.measure_text(text, &font, RectF::new(0.0, 0.0, width, 200.0), &fmt);
    b.h > 22.0
}