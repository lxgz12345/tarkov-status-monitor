use std::collections::HashMap;
use std::time::{Duration, Instant};

use chrono::Local;
use gpui_kit::base::Link;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Entity, FontWeight, IntoElement, ParentElement, Render, Rgba, Role, Styled, Task,
    Window, div, px,
};

use super::settings_view::SettingsView;
use super::shared::{Notice, ReminderReport, excerpt};
use super::theme::PALETTE;
use crate::monitor;
use crate::notify::{Notification, Notifier, build_http_client};
use crate::settings::{ConfigStore, Settings};
use crate::sound;
use crate::status::{ServiceStatus, fetch_services};

const OPEN_SOURCE_URL: &str = "https://github.com/lxgz12345/tarkov-status-monitor";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Checking,
    Waiting,
    Notifying,
    Completed,
    Stopped,
}

impl Phase {
    fn is_active(self) -> bool {
        matches!(self, Self::Checking | Self::Waiting | Self::Notifying)
    }

    fn can_stop(self) -> bool {
        matches!(self, Self::Checking | Self::Waiting)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Services,
    Settings,
    About,
}

struct FooterContent {
    summary: String,
    summary_color: Rgba,
    left_detail: String,
    right_detail: String,
    right_color: Rgba,
    error_detail: Option<String>,
}

/// 简洁的主窗口：服务状态标签只显示结果，设置表单直接放在另一个标签页。
pub struct MainView {
    base_settings: Settings,
    phase: Phase,
    generation: u64,
    check_count: u64,
    services: Vec<ServiceStatus>,
    last_checked_at: Option<String>,
    completed_at: Option<String>,
    next_check_at: Option<Instant>,
    last_error: Option<String>,
    last_report: Option<ReminderReport>,
    notice: Option<Notice>,
    active_interval_seconds: u32,
    active_notify_count: usize,
    active_tab: Tab,
    settings: Entity<SettingsView>,
    monitor_task: Option<Task<()>>,
}

impl MainView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = ConfigStore::default();
        let (settings, load_error) = match store.load() {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(error)),
        };
        let main_weak = cx.weak_entity();
        let settings_view = cx.new(|cx| SettingsView::new(window, cx, main_weak));

        let mut view = Self {
            active_interval_seconds: settings.interval_seconds,
            active_notify_count: settings.notify.len(),
            base_settings: settings,
            phase: Phase::Idle,
            generation: 0,
            check_count: 0,
            services: Vec::new(),
            last_checked_at: None,
            completed_at: None,
            next_check_at: None,
            last_error: None,
            last_report: None,
            notice: None,
            active_tab: Tab::Services,
            settings: settings_view,
            monitor_task: None,
        };

        if let Some(error) = load_error {
            view.notice = Some(Notice::error(format!("读取注册表配置失败：{error}")));
        } else {
            let settings = view.base_settings.clone();
            if let Err(error) = view.start_monitor_with_settings(settings, cx) {
                view.notice = Some(Notice::error(error));
            }
        }
        view
    }

    fn start_clicked(&mut self, cx: &mut Context<Self>) {
        if self.phase.is_active() {
            return;
        }
        let settings = match ConfigStore::default().load() {
            Ok(settings) => settings,
            Err(error) => {
                self.notice = Some(Notice::error(format!("读取注册表配置失败：{error}")));
                cx.notify();
                return;
            }
        };
        self.base_settings = settings.clone();
        match self.start_monitor_with_settings(settings, cx) {
            Ok(()) => self.notice = None,
            Err(error) => self.notice = Some(Notice::error(error)),
        }
        cx.notify();
    }

    fn stop_clicked(&mut self, cx: &mut Context<Self>) {
        if !self.phase.can_stop() {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        self.monitor_task = None;
        self.phase = Phase::Stopped;
        self.next_check_at = None;
        self.notice = None;
        cx.notify();
    }

    fn action_clicked(&mut self, cx: &mut Context<Self>) {
        if self.phase.can_stop() {
            self.stop_clicked(cx);
        } else if !self.phase.is_active() {
            self.start_clicked(cx);
        }
    }

    fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.active_tab = tab;
        cx.notify();
    }

    /// 设置窗口保存成功后，主窗口读取新的注册表配置并刷新摘要。
    /// 若监控正在运行，当前这一轮仍使用启动时的快照，需重新检查后应用新设置。
    pub(super) fn on_settings_saved(&mut self, cx: &mut Context<Self>) {
        match ConfigStore::default().load() {
            Ok(settings) => {
                let was_active = self.phase.is_active();
                self.base_settings = settings;
                self.notice = Some(if was_active {
                    Notice::warning("设置已更新 · 重新检查后生效")
                } else {
                    Notice::success("设置已保存")
                });
            }
            Err(error) => {
                self.notice = Some(Notice::error(format!("读取注册表配置失败：{error}")));
            }
        }
        cx.notify();
    }

    fn start_monitor_with_settings(
        &mut self,
        settings: Settings,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let notifier =
            Notifier::from_settings(&settings).map_err(|error| format!("无法开始监控：{error}"))?;
        let client =
            build_http_client().map_err(|error| format!("无法初始化 HTTP 客户端：{error}"))?;
        let api_url = monitor::resolved_status_url();
        let interval = Duration::from_secs(u64::from(settings.interval_seconds));

        let generation = self.generation.wrapping_add(1);
        self.generation = generation;
        self.phase = Phase::Checking;
        self.check_count = 0;
        self.services.clear();
        self.last_checked_at = None;
        self.completed_at = None;
        self.next_check_at = None;
        self.last_error = None;
        self.last_report = None;
        self.active_interval_seconds = settings.interval_seconds;
        self.active_notify_count = settings.notify.len();

        let task = cx.spawn(async move |this, cx| {
            let mut last_status: HashMap<String, i64> = HashMap::new();
            let mut check_number: u64 = 0;

            loop {
                check_number += 1;
                let keep = this
                    .update(cx, |view, cx| {
                        if view.generation != generation {
                            return false;
                        }
                        view.check_count = check_number;
                        view.phase = Phase::Checking;
                        view.next_check_at = None;
                        view.last_error = None;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }

                let fetch_client = client.clone();
                let fetch_url = api_url.clone();
                let fetched = cx
                    .background_spawn(async move { fetch_services(&fetch_client, &fetch_url) })
                    .await;
                let next_deadline: Instant;

                match fetched {
                    Ok(services) => {
                        let now = Local::now();
                        let normal = crate::monitor::all_normal(&services);
                        let mut recovered = false;
                        for service in &services {
                            if let Some(previous) =
                                last_status.insert(service.name.clone(), service.status)
                                && previous != 0
                                && service.status == 0
                            {
                                recovered = true;
                            }
                        }

                        if normal {
                            let short_time = now.format("%H:%M:%S").to_string();
                            let full_time = now.format("%Y-%m-%d %H:%M:%S").to_string();
                            let notification =
                                Notification::completion(now, check_number, services.clone());
                            let keep = this
                                .update(cx, |view, cx| {
                                    if view.generation != generation {
                                        return false;
                                    }
                                    view.services = services;
                                    view.last_checked_at = Some(short_time);
                                    view.completed_at = Some(full_time);
                                    view.phase = Phase::Notifying;
                                    view.next_check_at = None;
                                    view.last_error = None;
                                    cx.notify();
                                    true
                                })
                                .unwrap_or(false);
                            if !keep {
                                break;
                            }
                            if recovered {
                                let _ = std::thread::spawn(sound::beep_recovered);
                            }

                            let started = Instant::now();
                            let notifier_for_send = notifier.clone();
                            let outcomes = cx
                                .background_spawn(
                                    async move { notifier_for_send.send(&notification) },
                                )
                                .await;
                            let elapsed_ms = started.elapsed().as_millis();
                            let report =
                                ReminderReport::from_outcomes("完成提醒", elapsed_ms, outcomes);
                            let total = report.outcomes.len();
                            let _ = this.update(cx, |view, cx| {
                                if view.generation != generation {
                                    return;
                                }
                                view.phase = Phase::Completed;
                                view.next_check_at = None;
                                view.last_report = if total > 0 { Some(report) } else { None };
                                cx.notify();
                            });
                            break;
                        } else {
                            let short_time = now.format("%H:%M:%S").to_string();
                            let deadline = Instant::now() + interval;
                            let keep = this
                                .update(cx, |view, cx| {
                                    if view.generation != generation {
                                        return false;
                                    }
                                    view.services = services;
                                    view.last_checked_at = Some(short_time);
                                    view.phase = Phase::Waiting;
                                    view.next_check_at = Some(deadline);
                                    view.last_error = None;
                                    cx.notify();
                                    true
                                })
                                .unwrap_or(false);
                            if !keep {
                                break;
                            }
                            if recovered {
                                let _ = std::thread::spawn(sound::beep_recovered);
                            }
                            next_deadline = deadline;
                        }
                    }
                    Err(error) => {
                        let short_time = Local::now().format("%H:%M:%S").to_string();
                        let deadline = Instant::now() + interval;
                        let keep = this
                            .update(cx, |view, cx| {
                                if view.generation != generation {
                                    return false;
                                }
                                view.last_checked_at = Some(short_time);
                                view.phase = Phase::Waiting;
                                view.next_check_at = Some(deadline);
                                view.last_error = Some(error);
                                cx.notify();
                                true
                            })
                            .unwrap_or(false);
                        if !keep {
                            break;
                        }
                        next_deadline = deadline;
                    }
                }

                loop {
                    let now = Instant::now();
                    if now >= next_deadline {
                        break;
                    }
                    let step = (next_deadline - now).min(Duration::from_millis(200));
                    cx.background_executor().timer(step).await;
                    let keep = this
                        .update(cx, |view, cx| {
                            if view.generation != generation {
                                return false;
                            }
                            cx.notify();
                            true
                        })
                        .unwrap_or(false);
                    if !keep {
                        return;
                    }
                }
            }
        });
        self.monitor_task = Some(task);
        Ok(())
    }

    fn remaining_seconds(&self) -> u64 {
        self.next_check_at
            .map(|deadline| {
                deadline
                    .saturating_duration_since(Instant::now())
                    .as_secs_f64()
                    .ceil() as u64
            })
            .unwrap_or(0)
    }

    fn footer_content(&self) -> FooterContent {
        let remaining = self.remaining_seconds();
        match self.phase {
            Phase::Idle => FooterContent {
                summary: "准备检查".to_string(),
                summary_color: PALETTE.text_muted,
                left_detail: String::new(),
                right_detail: String::new(),
                right_color: PALETTE.text_dim,
                error_detail: None,
            },
            Phase::Checking => FooterContent {
                summary: "正在检查服务状态…".to_string(),
                summary_color: PALETTE.accent,
                left_detail: format!("第 {} 次检查", self.check_count.max(1)),
                right_detail: format!("间隔 {} 秒", self.active_interval_seconds),
                right_color: PALETTE.text_dim,
                error_detail: None,
            },
            Phase::Waiting => {
                if let Some(error) = &self.last_error {
                    FooterContent {
                        summary: "检查失败，等待重试".to_string(),
                        summary_color: PALETTE.danger,
                        left_detail: self
                            .last_checked_at
                            .as_ref()
                            .map(|time| format!("第 {} 次检查 · {time}", self.check_count))
                            .unwrap_or_default(),
                        right_detail: format!("下次检查：{remaining} 秒后"),
                        right_color: PALETTE.text_dim,
                        error_detail: Some(excerpt(error, 110)),
                    }
                } else {
                    let abnormal = self
                        .services
                        .iter()
                        .filter(|service| service.status != 0)
                        .count();
                    FooterContent {
                        summary: format!("存在异常服务（{abnormal} 项），继续监控中"),
                        summary_color: PALETTE.danger,
                        left_detail: match &self.last_checked_at {
                            Some(time) => format!("第 {} 次检查 · {time}", self.check_count),
                            None => format!("第 {} 次检查", self.check_count),
                        },
                        right_detail: format!("下次检查：{remaining} 秒后"),
                        right_color: PALETTE.text_dim,
                        error_detail: None,
                    }
                }
            }
            Phase::Notifying => FooterContent {
                summary: "所有服务正常，正在同时发送提醒…".to_string(),
                summary_color: PALETTE.accent,
                left_detail: self
                    .completed_at
                    .as_ref()
                    .map(|time| format!("完成于 {time}"))
                    .unwrap_or_default(),
                right_detail: format!("{} 个通道并行", self.active_notify_count),
                right_color: PALETTE.text_dim,
                error_detail: None,
            },
            Phase::Completed => {
                let (right_detail, right_color) = match &self.last_report {
                    Some(report) if !report.outcomes.is_empty() => {
                        let total = report.outcomes.len();
                        let failures = report.failures();
                        if failures == 0 {
                            (
                                format!(
                                    "提醒 {total} 个通道已同时发送 · {:.2} 秒",
                                    report.elapsed_ms as f64 / 1000.0
                                ),
                                PALETTE.success,
                            )
                        } else {
                            (
                                format!(
                                    "提醒 {}/{} 成功 · {:.2} 秒",
                                    report.successes(),
                                    total,
                                    report.elapsed_ms as f64 / 1000.0
                                ),
                                PALETTE.danger,
                            )
                        }
                    }
                    _ => ("未启用完成提醒".to_string(), PALETTE.text_dim),
                };
                FooterContent {
                    summary: "所有服务正常！".to_string(),
                    summary_color: PALETTE.success,
                    left_detail: format!(
                        "完成于 {} · 共检查 {} 次",
                        self.completed_at.as_deref().unwrap_or("—"),
                        self.check_count
                    ),
                    right_detail,
                    right_color,
                    error_detail: None,
                }
            }
            Phase::Stopped => FooterContent {
                summary: "监控已停止".to_string(),
                summary_color: PALETTE.text_muted,
                left_detail: self
                    .last_checked_at
                    .as_ref()
                    .map(|time| format!("上次检查：{time}"))
                    .unwrap_or_default(),
                right_detail: String::new(),
                right_color: PALETTE.text_dim,
                error_detail: None,
            },
        }
    }

    fn render_title(&self) -> impl IntoElement {
        div()
            .flex_none()
            .w_full()
            .text_size(px(21.))
            .font_weight(FontWeight::BOLD)
            .text_color(PALETTE.text)
            .child("逃离塔科夫 更新状态监控")
    }

    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut tabs = h_flex().flex_none().w_full().items_end().gap(px(2.));
        for (id, label, tab) in [
            ("tab-services", "服务状态", Tab::Services),
            ("tab-settings", "设置", Tab::Settings),
            ("tab-about", "关于", Tab::About),
        ] {
            let selected = self.active_tab == tab;
            tabs = tabs.child(
                div()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(format!("标签页 {label}"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(32.))
                    .px(px(18.))
                    .rounded(px(3.))
                    .bg(if selected {
                        PALETTE.panel
                    } else {
                        PALETTE.header
                    })
                    .border_1()
                    .border_color(PALETTE.border)
                    .text_size(px(14.))
                    .text_color(if selected {
                        PALETTE.text
                    } else {
                        PALETTE.text_muted
                    })
                    .font_weight(if selected {
                        FontWeight::BOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .cursor_pointer()
                    .hover(|style| style.text_color(PALETTE.text))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_tab(tab, cx)))
                    .child(label),
            );
        }
        tabs
    }

    fn render_services_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .gap(px(8.))
            .p(px(12.))
            .bg(PALETTE.panel)
            .border_1()
            .border_color(PALETTE.border)
            .rounded(px(3.));

        if self.services.is_empty() {
            let message = if self.phase.is_active() {
                "正在检查服务状态…"
            } else {
                "暂无服务状态"
            };
            panel = panel.child(
                v_flex()
                    .flex_1()
                    .w_full()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(PALETTE.text_muted)
                            .child(message),
                    ),
            );
        } else {
            let rows: Vec<_> = self
                .services
                .iter()
                .map(render_service_row)
                .collect::<Vec<_>>();
            panel = panel.child(
                div()
                    .id("services-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(v_flex().w_full().gap(px(2.)).children(rows)),
            );
        }

        let content = self.footer_content();
        let mut footer = v_flex().flex_none().w_full().gap(px(4.));
        let mut top = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(content.summary_color)
                    .child(content.summary),
            );

        let action_label = if self.phase.can_stop() {
            Some("停止")
        } else if !self.phase.is_active() {
            Some(if self.phase == Phase::Idle {
                "开始检查"
            } else {
                "重新检查"
            })
        } else {
            None
        };
        if let Some(label) = action_label {
            top = top.child(
                div()
                    .id("main-action")
                    .role(Role::Button)
                    .aria_label(label)
                    .flex_none()
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(4.))
                    .text_size(px(12.))
                    .text_color(PALETTE.accent)
                    .cursor_pointer()
                    .hover(|style| style.bg(PALETTE.accent_soft))
                    .on_click(cx.listener(|this, _, _, cx| this.action_clicked(cx)))
                    .child(label),
            );
        }
        footer = footer.child(top);

        if !content.left_detail.is_empty() || !content.right_detail.is_empty() {
            footer = footer.child(
                h_flex()
                    .w_full()
                    .items_start()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.))
                            .text_color(PALETTE.text_dim)
                            .child(content.left_detail),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(content.right_color)
                            .child(content.right_detail),
                    ),
            );
        }
        if let Some(error) = content.error_detail {
            footer = footer.child(
                div()
                    .w_full()
                    .text_size(px(11.))
                    .text_color(PALETTE.danger)
                    .child(error),
            );
        }
        if let Some(notice) = &self.notice {
            let color = notice.kind.colors().0;
            footer = footer.child(
                div()
                    .w_full()
                    .text_size(px(11.))
                    .text_color(color)
                    .child(excerpt(&notice.text, 110)),
            );
        }

        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .gap(px(10.))
            .child(panel)
            .child(footer)
    }

    fn render_tab_content(&self, cx: &mut Context<Self>) -> impl IntoElement {
        match self.active_tab {
            Tab::Services => self.render_services_page(cx).into_any_element(),
            Tab::Settings => div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(self.settings.clone())
                .into_any_element(),
            Tab::About => self.render_about_page().into_any_element(),
        }
    }

    fn render_about_page(&self) -> impl IntoElement {
        let url = "https://status.escapefromtarkov.com";
        v_flex()
            .id("about-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .gap(px(11.))
            .p(px(16.))
            .rounded(px(3.))
            .bg(PALETTE.panel)
            .border_1()
            .border_color(PALETTE.border)
            .text_color(PALETTE.text)
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child("关于本软件"),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(PALETTE.text_muted)
                    .child("本软件由 DeepSeek-V4.1-Flash-1214 制作。"),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .flex_wrap()
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(PALETTE.text_muted)
                            .child("数据来源："),
                    )
                    .child(
                        Link::new("about-data-source")
                            .href(url)
                            .open_with(|href, _, _, cx| cx.open_url(href))
                            .text_size(px(13.))
                            .text_color(PALETTE.info)
                            .underline()
                            .cursor_pointer()
                            .child(url),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .text_size(px(13.))
                    .text_color(PALETTE.text_muted)
                    .child("官网状态更新有延迟（数分钟到数小时不等）。"),
            )
            .child(
                div()
                    .w_full()
                    .text_size(px(13.))
                    .text_color(PALETTE.text_muted)
                    .child("因此，本软件通常用于正在玩其他游戏、不方便登录游戏时查看服务状态。"),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .flex_wrap()
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(PALETTE.text_muted)
                            .child("开源地址："),
                    )
                    .child(
                        Link::new("about-open-source")
                            .href(OPEN_SOURCE_URL)
                            .open_with(|href, _, _, cx| cx.open_url(href))
                            .text_size(px(13.))
                            .text_color(PALETTE.info)
                            .underline()
                            .cursor_pointer()
                            .child(OPEN_SOURCE_URL),
                    ),
            )
    }
}

impl Render for MainView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(PALETTE.window)
            .text_color(PALETTE.text)
            .text_size(px(14.))
            .gap(px(10.))
            .p(px(16.))
            .child(self.render_title())
            .child(self.render_tabs(cx))
            .child(self.render_tab_content(cx))
    }
}

fn render_service_row(service: &ServiceStatus) -> impl IntoElement {
    let normal = service.status == 0;
    let color = if normal {
        PALETTE.success
    } else {
        PALETTE.danger
    };
    h_flex()
        .w_full()
        .items_center()
        .gap(px(12.))
        .h(px(34.))
        .px(px(2.))
        .child(
            div()
                .flex_none()
                .w(px(21.))
                .h(px(21.))
                .rounded(px(5.))
                .bg(if normal {
                    PALETTE.success_soft
                } else {
                    PALETTE.danger_soft
                })
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(color)
                        .child(if normal { "✓" } else { "✕" }),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(14.))
                .text_color(PALETTE.text)
                .child(service.name.clone()),
        )
        .child(
            div()
                .flex_none()
                .text_size(px(13.))
                .text_color(if normal {
                    PALETTE.success
                } else {
                    PALETTE.danger
                })
                .child(if normal { "正常" } else { "异常" }),
        )
}
