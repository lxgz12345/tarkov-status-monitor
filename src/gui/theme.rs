//! 简洁的深色折衷配色：主窗口接近 Qt Fusion 暗色，强调色沿用 EXE 图标的暖金色。

use gpui_kit::{Pixels, Rgba, px};

pub const FONT_FAMILY: &str = "Microsoft YaHei UI";
pub const BASE_FONT_SIZE: Pixels = px(14.);

const fn rgb(hex: u32) -> Rgba {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

const fn rgba(hex: u32) -> Rgba {
    Rgba {
        r: ((hex >> 24) & 0xff) as f32 / 255.0,
        g: ((hex >> 16) & 0xff) as f32 / 255.0,
        b: ((hex >> 8) & 0xff) as f32 / 255.0,
        a: (hex & 0xff) as f32 / 255.0,
    }
}

pub const ACCENT_HEX: u32 = 0xe2aa4f;
pub const ACCENT_HOVER_HEX: u32 = 0xefba61;
pub const ACCENT_ACTIVE_HEX: u32 = 0xc9923f;

#[derive(Clone, Copy)]
pub struct Palette {
    pub window: Rgba,
    pub header: Rgba,
    pub panel: Rgba,
    pub panel_alt: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
    pub text_dim: Rgba,
    pub accent: Rgba,
    pub accent_soft: Rgba,
    pub accent_border: Rgba,
    pub success: Rgba,
    pub success_soft: Rgba,
    pub success_border: Rgba,
    pub danger: Rgba,
    pub danger_soft: Rgba,
    pub danger_border: Rgba,
    pub info: Rgba,
    pub info_soft: Rgba,
    pub info_border: Rgba,
}

pub const PALETTE: Palette = Palette {
    window: rgb(0x1b1d20),
    header: rgb(0x202226),
    panel: rgb(0x232529),
    panel_alt: rgb(0x191b1e),
    border: rgb(0x3d4148),
    text: rgb(0xf1f3f5),
    text_muted: rgb(0xa9afb8),
    text_dim: rgb(0x7e858f),
    accent: rgb(ACCENT_HEX),
    accent_soft: rgba(0xe2aa4f22),
    accent_border: rgba(0xe2aa4f66),
    success: rgb(0x4fca92),
    success_soft: rgba(0x4fca9222),
    success_border: rgba(0x4fca9255),
    danger: rgb(0xf06f77),
    danger_soft: rgba(0xf06f7722),
    danger_border: rgba(0xf06f7755),
    info: rgb(0x72aeea),
    info_soft: rgba(0x72aeea22),
    info_border: rgba(0x72aeea55),
};

pub const SMALL_RADIUS: Pixels = px(8.);
