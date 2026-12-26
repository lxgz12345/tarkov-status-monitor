use std::collections::BTreeMap;
use std::time::Instant;

use chrono::Local;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Entity, FontWeight, IntoElement, ParentElement, Rgba, SharedString, Styled,
    Subscription, Task, WeakEntity, Window, div, px,
};

use super::main_view::MainView;
use super::shared::{Notice, ReminderReport};
use super::theme::{self, PALETTE};
use crate::notify::{Notification, Notifier};
use crate::settings::{
    ConfigStore, MAX_INTERVAL_SECONDS, MIN_INTERVAL_SECONDS, NotifyMethod, Settings,
};

/// 主窗口“设置”标签页的内容：间隔、四种提醒方式以及测试提醒。
pub struct SettingsView {
    main: WeakEntity<MainView>,
    base_settings: Settings,
    notify_methods: Vec<NotifyMethod>,
    dirty: bool,

    interval_input: Entity<InputState>,
    webhook_url_input: Entity<InputState>,
    webhook_headers_input: Entity<InputState>,
    webhook_template_input: Entity<InputState>,
    sound_file_input: Entity<InputState>,
    serverchan_key_input: Entity<InputState>,
    _subscriptions: Vec<Subscription>,

    testing: bool,
    last_report: Option<ReminderReport>,
    notice: Option<Notice>,
    test_task: Option<Task<()>>,
}

impl SettingsView {
    pub(super) fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        main: WeakEntity<MainView>,
    ) -> Self {
        let store = ConfigStore::default();
        let (settings, load_error) = match store.load() {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(error)),
        };

        let interval_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings.interval_seconds.to_string())
                .placeholder("60")
        });
        let webhook_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings.webhook_url.clone().unwrap_or_default())
                .placeholder("https://example.com/hook")
        });
        let webhook_headers_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(if settings.webhook_headers.is_empty() {
                    String::new()
                } else {
                    serde_json::to_string(&settings.webhook_headers).unwrap_or_default()
                })
                .placeholder(r#"{"Authorization":"Bearer ..."}"#)
        });
        let webhook_template_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings.webhook_body_template.clone().unwrap_or_default())
                .placeholder(r#"{"text":"{{title}}\n{{message}}"}"#)
        });
        let sound_file_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(
                    settings
                        .sound_file
                        .as_ref()
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                )
                .placeholder(r"例如：C:\Windows\Media\notify.wav")
        });
        let serverchan_key_input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("留空保持已保存 Key；输入 none 清除")
        });

        let mut view = Self {
            main,
            notify_methods: settings.notify.clone(),
            base_settings: settings,
            dirty: false,
            interval_input,
            webhook_url_input,
            webhook_headers_input,
            webhook_template_input,
            sound_file_input,
            serverchan_key_input,
            _subscriptions: Vec::new(),
            testing: false,
            last_report: None,
            notice: load_error.map(|error| Notice::error(format!("读取注册表配置失败：{error}"))),
            test_task: None,
        };

        let subscriptions = [
            &view.interval_input,
            &view.webhook_url_input,
            &view.webhook_headers_input,
            &view.webhook_template_input,
            &view.sound_file_input,
            &view.serverchan_key_input,
        ]
        .into_iter()
        .map(|input| {
            cx.subscribe_in(input, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.dirty = true;
                    this.notice = None;
                    cx.notify();
                }
            })
        })
        .collect();
        view._subscriptions = subscriptions;
        view
    }

    fn channel_enabled(&self, method: NotifyMethod) -> bool {
        self.notify_methods.contains(&method)
    }

    fn set_channel(&mut self, method: NotifyMethod, enabled: bool, cx: &mut Context<Self>) {
        if enabled {
            if !self.notify_methods.contains(&method) {
                self.notify_methods.push(method);
                self.notify_methods.sort();
            }
        } else {
            self.notify_methods.retain(|candidate| *candidate != method);
        }
        self.dirty = true;
        self.notice = None;
        cx.notify();
    }

    fn draft_settings(&self, cx: &gpui_kit::App) -> Result<Settings, String> {
        let interval_text = self.interval_input.read(cx).value().trim().to_string();
        let interval = interval_text.parse::<u32>().map_err(|_| {
            format!("检查间隔必须是 {MIN_INTERVAL_SECONDS} 到 {MAX_INTERVAL_SECONDS} 之间的整数")
        })?;

        let mut draft = self.base_settings.clone();
        draft.interval_seconds = interval;
        draft.notify = self.notify_methods.clone();
        draft.webhook_url = clearable_text(self.webhook_url_input.read(cx).value().as_ref());
        let headers_text = self.webhook_headers_input.read(cx).value();
        draft.webhook_headers = if is_clear_value(headers_text.as_ref()) {
            BTreeMap::new()
        } else {
            serde_json::from_str::<BTreeMap<String, String>>(headers_text.trim())
                .map_err(|error| format!("附加请求头不是合法的 JSON 字符串对象：{error}"))?
        };
        let template_text = self.webhook_template_input.read(cx).value();
        draft.webhook_body_template = if is_clear_value(template_text.as_ref()) {
            None
        } else {
            Some(template_text.to_string())
        };
        draft.sound_file = clearable_text(self.sound_file_input.read(cx).value().as_ref())
            .map(std::path::PathBuf::from);

        let key_text = self
            .serverchan_key_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if !key_text.is_empty() {
            draft.serverchan_send_key = if key_text.eq_ignore_ascii_case("none") {
                None
            } else {
                Some(key_text)
            };
        }

        draft.validate()?;
        Ok(draft)
    }

    fn persist_draft(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Settings, String> {
        let key_input_has_text = !self.serverchan_key_input.read(cx).value().trim().is_empty();
        let draft = self.draft_settings(cx)?;
        ConfigStore::default().save(&draft)?;
        self.base_settings = draft.clone();
        self.dirty = false;
        if key_input_has_text {
            self.serverchan_key_input.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
        }
        if let Some(main) = self.main.upgrade() {
            main.update(cx, |main, cx| main.on_settings_saved(cx));
        }
        Ok(draft)
    }

    fn save_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.testing {
            return;
        }
        match self.persist_draft(window, cx) {
            Ok(settings) => {
                self.notice = Some(match Notifier::from_settings(&settings) {
                    Ok(_) => Notice::success("设置已保存到注册表"),
                    Err(error) => {
                        Notice::warning(format!("设置已保存，但提醒配置尚未就绪：{error}"))
                    }
                });
            }
            Err(error) => self.notice = Some(Notice::error(error)),
        }
        cx.notify();
    }

    fn test_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.testing {
            return;
        }
        let settings = match self.persist_draft(window, cx) {
            Ok(settings) => settings,
            Err(error) => {
                self.notice = Some(Notice::error(error));
                cx.notify();
                return;
            }
        };
        let notifier = match Notifier::from_settings(&settings) {
            Ok(notifier) => notifier,
            Err(error) => {
                self.notice = Some(Notice::error(error));
                cx.notify();
                return;
            }
        };
        if notifier.channels().is_empty() {
            self.notice = Some(Notice::warning("请先启用至少一种提醒方式，再发送测试提醒"));
            cx.notify();
            return;
        }

        let notification = Notification::test(Local::now());
        self.testing = true;
        self.notice = Some(Notice::info("正在同时发送测试通知…"));
        self.test_task = Some(cx.spawn(async move |this, cx| {
            let started = Instant::now();
            let outcomes = cx
                .background_spawn(async move { notifier.send(&notification) })
                .await;
            let elapsed_ms = started.elapsed().as_millis();
            let report = ReminderReport::from_outcomes("测试通知", elapsed_ms, outcomes);
            let failures = report.failures();
            let successes = report.successes();
            let total = report.outcomes.len();
            let _ = this.update(cx, |view, cx| {
                view.testing = false;
                view.last_report = Some(report);
                view.notice = Some(if failures == 0 {
                    Notice::success(format!("测试通知已同时发送：{total} 个通道全部成功"))
                } else {
                    Notice::warning(format!(
                        "测试通知完成：{successes}/{total} 个通道成功，详情见上方结果"
                    ))
                });
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn render_channel_card(
        &self,
        method: NotifyMethod,
        title: &'static str,
        description: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locked = self.testing;
        let enabled = self.channel_enabled(method);
        let switch_id = match method {
            NotifyMethod::System => "notify-toggle-system",
            NotifyMethod::Sound => "notify-toggle-sound",
            NotifyMethod::Webhook => "notify-toggle-webhook",
            NotifyMethod::ServerChan => "notify-toggle-serverchan",
        };
        let mut item = v_flex().w_full().gap(px(6.)).child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(8.))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(px(7.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if enabled {
                                    PALETTE.text
                                } else {
                                    PALETTE.text_muted
                                })
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(PALETTE.text_dim)
                                .min_w_0()
                                .child(description),
                        ),
                )
                .child(
                    Switch::new(switch_id)
                        .checked(enabled)
                        .color(PALETTE.accent)
                        .disabled(locked)
                        .accessibility_label(format!("启用{title}提醒"))
                        .on_change(cx.listener(move |this, checked, _, cx| {
                            this.set_channel(method, *checked, cx);
                        })),
                ),
        );

        if enabled && method != NotifyMethod::System {
            let mut panel = v_flex()
                .w_full()
                .gap(px(8.))
                .p(px(10.))
                .rounded(theme::SMALL_RADIUS)
                .bg(PALETTE.panel_alt)
                .border_1()
                .border_color(PALETTE.accent_border);
            match method {
                NotifyMethod::System => {}
                NotifyMethod::Sound => {
                    panel = panel.child(compact_field(
                        "input-sound-file",
                        "WAV 音效文件（可选，留空使用系统提示音）",
                        &self.sound_file_input,
                        locked,
                    ));
                }
                NotifyMethod::Webhook => {
                    panel = panel
                        .child(compact_field(
                            "input-webhook-url",
                            "Webhook URL",
                            &self.webhook_url_input,
                            locked,
                        ))
                        .child(compact_field(
                            "input-webhook-headers",
                            "附加请求头（JSON 对象，可选）",
                            &self.webhook_headers_input,
                            locked,
                        ))
                        .child(compact_field(
                            "input-webhook-template",
                            "请求体模板（JSON，可选）",
                            &self.webhook_template_input,
                            locked,
                        ));
                }
                NotifyMethod::ServerChan => {
                    panel = panel
                        .child(compact_field(
                            "input-serverchan-key",
                            "Server酱 Max SendKey（留空保持，输入 none 清除）",
                            &self.serverchan_key_input,
                            locked,
                        ))
                        .child({
                            let (text, color) = match self.base_settings.resolved_serverchan_key() {
                                Some((_, source)) => {
                                    (format!("当前生效：{source}"), PALETTE.success)
                                }
                                None => (
                                    "尚未配置 SendKey；启用后运行会提示配置错误".to_string(),
                                    PALETTE.accent,
                                ),
                            };
                            div().text_size(px(11.)).text_color(color).child(text)
                        });
                }
            }
            item = item.child(panel);
        }
        item
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut footer = v_flex()
            .flex_none()
            .w_full()
            .gap(px(8.))
            .pt(px(8.))
            .border_t_1()
            .border_color(PALETTE.border);

        if let Some(report) = &self.last_report {
            footer = footer.child(render_test_report(report));
        }
        if let Some(notice) = &self.notice {
            footer = footer.child(render_notice(notice));
        }

        let test_label = if self.testing {
            "正在测试提醒…"
        } else {
            "发送测试提醒"
        };
        footer.child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(8.))
                .child(
                    div().flex_1().child(
                        Button::new("test-reminders")
                            .label(test_label)
                            .secondary()
                            .w_full()
                            .loading(self.testing)
                            .disabled(self.testing)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.test_clicked(window, cx);
                            })),
                    ),
                )
                .child(
                    div().flex_1().child(
                        Button::new("save-settings")
                            .label("保存设置")
                            .primary()
                            .w_full()
                            .disabled(self.testing)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_clicked(window, cx);
                            })),
                    ),
                ),
        )
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let locked = self.testing;

        let mut scroll = v_flex()
            .id("settings-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .gap(px(10.));

        let interval_field = v_flex().w_full().gap(px(5.)).child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_none()
                        .w(px(74.))
                        .text_size(px(13.))
                        .text_color(PALETTE.text)
                        .child("检查间隔"),
                )
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&self.interval_input)
                            .id("interval-input")
                            .aria_label("检查间隔（秒）")
                            .w_full()
                            .h(px(32.))
                            .disabled(locked),
                    ),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(PALETTE.text_muted)
                        .child("秒"),
                ),
        );
        scroll = scroll.child(interval_field).child(divider());

        scroll = scroll.child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(7.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(PALETTE.text)
                                .child("完成提醒"),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(PALETTE.text_dim)
                                .child("可多选 · 同时发送"),
                        ),
                )
                .child(if self.dirty {
                    badge("有未保存修改", PALETTE.accent_soft, PALETTE.accent)
                } else {
                    badge("已保存", PALETTE.panel_alt, PALETTE.text_dim)
                }),
        );

        scroll = scroll
            .child(self.render_channel_card(
                NotifyMethod::System,
                "系统通知",
                "Windows Toast（静默）",
                cx,
            ))
            .child(self.render_channel_card(
                NotifyMethod::Sound,
                "音效",
                "系统提示音 / 自定义 WAV",
                cx,
            ))
            .child(self.render_channel_card(
                NotifyMethod::Webhook,
                "自定义 Webhook",
                "HTTP POST · 自定义请求头/模板",
                cx,
            ))
            .child(self.render_channel_card(
                NotifyMethod::ServerChan,
                "Server酱 Max",
                "推送到手机",
                cx,
            ))
            .child(
                div()
                    .pt(px(2.))
                    .text_size(px(10.5))
                    .text_color(PALETTE.text_dim)
                    .child("配置仅保存在 HKCU\\Software\\TarkovStatusMonitor，不生成本地文件。"),
            );

        v_flex()
            .size_full()
            .min_h_0()
            .w_full()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(3.))
            .bg(PALETTE.panel)
            .border_1()
            .border_color(PALETTE.border)
            .text_color(PALETTE.text)
            .text_size(px(13.))
            .child(scroll)
            .child(self.render_footer(cx))
    }
}

fn is_clear_value(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none")
}

fn clearable_text(value: &str) -> Option<String> {
    if is_clear_value(value) {
        None
    } else {
        Some(value.trim().to_string())
    }
}

fn divider() -> impl IntoElement {
    div().w_full().h(px(1.)).flex_none().bg(PALETTE.border)
}

fn badge(text: impl Into<SharedString>, bg: Rgba, foreground: Rgba) -> impl IntoElement {
    div()
        .flex_none()
        .px(px(8.))
        .py(px(3.))
        .rounded(px(999.))
        .bg(bg)
        .text_size(px(11.))
        .text_color(foreground)
        .child(text.into())
}

fn render_notice(notice: &Notice) -> impl IntoElement {
    let (fg, bg, border) = notice.kind.colors();
    h_flex()
        .w_full()
        .items_start()
        .gap(px(8.))
        .p(px(10.))
        .rounded(px(9.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .child(
            div()
                .flex_none()
                .w(px(6.))
                .h(px(6.))
                .mt(px(5.))
                .rounded_full()
                .bg(fg),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .text_color(fg)
                .child(notice.text.clone()),
        )
}

fn compact_field(
    id: &'static str,
    label: &'static str,
    input: &Entity<InputState>,
    locked: bool,
) -> impl IntoElement {
    v_flex()
        .w_full()
        .gap(px(3.))
        .child(
            div()
                .text_size(px(11.))
                .text_color(PALETTE.text_dim)
                .child(label),
        )
        .child(
            Input::new(input)
                .id(id)
                .aria_label(label)
                .w_full()
                .h(px(32.))
                .disabled(locked),
        )
}

fn render_test_report(report: &ReminderReport) -> impl IntoElement {
    let successes = report.successes();
    let failures = report.failures();
    let total = report.outcomes.len();
    let (summary_color, summary_bg) = if failures == 0 {
        (PALETTE.success, PALETTE.success_soft)
    } else if successes == 0 {
        (PALETTE.danger, PALETTE.danger_soft)
    } else {
        (PALETTE.accent, PALETTE.accent_soft)
    };

    let mut rows = v_flex().w_full().gap(px(5.));
    for outcome in &report.outcomes {
        let ok = outcome.result.is_ok();
        let (fg, mark) = if ok {
            (PALETTE.success, "✓")
        } else {
            (PALETTE.danger, "✕")
        };
        let detail = match &outcome.result {
            Ok(detail) => detail.clone(),
            Err(error) => error.clone(),
        };
        rows = rows.child(
            h_flex()
                .w_full()
                .items_start()
                .gap(px(8.))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(fg)
                        .child(mark),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(102.))
                        .text_size(px(12.))
                        .text_color(PALETTE.text)
                        .child(outcome.channel.label()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(if ok {
                            PALETTE.text_muted
                        } else {
                            PALETTE.danger
                        })
                        .child(super::shared::excerpt(&detail, 220)),
                ),
        );
    }

    v_flex()
        .w_full()
        .gap(px(8.))
        .p(px(10.))
        .rounded(px(9.))
        .bg(PALETTE.panel_alt)
        .border_1()
        .border_color(PALETTE.border)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(PALETTE.text)
                                .child("提醒结果"),
                        )
                        .child(badge(
                            report.title.clone(),
                            PALETTE.accent_soft,
                            PALETTE.accent,
                        )),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().text_size(px(11.)).text_color(PALETTE.text_dim).child(
                            format!(
                                "{} · 并行 {:.2} 秒",
                                report.at,
                                report.elapsed_ms as f64 / 1000.0
                            ),
                        ))
                        .child(badge(
                            format!("{successes}/{total} 成功"),
                            summary_bg,
                            summary_color,
                        )),
                ),
        )
        .child(rows)
}
