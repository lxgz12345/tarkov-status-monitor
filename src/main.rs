use std::collections::BTreeMap;
use std::env;
use std::path::PathBuf;

use chrono::Local;
use clap::{Args, Parser, Subcommand, ValueEnum};

use tarkov_status_monitor::monitor;
use tarkov_status_monitor::notify::{ChannelOutcome, Notification, Notifier};
use tarkov_status_monitor::settings::{
    APP_REG_PATH, ConfigStore, NotifyMethod, SERVERCHAN_ENV_VAR, Settings, masked_webhook_url,
};

#[derive(Parser, Debug)]
#[command(
    name = "tarkov-status-monitor",
    version,
    about = "逃离塔科夫服务状态监控（注册表配置、完成提醒、按键暂停）"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// 开始循环检查服务状态（不带子命令时默认执行）
    Run(RunArgs),
    /// 查看、修改或重置保存在注册表中的配置
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// 使用当前启用的提醒方式发送一条测试通知
    TestNotify(TestNotifyArgs),
}

#[derive(Args, Debug, Clone, Default)]
struct RunArgs {
    /// 本次运行完成后不暂停，直接退出（不写入注册表）
    #[arg(long, conflicts_with = "pause")]
    no_pause: bool,
    /// 本次运行完成后强制暂停，覆盖注册表设置
    #[arg(long)]
    pause: bool,
    /// 本次运行的提醒方式，逗号分隔：system,sound,webhook,serverchan；none 表示不提醒
    #[arg(long, value_name = "METHODS")]
    notify: Option<String>,
}

#[derive(Args, Debug, Clone)]
struct TestNotifyArgs {
    /// 本次测试使用的提醒方式，逗号分隔；none 表示不提醒
    #[arg(long, value_name = "METHODS")]
    notify: Option<String>,
}

#[derive(Subcommand, Debug)]
enum ConfigAction {
    /// 显示当前生效的配置（敏感值会隐藏）
    Show,
    /// 修改配置并保存到注册表
    Set(ConfigSetArgs),
    /// 删除注册表配置并恢复默认值
    Reset,
}

#[derive(Args, Debug, Clone)]
struct ConfigSetArgs {
    /// 检查间隔（秒），范围 30–86400（默认 60；最小 30 秒用于保护官方接口）
    #[arg(long, value_name = "SECONDS")]
    interval: Option<u32>,
    /// 全部正常后是否显示“请按任意键继续. . .”
    #[arg(long, value_enum, value_name = "on|off")]
    pause: Option<Toggle>,
    /// 暂停提示文字
    #[arg(long, value_name = "TEXT")]
    prompt: Option<String>,
    /// 提醒方式：system,sound,webhook,serverchan；none 表示全部关闭
    #[arg(long, value_name = "METHODS")]
    notify: Option<String>,
    /// 自定义 Webhook 地址；传 none 或空字符串可清除
    #[arg(long, value_name = "URL")]
    webhook_url: Option<String>,
    /// Webhook 追加请求头（JSON 字符串对象）；传 none 或空字符串可清除
    #[arg(long, value_name = "JSON")]
    webhook_headers: Option<String>,
    /// Webhook 自定义 JSON 请求体模板；传 none 或空字符串恢复默认请求体
    #[arg(long, value_name = "JSON")]
    webhook_body_template: Option<String>,
    /// 自定义 WAV 音效文件；传 none 或空字符串恢复系统提示音
    #[arg(long, value_name = "PATH")]
    sound_file: Option<String>,
    /// Server酱 Max SendKey；传 none 可清除；推荐使用环境变量 SERVERCHAN_SENDKEY
    #[arg(long, value_name = "KEY")]
    serverchan_key: Option<String>,
}

impl ConfigSetArgs {
    fn has_no_changes(&self) -> bool {
        self.interval.is_none()
            && self.pause.is_none()
            && self.prompt.is_none()
            && self.notify.is_none()
            && self.webhook_url.is_none()
            && self.webhook_headers.is_none()
            && self.webhook_body_template.is_none()
            && self.sound_file.is_none()
            && self.serverchan_key.is_none()
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Toggle {
    On,
    Off,
}

fn main() {
    let cli = Cli::parse();
    let exit_code = match dispatch(cli) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("错误：{error}");
            1
        }
    };
    std::process::exit(exit_code);
}

fn dispatch(cli: Cli) -> Result<i32, String> {
    match cli.command {
        None => run_monitor_command(RunArgs::default()),
        Some(Commands::Run(args)) => run_monitor_command(args),
        Some(Commands::Config { action }) => {
            config_command(action)?;
            Ok(0)
        }
        Some(Commands::TestNotify(args)) => test_notify_command(args),
    }
}

fn run_monitor_command(args: RunArgs) -> Result<i32, String> {
    let store = ConfigStore::default();
    let mut settings = store.load()?;
    if args.no_pause {
        settings.pause_on_exit = false;
    }
    if args.pause {
        settings.pause_on_exit = true;
    }
    if let Some(methods) = &args.notify {
        settings.notify = NotifyMethod::parse_list(methods)?;
    }
    settings.validate()?;
    let notifier = Notifier::from_settings(&settings)?;
    monitor::run(&settings, &notifier)
}

fn test_notify_command(args: TestNotifyArgs) -> Result<i32, String> {
    let mut settings = ConfigStore::default().load()?;
    if let Some(methods) = &args.notify {
        settings.notify = NotifyMethod::parse_list(methods)?;
    }
    settings.validate()?;
    let notifier = Notifier::from_settings(&settings)?;
    if notifier.channels().is_empty() {
        println!("当前未启用任何提醒方式，未发送测试通知。");
        return Ok(0);
    }

    println!(
        "正在发送测试通知（{}）...",
        NotifyMethod::display_list(notifier.channels())
    );
    let outcomes = notifier.send(&Notification::test(Local::now()));
    let failed = report_outcomes_plain(&outcomes);
    Ok(if failed { 1 } else { 0 })
}

fn report_outcomes_plain(outcomes: &[ChannelOutcome]) -> bool {
    let mut failed = false;
    for outcome in outcomes {
        match &outcome.result {
            Ok(detail) => println!("[{}] 成功：{detail}", outcome.channel.label()),
            Err(error) => {
                failed = true;
                eprintln!("[{}] 失败：{error}", outcome.channel.label());
            }
        }
    }
    failed
}

fn config_command(action: ConfigAction) -> Result<(), String> {
    let store = ConfigStore::default();
    match action {
        ConfigAction::Show => {
            let settings = store.load()?;
            print_settings(&settings, store.path());
            Ok(())
        }
        ConfigAction::Set(args) => {
            let mut settings = store.load()?;
            apply_config_set(&args, &mut settings)?;
            store.save(&settings)?;
            println!("配置已保存到注册表：HKCU\\{APP_REG_PATH}");
            // 配置可以分步填写；这里只提示尚未就绪的提醒通道，不阻止保存。
            if let Err(error) = Notifier::from_settings(&settings) {
                eprintln!("提示：配置已保存，但当前提醒配置尚未就绪：{error}");
            }
            Ok(())
        }
        ConfigAction::Reset => {
            store.reset()?;
            println!("已删除注册表项 HKCU\\{APP_REG_PATH}，所有设置恢复为默认值。");
            Ok(())
        }
    }
}

fn apply_config_set(args: &ConfigSetArgs, settings: &mut Settings) -> Result<(), String> {
    if args.has_no_changes() {
        return Err(
            "没有指定要修改的配置项。运行 `tarkov-status-monitor config set --help` 查看可用选项。"
                .to_string(),
        );
    }

    if let Some(interval) = args.interval {
        settings.interval_seconds = interval;
    }
    if let Some(pause) = args.pause {
        settings.pause_on_exit = matches!(pause, Toggle::On);
    }
    if let Some(prompt) = &args.prompt {
        if prompt.trim().is_empty() {
            return Err("暂停提示不能为空；可运行 `config reset` 恢复默认提示".to_string());
        }
        settings.pause_prompt = prompt.clone();
    }
    if let Some(methods) = &args.notify {
        settings.notify = NotifyMethod::parse_list(methods)?;
    }
    if let Some(url) = &args.webhook_url {
        settings.webhook_url = cleared_value(url);
    }
    if let Some(headers) = &args.webhook_headers {
        if is_clear_value(headers) {
            settings.webhook_headers.clear();
        } else {
            settings.webhook_headers = serde_json::from_str::<BTreeMap<String, String>>(headers)
                .map_err(|error| {
                    format!("--webhook-headers 不是合法的 JSON 字符串对象：{error}")
                })?;
        }
    }
    if let Some(template) = &args.webhook_body_template {
        settings.webhook_body_template = if is_clear_value(template) {
            None
        } else {
            Some(template.clone())
        };
    }
    if let Some(path) = &args.sound_file {
        settings.sound_file = cleared_value(path).map(PathBuf::from);
    }
    if let Some(key) = &args.serverchan_key {
        settings.serverchan_send_key = cleared_value(key);
    }

    settings.validate()?;
    Ok(())
}

fn is_clear_value(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none")
}

fn cleared_value(value: &str) -> Option<String> {
    if is_clear_value(value) {
        None
    } else {
        Some(value.trim().to_string())
    }
}

fn print_settings(settings: &Settings, registry_path: &str) {
    println!("注册表位置：HKCU\\{registry_path}");
    println!("检查间隔：{} 秒", settings.interval_seconds);
    println!(
        "完成后暂停：{}",
        if settings.pause_on_exit {
            "开启"
        } else {
            "关闭"
        }
    );
    println!("暂停提示：{}", settings.pause_prompt);
    println!("提醒方式：{}", NotifyMethod::display_list(&settings.notify));
    println!(
        "Webhook URL：{}",
        settings
            .webhook_url
            .as_deref()
            .map(masked_webhook_url)
            .unwrap_or_else(|| "未设置".to_string())
    );
    if settings.webhook_headers.is_empty() {
        println!("Webhook 请求头：未设置");
    } else {
        println!(
            "Webhook 请求头：{} 项（值已隐藏）：{}",
            settings.webhook_headers.len(),
            settings
                .webhook_headers
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    println!(
        "Webhook 请求体：{}",
        if settings.webhook_body_template.is_some() {
            "自定义 JSON 模板"
        } else {
            "默认 JSON（内置）"
        }
    );
    println!(
        "音效文件：{}",
        settings
            .sound_file
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "系统默认提示音".to_string())
    );
    println!(
        "Server酱 Max SendKey：{}",
        describe_serverchan_key(settings)
    );
}

fn describe_serverchan_key(settings: &Settings) -> String {
    let env_set = env::var_os(SERVERCHAN_ENV_VAR)
        .map(|value| !value.to_string_lossy().trim().is_empty())
        .unwrap_or(false);
    let registry_set = settings.serverchan_send_key.is_some();
    match (env_set, registry_set) {
        (true, true) => {
            "已设置（环境变量 SERVERCHAN_SENDKEY 优先，注册表中也有备用值）".to_string()
        }
        (true, false) => "已设置（环境变量 SERVERCHAN_SENDKEY）".to_string(),
        (false, true) => "已设置（注册表）".to_string(),
        (false, false) => "未设置".to_string(),
    }
}
