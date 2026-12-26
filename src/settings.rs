use std::collections::BTreeMap;
use std::env;
use std::fmt;
use std::io;
use std::path::PathBuf;

use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

use crate::notify::{serverchan, webhook};

pub const APP_REG_PATH: &str = r"Software\TarkovStatusMonitor";
pub const SERVERCHAN_ENV_VAR: &str = "SERVERCHAN_SENDKEY";
pub const DEFAULT_INTERVAL_SECONDS: u32 = 60;
/// 为避免频繁请求给官方状态接口带来压力，最小允许 30 秒。
pub const MIN_INTERVAL_SECONDS: u32 = 30;
pub const MAX_INTERVAL_SECONDS: u32 = 86_400;
pub const DEFAULT_PAUSE_PROMPT: &str = "请按任意键继续. . .";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NotifyMethod {
    System,
    Sound,
    Webhook,
    ServerChan,
}

impl NotifyMethod {
    pub const ALL: [NotifyMethod; 4] = [
        NotifyMethod::System,
        NotifyMethod::Sound,
        NotifyMethod::Webhook,
        NotifyMethod::ServerChan,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Sound => "sound",
            Self::Webhook => "webhook",
            Self::ServerChan => "serverchan",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "系统通知",
            Self::Sound => "音效",
            Self::Webhook => "Webhook",
            Self::ServerChan => "Server酱 Max",
        }
    }

    fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "system" => Ok(Self::System),
            "sound" => Ok(Self::Sound),
            "webhook" => Ok(Self::Webhook),
            "serverchan" => Ok(Self::ServerChan),
            _ => Err(format!(
                "不支持的提醒方式“{value}”，可选值：system、sound、webhook、serverchan、none"
            )),
        }
    }

    /// 解析逗号分隔的提醒方式；空字符串或 none 表示不发送任何提醒。
    pub fn parse_list(input: &str) -> Result<Vec<Self>, String> {
        let trimmed = input.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
            return Ok(Vec::new());
        }

        let mut methods = Vec::new();
        for part in trimmed.split(',') {
            let part = part.trim();
            if part.is_empty() {
                return Err("提醒方式列表中存在空项".to_string());
            }
            if part.eq_ignore_ascii_case("none") {
                return Err("提醒方式 none 不能与其他方式同时使用".to_string());
            }
            let method = Self::parse(part)?;
            if !methods.contains(&method) {
                methods.push(method);
            }
        }
        methods.sort();
        Ok(methods)
    }

    pub fn canonical_list(methods: &[Self]) -> String {
        Self::ALL
            .iter()
            .filter(|method| methods.contains(method))
            .map(|method| method.as_str())
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn display_list(methods: &[Self]) -> String {
        if methods.is_empty() {
            return "none".to_string();
        }
        Self::ALL
            .iter()
            .filter(|method| methods.contains(method))
            .map(|method| method.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Settings {
    pub interval_seconds: u32,
    pub pause_on_exit: bool,
    pub pause_prompt: String,
    pub notify: Vec<NotifyMethod>,
    pub webhook_url: Option<String>,
    pub webhook_headers: BTreeMap<String, String>,
    pub webhook_body_template: Option<String>,
    pub sound_file: Option<PathBuf>,
    pub serverchan_send_key: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            interval_seconds: DEFAULT_INTERVAL_SECONDS,
            pause_on_exit: true,
            pause_prompt: DEFAULT_PAUSE_PROMPT.to_string(),
            notify: vec![NotifyMethod::System, NotifyMethod::Sound],
            webhook_url: None,
            webhook_headers: BTreeMap::new(),
            webhook_body_template: None,
            sound_file: None,
            serverchan_send_key: None,
        }
    }
}

impl fmt::Debug for Settings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Settings")
            .field("interval_seconds", &self.interval_seconds)
            .field("pause_on_exit", &self.pause_on_exit)
            .field("pause_prompt", &self.pause_prompt)
            .field("notify", &self.notify)
            .field(
                "webhook_url",
                &self.webhook_url.as_deref().map(masked_webhook_url),
            )
            .field(
                "webhook_headers",
                &self.webhook_headers.keys().collect::<Vec<_>>(),
            )
            .field(
                "webhook_body_template",
                &self.webhook_body_template.as_ref().map(|_| "<已设置>"),
            )
            .field("sound_file", &self.sound_file)
            .field(
                "serverchan_send_key",
                &self.serverchan_send_key.as_ref().map(|_| "<已隐藏>"),
            )
            .finish()
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        if !(MIN_INTERVAL_SECONDS..=MAX_INTERVAL_SECONDS).contains(&self.interval_seconds) {
            return Err(format!(
                "检查间隔必须在 {MIN_INTERVAL_SECONDS} 到 {MAX_INTERVAL_SECONDS} 秒之间，当前为 {} 秒",
                self.interval_seconds
            ));
        }
        if self.pause_prompt.trim().is_empty() {
            return Err("暂停提示不能为空；可运行 config reset 恢复默认提示".to_string());
        }
        if let Some(url) = &self.webhook_url {
            webhook::validate_url(url)?;
        }
        webhook::validate_headers(&self.webhook_headers)?;
        if let Some(template) = &self.webhook_body_template {
            webhook::validate_template(template)?;
        }
        if let Some(key) = &self.serverchan_send_key {
            serverchan::validate_key(key)?;
        }
        Ok(())
    }

    /// 环境变量 SERVERCHAN_SENDKEY 优先于注册表中的值。
    pub fn resolved_serverchan_key(&self) -> Option<(String, &'static str)> {
        if let Some(value) = env::var_os(SERVERCHAN_ENV_VAR) {
            let value = value.to_string_lossy();
            let value = value.trim();
            if !value.is_empty() {
                return Some((value.to_string(), "环境变量 SERVERCHAN_SENDKEY"));
            }
        }
        self.serverchan_send_key
            .as_ref()
            .map(|key| key.trim())
            .filter(|key| !key.is_empty())
            .map(|key| (key.to_string(), "注册表"))
    }
}

/// 在配置输出中隐藏 Webhook 路径和查询参数，避免泄露令牌。
pub fn masked_webhook_url(url: &str) -> String {
    match reqwest::Url::parse(url) {
        Ok(parsed) => {
            let mut display = format!(
                "{}://{}",
                parsed.scheme(),
                parsed.host_str().unwrap_or("<未知主机>")
            );
            if let Some(port) = parsed.port() {
                display.push(':');
                display.push_str(&port.to_string());
            }
            display.push_str("/…（路径和参数已隐藏）");
            display
        }
        Err(_) => "<无效地址>".to_string(),
    }
}

#[derive(Clone)]
pub struct ConfigStore {
    path: String,
}

impl Default for ConfigStore {
    fn default() -> Self {
        Self {
            path: APP_REG_PATH.to_string(),
        }
    }
}

impl ConfigStore {
    #[cfg(test)]
    pub fn new(path: impl Into<String>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn load(&self) -> Result<Settings, String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = match hkcu.open_subkey(&self.path) {
            Ok(key) => key,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(err) => {
                return Err(format!("打开注册表项 HKCU\\{} 失败：{err}", self.path));
            }
        };

        let mut settings = Settings::default();
        if let Some(value) = read_optional_u32(&key, "IntervalSeconds")? {
            settings.interval_seconds = value;
        }
        if let Some(value) = read_optional_u32(&key, "PauseOnExit")? {
            settings.pause_on_exit = match value {
                0 => false,
                1 => true,
                other => {
                    return Err(format!(
                        "注册表值 PauseOnExit 只能为 0 或 1，当前为 {other}"
                    ));
                }
            };
        }
        if let Some(value) = read_optional_string(&key, "PausePrompt")? {
            settings.pause_prompt = value;
        }
        if let Some(value) = read_optional_string(&key, "NotifyMethods")? {
            settings.notify = NotifyMethod::parse_list(&value)
                .map_err(|err| format!("注册表值 NotifyMethods 无效：{err}"))?;
        }
        if let Some(value) = read_optional_string(&key, "WebhookUrl")? {
            settings.webhook_url = non_empty(value);
        }
        if let Some(value) = read_optional_string(&key, "WebhookHeaders")?
            && !value.trim().is_empty()
        {
            settings.webhook_headers = serde_json::from_str::<BTreeMap<String, String>>(&value)
                .map_err(|err| {
                    format!("注册表值 WebhookHeaders 不是合法的 JSON 字符串对象：{err}")
                })?;
        }
        if let Some(value) = read_optional_string(&key, "WebhookBodyTemplate")? {
            settings.webhook_body_template = non_empty(value);
        }
        if let Some(value) = read_optional_string(&key, "SoundFile")? {
            settings.sound_file = non_empty(value).map(PathBuf::from);
        }
        if let Some(value) = read_optional_string(&key, "ServerChanSendKey")? {
            settings.serverchan_send_key = non_empty(value);
        }

        settings
            .validate()
            .map_err(|err| format!("注册表配置无效：{err}"))?;
        Ok(settings)
    }

    pub fn save(&self, settings: &Settings) -> Result<(), String> {
        settings.validate()?;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey(&self.path)
            .map_err(|err| format!("创建或打开注册表项 HKCU\\{} 失败：{err}", self.path))?;

        key.set_value("IntervalSeconds", &settings.interval_seconds)
            .map_err(|err| format!("写入注册表值 IntervalSeconds 失败：{err}"))?;
        let pause_value: u32 = if settings.pause_on_exit { 1 } else { 0 };
        key.set_value("PauseOnExit", &pause_value)
            .map_err(|err| format!("写入注册表值 PauseOnExit 失败：{err}"))?;
        key.set_value("PausePrompt", &settings.pause_prompt)
            .map_err(|err| format!("写入注册表值 PausePrompt 失败：{err}"))?;
        let notify_value = NotifyMethod::canonical_list(&settings.notify);
        key.set_value("NotifyMethods", &notify_value)
            .map_err(|err| format!("写入注册表值 NotifyMethods 失败：{err}"))?;

        write_optional_string(&key, "WebhookUrl", settings.webhook_url.as_deref())?;
        let headers_json = if settings.webhook_headers.is_empty() {
            None
        } else {
            Some(
                serde_json::to_string(&settings.webhook_headers)
                    .map_err(|err| format!("序列化 WebhookHeaders 失败：{err}"))?,
            )
        };
        write_optional_string(&key, "WebhookHeaders", headers_json.as_deref())?;
        write_optional_string(
            &key,
            "WebhookBodyTemplate",
            settings.webhook_body_template.as_deref(),
        )?;
        let sound_file = settings
            .sound_file
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned());
        write_optional_string(&key, "SoundFile", sound_file.as_deref())?;
        write_optional_string(
            &key,
            "ServerChanSendKey",
            settings.serverchan_send_key.as_deref(),
        )?;
        Ok(())
    }

    pub fn reset(&self) -> Result<(), String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        match hkcu.delete_subkey_all(&self.path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(format!("删除注册表项 HKCU\\{} 失败：{err}", self.path)),
        }
    }
}

fn non_empty(value: String) -> Option<String> {
    if value.trim().is_empty() {
        None
    } else {
        Some(value)
    }
}

fn read_optional_u32(key: &RegKey, name: &str) -> Result<Option<u32>, String> {
    match key.get_value::<u32, _>(name) {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("读取注册表值 {name} 失败：{err}")),
    }
}

fn read_optional_string(key: &RegKey, name: &str) -> Result<Option<String>, String> {
    match key.get_value::<String, _>(name) {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("读取注册表值 {name} 失败：{err}")),
    }
}

fn write_optional_string(key: &RegKey, name: &str, value: Option<&str>) -> Result<(), String> {
    match value {
        Some(value) => key
            .set_value(name, &value)
            .map_err(|err| format!("写入注册表值 {name} 失败：{err}")),
        None => match key.delete_value(name) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(format!("删除注册表值 {name} 失败：{err}")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn defaults_match_the_original_script_and_pause_requirement() {
        let settings = Settings::default();
        assert_eq!(settings.interval_seconds, 60);
        assert!(settings.pause_on_exit);
        assert_eq!(settings.pause_prompt, "请按任意键继续. . .");
        assert_eq!(
            settings.notify,
            vec![NotifyMethod::System, NotifyMethod::Sound]
        );
        settings.validate().unwrap();
    }

    #[test]
    fn notify_method_list_is_validated_and_canonicalized() {
        assert_eq!(
            NotifyMethod::parse_list("serverchan, sound, system").unwrap(),
            vec![
                NotifyMethod::System,
                NotifyMethod::Sound,
                NotifyMethod::ServerChan
            ]
        );
        assert_eq!(
            NotifyMethod::parse_list("system,system").unwrap(),
            vec![NotifyMethod::System]
        );
        assert!(NotifyMethod::parse_list("none").unwrap().is_empty());
        assert!(NotifyMethod::parse_list("").unwrap().is_empty());
        assert!(NotifyMethod::parse_list("none,system").is_err());
        assert!(NotifyMethod::parse_list("email").is_err());
        assert!(NotifyMethod::parse_list("system,,sound").is_err());
        assert_eq!(
            NotifyMethod::canonical_list(&[
                NotifyMethod::ServerChan,
                NotifyMethod::System,
                NotifyMethod::Webhook
            ]),
            "system,webhook,serverchan"
        );
    }

    #[test]
    fn invalid_settings_are_rejected() {
        let settings = Settings {
            interval_seconds: 0,
            ..Settings::default()
        };
        assert!(settings.validate().is_err());
        let settings = Settings {
            interval_seconds: MIN_INTERVAL_SECONDS - 1,
            ..Settings::default()
        };
        assert!(settings.validate().is_err());
        let settings = Settings {
            interval_seconds: MIN_INTERVAL_SECONDS,
            ..Settings::default()
        };
        assert!(settings.validate().is_ok());
        let settings = Settings {
            interval_seconds: MAX_INTERVAL_SECONDS + 1,
            ..Settings::default()
        };
        assert!(settings.validate().is_err());

        let settings = Settings {
            pause_prompt: "  ".to_string(),
            ..Settings::default()
        };
        assert!(settings.validate().is_err());

        let settings = Settings {
            webhook_url: Some("ftp://example.com/hook".to_string()),
            ..Settings::default()
        };
        assert!(settings.validate().is_err());
        let settings = Settings {
            webhook_url: Some("not a url".to_string()),
            ..Settings::default()
        };
        assert!(settings.validate().is_err());

        let settings = Settings {
            serverchan_send_key: Some("not-a-key".to_string()),
            ..Settings::default()
        };
        assert!(settings.validate().is_err());
    }

    #[test]
    fn masked_url_does_not_leak_path_or_query() {
        let masked = masked_webhook_url("https://example.com/hook/secret?token=top-secret");
        assert!(masked.contains("example.com"));
        assert!(!masked.contains("top-secret"));
        assert!(!masked.contains("secret"));
        assert!(!masked.contains("hook"));
    }

    fn sample_settings() -> Settings {
        Settings {
            interval_seconds: 45,
            pause_on_exit: false,
            pause_prompt: "按任意键结束".to_string(),
            notify: vec![
                NotifyMethod::System,
                NotifyMethod::Sound,
                NotifyMethod::Webhook,
                NotifyMethod::ServerChan,
            ],
            webhook_url: Some("https://example.com/hook?token=secret-value".to_string()),
            webhook_headers: BTreeMap::from([(
                "Authorization".to_string(),
                "Bearer header-secret".to_string(),
            )]),
            webhook_body_template: Some(
                r#"{"text":"{{title}}\n{{message}}","count":{{check_count}}}"#.to_string(),
            ),
            sound_file: Some(PathBuf::from(r"C:\Windows\Media\notify.wav")),
            serverchan_send_key: Some("scx-123456-AbCdEfGhIjKlMnOpQrStUvWx".to_string()),
        }
    }

    #[test]
    fn registry_round_trip_and_reset_use_a_temporary_test_key() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = format!(
            r"Software\TarkovStatusMonitor_Test_{}_{}",
            std::process::id(),
            nanos
        );
        let store = ConfigStore::new(path);
        store.reset().unwrap();
        assert_eq!(store.load().unwrap(), Settings::default());

        let settings = sample_settings();
        settings.validate().unwrap();
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap(), settings);

        store.reset().unwrap();
        assert_eq!(store.load().unwrap(), Settings::default());
    }
}
