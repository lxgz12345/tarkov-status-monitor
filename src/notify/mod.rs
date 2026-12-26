pub mod serverchan;
pub mod webhook;

use std::path::PathBuf;
use std::time::Duration;

use chrono::{DateTime, Local, SecondsFormat};
use reqwest::blocking::Client;

use crate::settings::{NotifyMethod, Settings};
use crate::sound;
use crate::status::ServiceStatus;
use crate::system_notify;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    ServicesNormal,
    Test,
}

impl NoticeKind {
    pub fn event_name(self) -> &'static str {
        match self {
            Self::ServicesNormal => "services_normal",
            Self::Test => "test",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Notification {
    pub kind: NoticeKind,
    pub timestamp: DateTime<Local>,
    pub check_count: u64,
    pub services: Vec<ServiceStatus>,
}

impl Notification {
    pub fn completion(
        timestamp: DateTime<Local>,
        check_count: u64,
        services: Vec<ServiceStatus>,
    ) -> Self {
        Self {
            kind: NoticeKind::ServicesNormal,
            timestamp,
            check_count,
            services,
        }
    }

    pub fn test(timestamp: DateTime<Local>) -> Self {
        Self {
            kind: NoticeKind::Test,
            timestamp,
            check_count: 0,
            services: Vec::new(),
        }
    }

    pub fn event(&self) -> &'static str {
        self.kind.event_name()
    }

    pub fn local_time(&self) -> String {
        self.timestamp.format("%Y-%m-%d %H:%M:%S").to_string()
    }

    pub fn rfc3339_time(&self) -> String {
        self.timestamp.to_rfc3339_opts(SecondsFormat::Secs, false)
    }

    pub fn title(&self) -> String {
        match self.kind {
            NoticeKind::ServicesNormal => "逃离塔科夫服务全部正常！".to_string(),
            NoticeKind::Test => "逃离塔科夫服务监控：测试通知".to_string(),
        }
    }

    pub fn message(&self) -> String {
        match self.kind {
            NoticeKind::ServicesNormal => format!(
                "所有服务正常！\n完成时间：{}\n检查次数：{}\n服务状态：{} 项全部正常",
                self.local_time(),
                self.check_count,
                self.services.len()
            ),
            NoticeKind::Test => format!(
                "这是一条来自逃离塔科夫服务监控的测试通知。\n发送时间：{}\n提醒通道工作正常。",
                self.local_time()
            ),
        }
    }

    pub fn short_summary(&self) -> String {
        match self.kind {
            NoticeKind::ServicesNormal => {
                format!("所有服务正常 · 完成于 {}", self.local_time())
            }
            NoticeKind::Test => format!("测试通知 · 发送于 {}", self.local_time()),
        }
    }

    pub fn markdown(&self) -> String {
        match self.kind {
            NoticeKind::ServicesNormal => {
                let mut markdown = format!(
                    "### {}\n\n- **完成时间：** {}\n- **检查次数：** {}\n- **服务状态：** {} 项全部正常\n\n| 服务 | 状态 |\n| --- | --- |\n",
                    self.title(),
                    self.local_time(),
                    self.check_count,
                    self.services.len()
                );
                for service in &self.services {
                    let name = service.name.replace('|', "\\|").replace(['\r', '\n'], " ");
                    markdown.push_str(&format!("| {name} | {} |\n", service.status));
                }
                markdown
            }
            NoticeKind::Test => format!(
                "### {}\n\n这是一条测试通知，说明 Server酱 Max 推送配置可用。\n\n- **发送时间：** {}\n",
                self.title(),
                self.local_time()
            ),
        }
    }

    /// Windows Toast 的标题、第一行和第二行文本。
    pub fn toast_parts(&self) -> (String, String, String) {
        match self.kind {
            NoticeKind::ServicesNormal => (
                self.title(),
                "所有服务正常！".to_string(),
                format!(
                    "完成时间：{} · 检查 {} 次",
                    self.local_time(),
                    self.check_count
                ),
            ),
            NoticeKind::Test => (
                self.title(),
                "这是一条测试通知，提醒通道工作正常。".to_string(),
                format!("发送时间：{}", self.local_time()),
            ),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ChannelOutcome {
    pub channel: NotifyMethod,
    pub result: Result<String, String>,
}

#[derive(Clone)]
pub struct Notifier {
    channels: Vec<NotifyMethod>,
    webhook: Option<webhook::WebhookConfig>,
    serverchan: Option<serverchan::ServerChanConfig>,
    sound_file: Option<PathBuf>,
    http: Client,
}

impl Notifier {
    pub fn from_settings(settings: &Settings) -> Result<Self, String> {
        settings.validate()?;
        let mut webhook_config = None;
        let mut serverchan_config = None;

        for method in &settings.notify {
            match method {
                NotifyMethod::System => {}
                NotifyMethod::Sound => {
                    if let Some(path) = &settings.sound_file
                        && !path.is_file()
                    {
                        return Err(format!(
                            "已启用音效提醒，但音效文件不存在：{}",
                            path.display()
                        ));
                    }
                }
                NotifyMethod::Webhook => {
                    let url = settings.webhook_url.clone().ok_or_else(|| {
                        "已启用 Webhook 通知，但尚未配置 WebhookUrl。请运行 config set --webhook-url <URL>"
                            .to_string()
                    })?;
                    webhook_config = Some(
                        webhook::WebhookConfig::new(
                            url,
                            settings.webhook_headers.clone(),
                            settings.webhook_body_template.clone(),
                        )
                        .map_err(|err| format!("Webhook 配置无效：{err}"))?,
                    );
                }
                NotifyMethod::ServerChan => {
                    let (key, source) = settings
                        .resolved_serverchan_key()
                        .ok_or_else(|| {
                            format!(
                                "已启用 Server酱 Max 通知，但没有找到 SendKey。请设置环境变量 {}（推荐），或运行 config set --serverchan-key <KEY>",
                                crate::settings::SERVERCHAN_ENV_VAR
                            )
                        })?;
                    let config = serverchan::ServerChanConfig::new(&key).map_err(|err| {
                        format!("Server酱 Max SendKey 配置无效（来源：{source}）：{err}")
                    })?;
                    serverchan_config = Some(config);
                }
            }
        }

        let http = build_http_client()?;
        let sound_file = if settings.notify.contains(&NotifyMethod::Sound) {
            settings.sound_file.clone()
        } else {
            None
        };
        Ok(Self {
            channels: settings.notify.clone(),
            webhook: webhook_config,
            serverchan: serverchan_config,
            sound_file,
            http,
        })
    }

    pub fn channels(&self) -> &[NotifyMethod] {
        &self.channels
    }

    pub fn send(&self, notification: &Notification) -> Vec<ChannelOutcome> {
        // 所有启用的通道同时开始：网络请求互不等待，系统通知和音效也并行触发。
        // 结果仍按设置中的通道顺序返回，方便调用方稳定显示。
        std::thread::scope(|scope| {
            let handles = self
                .channels
                .iter()
                .copied()
                .map(|channel| scope.spawn(move || self.send_one(channel, notification)))
                .collect::<Vec<_>>();
            self.channels
                .iter()
                .copied()
                .zip(handles.into_iter().map(|handle| handle.join()))
                .map(|(channel, joined)| ChannelOutcome {
                    channel,
                    result: joined
                        .unwrap_or_else(|_| Err("该提醒通道异常终止（线程 panic）".to_string())),
                })
                .collect()
        })
    }

    fn send_one(
        &self,
        channel: NotifyMethod,
        notification: &Notification,
    ) -> Result<String, String> {
        match channel {
            NotifyMethod::System => system_notify::show(notification),
            NotifyMethod::Sound => sound::play(self.sound_file.as_deref()),
            NotifyMethod::Webhook => match &self.webhook {
                Some(config) => webhook::send(&self.http, config, notification),
                None => Err("内部错误：Webhook 配置未初始化".to_string()),
            },
            NotifyMethod::ServerChan => match &self.serverchan {
                Some(config) => config.send(&self.http, notification),
                None => Err("内部错误：Server酱 Max 配置未初始化".to_string()),
            },
        }
    }
}

pub fn build_http_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(10))
        .user_agent(concat!("tarkov-status-monitor/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| format!("初始化 HTTP 客户端失败：{err}"))
}

pub(crate) fn describe_reqwest_error(error: reqwest::Error) -> String {
    let kind = if error.is_timeout() {
        "请求超时"
    } else if error.is_connect() {
        "无法连接服务器"
    } else if error.is_builder() {
        "请求构造失败"
    } else {
        "网络请求失败"
    };
    // without_url 避免把带令牌的 Webhook 地址写进错误信息。
    let detail = error.without_url().to_string();
    if detail.is_empty() {
        kind.to_string()
    } else {
        format!("{kind}：{detail}")
    }
}

pub(crate) fn safe_snippet(text: &str, max_chars: usize) -> String {
    let mut output = String::new();
    for (count, character) in text.chars().enumerate() {
        if count >= max_chars {
            output.push('…');
            break;
        }
        if character.is_control() {
            output.push(' ');
        } else {
            output.push(character);
        }
    }
    output.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::spawn_barrier_mock_server;
    use chrono::Local;
    use std::collections::BTreeMap;
    use std::time::{Duration, Instant};

    #[test]
    fn notifier_starts_all_enabled_channels_in_parallel() {
        let expected = 2;
        let (url, server) = spawn_barrier_mock_server(expected, Duration::from_millis(1200));
        let config = webhook::WebhookConfig::new(url, BTreeMap::new(), None).unwrap();
        let http = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        // 用两个指向同一模拟接口的 Webhook 通道验证并发调度：
        // 服务端要收齐两个请求才响应，顺序发送会等到超时。
        let notifier = Notifier {
            channels: vec![NotifyMethod::Webhook, NotifyMethod::Webhook],
            webhook: Some(config),
            serverchan: None,
            sound_file: None,
            http,
        };
        let started = Instant::now();
        let outcomes = notifier.send(&Notification::test(Local::now()));
        let elapsed = started.elapsed();
        let requests = server.join().unwrap();

        assert_eq!(requests.len(), expected);
        assert_eq!(outcomes.len(), expected);
        assert!(
            outcomes.iter().all(|outcome| outcome.result.is_ok()),
            "{outcomes:?}"
        );
        assert!(
            elapsed < Duration::from_millis(800),
            "提醒通道没有并行启动，耗时 {elapsed:?}"
        );
    }
}
