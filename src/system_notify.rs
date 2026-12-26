use tauri_winrt_notification::{Duration as ToastDuration, Toast};

use crate::notify::Notification;

/// 发送 Windows Toast 通知。按需求把音效拆成独立提醒方式，所以这里使用静默通知。
pub fn show(notification: &Notification) -> Result<String, String> {
    let (title, line1, line2) = notification.toast_parts();
    Toast::new(Toast::POWERSHELL_APP_ID)
        .title(&title)
        .text1(&line1)
        .text2(&line2)
        .sound(None)
        .duration(ToastDuration::Short)
        .show()
        .map_err(|err| format!("Windows 系统通知发送失败：{err}"))?;
    Ok("已请求 Windows 系统通知".to_string())
}
