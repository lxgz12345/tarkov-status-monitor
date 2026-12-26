//! GPUI 桌面界面入口。

mod main_view;
mod settings_view;
mod shared;
mod theme;

pub use main_view::MainView;

use std::sync::{Arc, OnceLock};

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use image::RgbaImage;

pub const WINDOW_TITLE: &str = "逃离塔科夫 更新状态监控";

/// 运行时的窗口图标与嵌入 EXE 的图标来自同一份 EXE 资源。
pub(crate) fn app_icon() -> Option<Arc<RgbaImage>> {
    static ICON: OnceLock<Option<Arc<RgbaImage>>> = OnceLock::new();
    ICON.get_or_init(|| {
        image::load_from_memory(include_bytes!("../../resources/icon.png"))
            .ok()
            .map(|image| Arc::new(image.to_rgba8()))
    })
    .clone()
}

fn apply_theme(cx: &mut App) {
    // 先切换深色模式，再在第二次 update 中改色；否则模式加载会覆盖同一次的颜色修改。
    Theme::update(cx, |theme| {
        theme.mode = ThemeMode::Dark;
        theme.font_family = theme::FONT_FAMILY.into();
        theme.font_size = theme::BASE_FONT_SIZE;
        theme.radius = px(8.);
        theme.radius_lg = px(12.);
    });
    Theme::update(cx, |t| {
        let accent: Hsla = rgb(theme::ACCENT_HEX).into();
        let accent_hover: Hsla = rgb(theme::ACCENT_HOVER_HEX).into();
        let accent_active: Hsla = rgb(theme::ACCENT_ACTIVE_HEX).into();
        let accent_foreground: Hsla = rgb(0x1a1206).into();
        t.colors.primary = accent;
        t.colors.primary_hover = accent_hover;
        t.colors.primary_active = accent_active;
        t.colors.primary_foreground = accent_foreground;
        t.colors.button_primary = accent;
        t.colors.button_primary_hover = accent_hover;
        t.colors.button_primary_active = accent_active;
        t.colors.button_primary_foreground = accent_foreground;
        t.colors.ring = accent;
    });
}

/// 启动 GPUI 桌面应用。调用后进入事件循环并阻塞到窗口关闭。
pub fn run() {
    application().with_assets(assets::Assets).run(|cx| {
        init(cx);
        apply_theme(cx);

        // 显式使用靠左上角的小坐标：GPUI 创建窗口前读到的显示信息在部分
        // Windows DPI 环境下尚未按当前缩放更新，用它居中会让窗口跑到屏幕外。
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(40.), px(20.)),
                size: size(px(440.), px(600.)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some(WINDOW_TITLE.into()),
                ..Default::default()
            }),
            window_min_size: Some(size(px(400.), px(540.))),
            app_id: Some("tarkov-status-monitor".to_string()),
            icon: app_icon(),
            ..Default::default()
        };

        open_window(options, cx, |window, cx| {
            cx.new(|cx| MainView::new(window, cx))
        })
        .detach_and_log_err(cx);
    });
}
