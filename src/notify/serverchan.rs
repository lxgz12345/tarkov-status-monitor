use reqwest::blocking::Client;
use reqwest::header::{AUTHORIZATION, RETRY_AFTER};
use serde::Serialize;
use serde_json::Value;

use super::{Notification, describe_reqwest_error, safe_snippet};

/// Server酱 Max（SCMax）的 SendKey 与专属推送域名。
/// 不实现 Debug，避免密钥意外出现在日志或断言输出中。
#[derive(Clone)]
pub struct ServerChanConfig {
    send_key: String,
    uid: String,
}

impl ServerChanConfig {
    pub fn new(send_key: &str) -> Result<Self, String> {
        let send_key = send_key.trim();
        let (uid, _token) = parse_send_key(send_key)?;
        Ok(Self {
            send_key: send_key.to_string(),
            uid,
        })
    }

    pub fn endpoint(&self) -> String {
        format!("https://{}.max.ft07.com/v1/send", self.uid)
    }

    pub fn send(&self, http: &Client, notice: &Notification) -> Result<String, String> {
        send_to_endpoint(http, &self.endpoint(), &self.send_key, notice)
    }
}

pub fn validate_key(send_key: &str) -> Result<(), String> {
    parse_send_key(send_key.trim()).map(|_| ())
}

fn parse_send_key(send_key: &str) -> Result<(String, String), String> {
    let invalid = || "SendKey 格式无效，应为 scx-<纯数字 uid>-<24 位字母或数字>".to_string();
    let mut parts = send_key.splitn(3, '-');
    let prefix = parts.next().unwrap_or_default();
    let uid = parts.next().unwrap_or_default();
    let token = parts.next().unwrap_or_default();
    let valid = prefix == "scx"
        && !uid.is_empty()
        && uid.bytes().all(|byte| byte.is_ascii_digit())
        && token.len() == 24
        && token.bytes().all(|byte| byte.is_ascii_alphanumeric());
    if !valid {
        return Err(invalid());
    }
    Ok((uid.to_string(), token.to_string()))
}

#[derive(Serialize)]
struct SendBody {
    title: String,
    desp: String,
    short: String,
    tags: [&'static str; 2],
}

fn send_to_endpoint(
    http: &Client,
    endpoint: &str,
    send_key: &str,
    notice: &Notification,
) -> Result<String, String> {
    let body = SendBody {
        title: notice.title(),
        desp: notice.markdown(),
        short: notice.short_summary(),
        tags: ["逃离塔科夫", "服务监控"],
    };

    let response = http
        .post(endpoint)
        .header(AUTHORIZATION, format!("Bearer {send_key}"))
        .json(&body)
        .send()
        .map_err(|err| format!("Server酱 Max 请求发送失败：{}", describe_reqwest_error(err)))?;

    let status = response.status();
    let retry_after = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let text = response
        .text()
        .unwrap_or_else(|err| format!("（读取响应正文失败：{err}）"));

    if status.as_u16() == 200 {
        let detail = match serde_json::from_str::<Value>(&text) {
            Ok(value) => value
                .get("pushid")
                .or_else(|| value.get("message_id"))
                .and_then(value_as_text)
                .map(|id| format!("HTTP 200，pushid={id}"))
                .unwrap_or_else(|| "HTTP 200（已受理）".to_string()),
            Err(_) => "HTTP 200（已受理）".to_string(),
        };
        return Ok(detail);
    }

    let mut message = format!("Server酱 Max 返回 HTTP {}", status.as_u16());
    if let Some(detail) = extract_error_detail(&text) {
        message.push('：');
        message.push_str(&detail);
    }
    if let Some(retry_after) = retry_after {
        message.push_str(&format!("（Retry-After: {retry_after}）"));
    }
    Err(message)
}

fn value_as_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn extract_error_detail(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        let mut parts = Vec::new();
        for key in ["code", "error"] {
            if let Some(text) = value.get(key).and_then(value_as_text)
                && !text.is_empty()
            {
                parts.push(text);
            }
        }
        if let Some(message) = value.get("message").and_then(value_as_text)
            && !message.is_empty()
        {
            parts.push(message);
        }
        if let Some(scope) = value.get("scope").and_then(value_as_text) {
            parts.push(format!("scope={scope}"));
        }
        if !parts.is_empty() {
            return Some(safe_snippet(&parts.join("；"), 300));
        }
    }
    Some(safe_snippet(trimmed, 200))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::ServiceStatus;
    use crate::test_util::spawn_mock_server;
    use chrono::Local;
    use serde_json::Value;
    use std::time::Duration;

    const TEST_KEY: &str = "scx-123456-AbCdEfGhIjKlMnOpQrStUvWx";

    fn sample_notice() -> Notification {
        Notification::completion(
            Local::now(),
            2,
            vec![
                ServiceStatus {
                    name: "Website".into(),
                    status: 0,
                },
                ServiceStatus {
                    name: "Trading".into(),
                    status: 0,
                },
            ],
        )
    }

    fn test_client() -> Client {
        Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap()
    }

    #[test]
    fn builds_the_uid_specific_endpoint_from_the_send_key() {
        let config = ServerChanConfig::new(TEST_KEY).unwrap();
        assert_eq!(config.endpoint(), "https://123456.max.ft07.com/v1/send");
        assert!(validate_key(&format!("  {TEST_KEY}\n")).is_ok());
    }

    #[test]
    fn rejects_invalid_keys_without_echoing_them() {
        let cases = [
            "",
            "scx-123456-too-short",
            "SCX-123456-AbCdEfGhIjKlMnOpQrStUvWx",
            "scx-abc-AbCdEfGhIjKlMnOpQrStUvWx",
            "scx-123456-AbCdEfGhIjKlMnOpQrStUvWx-extra",
            "scx-123456-AbCdEfGhIjKlMnOpQrStUvW!",
            "super-secret-token",
        ];
        for key in cases {
            let error = validate_key(key).unwrap_err();
            assert!(error.contains("SendKey"));
            assert!(!error.contains("secret"));
            assert!(!error.contains("AbCdEf"));
        }
    }

    #[test]
    fn sends_max_request_to_explicit_endpoint_with_bearer_and_json_fields() {
        let server = spawn_mock_server(200, &[], r#"{"pushid":"401","message_id":"401"}"#);
        let endpoint = format!("{}v1/send", server.url);
        let notice = sample_notice();
        let result = send_to_endpoint(&test_client(), &endpoint, TEST_KEY, &notice).unwrap();
        let request = server.finish();

        assert_eq!(result, "HTTP 200，pushid=401");
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/v1/send");
        assert_eq!(
            request.header("authorization"),
            Some(format!("Bearer {TEST_KEY}").as_str())
        );
        assert!(
            request
                .header("content-type")
                .unwrap()
                .starts_with("application/json")
        );

        let body: Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(body["title"], notice.title());
        assert_eq!(body["short"], notice.short_summary());
        assert_eq!(body["desp"], notice.markdown());
        assert_eq!(body["tags"][0], "逃离塔科夫");
        assert_eq!(body["tags"][1], "服务监控");
        assert!(body["desp"].as_str().unwrap().contains("Website"));
    }

    #[test]
    fn reports_rate_limit_with_retry_after_and_never_leaks_key() {
        let server = spawn_mock_server(
            429,
            &[("Retry-After", "30")],
            r#"{"error":"too_many_requests","scope":"sendkey"}"#,
        );
        let endpoint = format!("{}v1/send", server.url);
        let error =
            send_to_endpoint(&test_client(), &endpoint, TEST_KEY, &sample_notice()).unwrap_err();
        let request = server.finish();
        assert!(error.contains("HTTP 429"));
        assert!(error.contains("too_many_requests"));
        assert!(error.contains("Retry-After: 30"));
        assert!(!error.contains(TEST_KEY));
        assert_eq!(
            request.header("authorization"),
            Some(format!("Bearer {TEST_KEY}").as_str())
        );
    }

    #[test]
    fn reports_invalid_key_response_body_without_panicking() {
        let server = spawn_mock_server(401, &[], r#"{"code":"invalid_key","message":"Key 无效"}"#);
        let endpoint = format!("{}v1/send", server.url);
        let error =
            send_to_endpoint(&test_client(), &endpoint, TEST_KEY, &sample_notice()).unwrap_err();
        let _request = server.finish();
        assert!(error.contains("HTTP 401"));
        assert!(error.contains("invalid_key"));
    }
}
