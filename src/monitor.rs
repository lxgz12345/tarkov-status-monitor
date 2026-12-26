use std::collections::HashMap;
use std::io::{self, IsTerminal, Write};
use std::thread;
use std::time::Duration;

use chrono::Local;
use crossterm::cursor::MoveTo;
use crossterm::style::{Color, Print, ResetColor, SetForegroundColor};
use crossterm::terminal::{Clear, ClearType};
use crossterm::{execute, queue};

use crate::notify::{Notification, Notifier, build_http_client};
use crate::pause;
use crate::settings::Settings;
use crate::sound;
use crate::status::{DEFAULT_STATUS_URL, ServiceStatus, fetch_services};

/// 未设置该环境变量时使用脚本原来的状态接口；它主要供联调/测试时覆盖。
const STATUS_URL_ENV: &str = "TARKOV_STATUS_API_URL";

/// 当前使用的状态接口地址，允许通过环境变量临时覆盖（供联调和界面共用）。
pub fn resolved_status_url() -> String {
    std::env::var(STATUS_URL_ENV)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_STATUS_URL.to_string())
}

pub fn run(settings: &Settings, notifier: &Notifier) -> Result<i32, String> {
    let client = build_http_client()?;
    let api_url = resolved_status_url();
    let use_color = io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    let interval = Duration::from_secs(u64::from(settings.interval_seconds));
    let mut last_status: HashMap<String, i64> = HashMap::new();
    let mut check_count: u64 = 0;

    loop {
        check_count += 1;
        if io::stdout().is_terminal() {
            let mut stdout = io::stdout();
            let _ = execute!(stdout, Clear(ClearType::All), MoveTo(0, 0));
        }
        print_colored_line(&format!("检查次数: {check_count}"), Color::Cyan, use_color)?;

        let services = match fetch_services(&client, &api_url) {
            Ok(services) => services,
            Err(error) => {
                print_colored_line(&format!("获取服务状态失败：{error}"), Color::Red, use_color)?;
                print_colored_line(
                    &format!("将在 {} 秒后重试...", settings.interval_seconds),
                    Color::Yellow,
                    use_color,
                )?;
                println!();
                thread::sleep(interval);
                continue;
            }
        };

        for service in &services {
            let line = format!("{:<20}: {}", service.name, service.status);
            let color = if service.status == 0 {
                Color::Green
            } else {
                Color::Red
            };
            print_colored_line(&line, color, use_color)?;

            // 与 PowerShell 脚本一致：某服务从异常恢复为 0 时响一声。
            if let Some(previous) = last_status.insert(service.name.clone(), service.status)
                && previous != 0
                && service.status == 0
            {
                sound::beep_recovered();
            }
        }
        println!();

        if all_normal(&services) {
            print_colored_line("所有服务正常！", Color::Green, use_color)?;
            let completed_at = Local::now();
            print_colored_line(
                &format!("当前时间：{}", completed_at.format("%Y-%m-%d %H:%M:%S")),
                Color::Green,
                use_color,
            )?;

            let notification =
                Notification::completion(completed_at, check_count, services.clone());
            let mut notification_failed = false;
            if !notifier.channels().is_empty() {
                println!("\n正在发送完成提醒...");
                for outcome in notifier.send(&notification) {
                    match &outcome.result {
                        Ok(detail) => print_colored_line(
                            &format!("[{}] 成功：{detail}", outcome.channel.label()),
                            Color::Green,
                            use_color,
                        )?,
                        Err(error) => {
                            notification_failed = true;
                            print_colored_line(
                                &format!("[{}] 失败：{error}", outcome.channel.label()),
                                Color::Red,
                                use_color,
                            )?;
                        }
                    }
                }
            }
            println!();

            if settings.pause_on_exit {
                pause::wait_for_any_key(&settings.pause_prompt)
                    .map_err(|error| format!("等待按键失败：{error}"))?;
            }
            return Ok(if notification_failed { 1 } else { 0 });
        }

        print_colored_line("存在异常服务！", Color::Red, use_color)?;
        thread::sleep(interval);
    }
}

pub(crate) fn all_normal(services: &[ServiceStatus]) -> bool {
    !services.is_empty() && services.iter().all(|service| service.status == 0)
}

fn print_colored_line(line: &str, color: Color, use_color: bool) -> Result<(), String> {
    let mut stdout = io::stdout().lock();
    if use_color {
        queue!(
            stdout,
            SetForegroundColor(color),
            Print(format!("{line}\n")),
            ResetColor
        )
        .map_err(|error| format!("写入控制台失败：{error}"))?;
    } else {
        writeln!(stdout, "{line}").map_err(|error| format!("写入控制台失败：{error}"))?;
    }
    stdout
        .flush()
        .map_err(|error| format!("刷新控制台输出失败：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_normal_requires_zero_status_for_every_service() {
        let service = |name: &str, status: i64| ServiceStatus {
            name: name.to_string(),
            status,
        };
        assert!(all_normal(&[service("Website", 0), service("Forum", 0)]));
        assert!(!all_normal(&[service("Website", 0), service("Forum", 1)]));
        assert!(!all_normal(&[service("Website", 2), service("Forum", 0)]));
        assert!(!all_normal(&[]));
    }
}
