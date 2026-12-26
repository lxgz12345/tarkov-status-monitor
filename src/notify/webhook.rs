use std::collections::BTreeMap;

use chrono::Local;
use reqwest::Url;
use reqwest::blocking::Client;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, RETRY_AFTER};
use serde::Serialize;

use super::{Notification, describe_reqwest_error, safe_snippet};
use crate::status::ServiceStatus;

#[derive(Clone)]
pub struct WebhookConfig {
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub template: Option<String>,
}

impl WebhookConfig {
    pub fn new(
        url: String,
        headers: BTreeMap<String, String>,
        template: Option<String>,
    ) -> Result<Self, String> {
        validate_url(&url)?;
        validate_headers(&headers)?;
        if let Some(template) = &template {
            validate_template(template)?;
        }
        Ok(Self {
            url,
            headers,
            template,
        })
    }
}

pub fn validate_url(url: &str) -> Result<(), String> {
    let parsed = Url::parse(url).map_err(|_| "WebhookUrl 不是有效的 URL".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("WebhookUrl 只支持 http 或 https".to_string());
    }
    if parsed.host_str().is_none() {
        return Err("WebhookUrl 缺少主机名".to_string());
    }
    Ok(())
}

pub fn validate_headers(headers: &BTreeMap<String, String>) -> Result<(), String> {
    for (name, value) in headers {
        HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| format!("Webhook 请求头名称无效：{name}"))?;
        // 不把请求头的值写进错误信息，避免令牌泄露到终端或日志。
        HeaderValue::from_bytes(value.as_bytes())
            .map_err(|_| format!("Webhook 请求头 {name} 的值无效"))?;
    }
    Ok(())
}

pub fn validate_template(template: &str) -> Result<(), String> {
    let sample = Notification::test(Local::now());
    render_template(template, &sample).map(|_| ())
}

fn json_fragment(value: &str) -> String {
    let quoted = serde_json::to_string(value).expect("serializing a string cannot fail");
    quoted[1..quoted.len() - 1].to_string()
}

/// 单次扫描替换 {{placeholder}}，避免标题/正文中的内容被当成占位符再次替换。
pub fn render_template(template: &str, notice: &Notification) -> Result<String, String> {
    let event = json_fragment(notice.event());
    let title = json_fragment(&notice.title());
    let message = json_fragment(&notice.message());
    let timestamp = json_fragment(&notice.local_time());
    let timestamp_rfc3339 = json_fragment(&notice.rfc3339_time());
    let check_count = notice.check_count.to_string();
    let services_json = serde_json::to_string(&notice.services)
        .map_err(|err| format!("序列化服务列表失败：{err}"))?;

    let mut output = String::with_capacity(template.len() + 128);
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        output.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        let Some(end) = after_open.find("}}") else {
            return Err("Webhook 模板中存在未闭合的占位符".to_string());
        };
        let name = after_open[..end].trim();
        let replacement = match name {
            "event" => event.as_str(),
            "title" => title.as_str(),
            "message" => message.as_str(),
            "timestamp" => timestamp.as_str(),
            "timestamp_rfc3339" => timestamp_rfc3339.as_str(),
            "check_count" => check_count.as_str(),
            "services_json" => services_json.as_str(),
            _ => return Err(format!("未知的 Webhook 模板占位符：{name}")),
        };
        output.push_str(replacement);
        rest = &after_open[end + 2..];
    }
    output.push_str(rest);

    serde_json::from_str::<serde_json::Value>(&output)
        .map_err(|err| format!("Webhook 模板替换后不是合法的 JSON：{err}"))?;
    Ok(output)
}

#[derive(Serialize)]
struct DefaultPayload<'a> {
    event: &'a str,
    title: String,
    message: String,
    timestamp: String,
    timestamp_local: String,
    check_count: u64,
    services: &'a [ServiceStatus],
}

pub fn default_payload(notice: &Notification) -> Result<String, String> {
    let payload = DefaultPayload {
        event: notice.event(),
        title: notice.title(),
        message: notice.message(),
        timestamp: notice.rfc3339_time(),
        timestamp_local: notice.local_time(),
        check_count: notice.check_count,
        services: &notice.services,
    };
    serde_json::to_string(&payload).map_err(|err| format!("序列化 Webhook 请求体失败：{err}"))
}

pub fn send(
    http: &Client,
    config: &WebhookConfig,
    notice: &Notification,
) -> Result<String, String> {
    let body = match &config.template {
        Some(template) => render_template(template, notice)?,
        None => default_payload(notice)?,
    };

    let mut headers = HeaderMap::new();
    for (name, value) in &config.headers {
        let header_name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| format!("Webhook 请求头名称无效：{name}"))?;
        let header_value = HeaderValue::from_bytes(value.as_bytes())
            .map_err(|_| format!("Webhook 请求头 {name} 的值无效"))?;
        headers.insert(header_name, header_value);
    }
    headers
        .entry(CONTENT_TYPE)
        .or_insert(HeaderValue::from_static("application/json"));

    let response = http
        .post(&config.url)
        .headers(headers)
        .body(body)
        .send()
        .map_err(|err| format!("Webhook 请求发送失败：{}", describe_reqwest_error(err)))?;

    let status = response.status();
    if status.is_success() {
        return Ok(format!("HTTP {}", status.as_u16()));
    }

    let retry_after = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let text = response
        .text()
        .unwrap_or_else(|err| format!("（读取响应正文失败：{err}）"));
    let mut message = format!("Webhook 返回 HTTP {}", status.as_u16());
    let snippet = safe_snippet(&text, 200);
    if !snippet.is_empty() {
        message.push('：');
        message.push_str(&snippet);
    }
    if let Some(retry_after) = retry_after {
        message.push_str(&format!("（Retry-After: {retry_after}）"));
    }
    Err(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::spawn_mock_server;
    use serde_json::Value;
    use std::time::Duration;

    fn sample_notice() -> Notification {
        Notification::completion(
            Local::now(),
            3,
            vec![
                ServiceStatus {
                    name: "Website".into(),
                    status: 0,
                },
                ServiceStatus {
                    name: "Friends and msg".into(),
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
    fn default_payload_contains_completion_details() {
        let notice = sample_notice();
        let body = default_payload(&notice).unwrap();
        let value: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["event"], "services_normal");
        assert_eq!(value["title"], notice.title());
        assert_eq!(value["message"], notice.message());
        assert_eq!(value["timestamp_local"], notice.local_time());
        assert_eq!(value["check_count"], 3);
        assert_eq!(value["services"][0]["name"], "Website");
        assert_eq!(value["services"][0]["status"], 0);
        assert_eq!(value["services"][1]["name"], "Friends and msg");
    }

    #[test]
    fn json_fragment_round_trips_quotes_slashes_and_newlines() {
        let original = "引号\" 反斜杠\\ 换行\n下一行\t结束";
        let escaped = json_fragment(original);
        let wrapped = format!("\"{escaped}\"");
        let decoded: String = serde_json::from_str(&wrapped).unwrap();
        assert_eq!(decoded, original);
    }

    #[test]
    fn custom_template_is_rendered_and_remains_valid_json() {
        let notice = sample_notice();
        let template = r#"{"msgtype":"text","text":{"content":"{{title}}\n{{message}}\n{{timestamp}}"},"count":{{check_count}},"items":{{services_json}},"event":"{{event}}","when":"{{timestamp_rfc3339}}"}"#;
        validate_template(template).unwrap();
        let rendered = render_template(template, &notice).unwrap();
        let value: Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(value["msgtype"], "text");
        assert_eq!(value["count"], 3);
        assert_eq!(value["event"], "services_normal");
        assert_eq!(value["when"], notice.rfc3339_time());
        assert_eq!(value["items"][0]["name"], "Website");
        let content = value["text"]["content"].as_str().unwrap();
        assert!(content.contains(&notice.title()));
        assert!(content.contains("完成时间："));
        assert!(content.contains("检查次数：3"));
        assert!(content.contains(&notice.local_time()));
    }

    #[test]
    fn invalid_templates_are_rejected() {
        assert!(validate_template(r#"{"text":"{{title}}"#).is_err());
        assert!(validate_template(r#"{"text":"{{unknown}}"}"#).is_err());
        assert!(validate_template("not json").is_err());
        let notice = sample_notice();
        let rendered = render_template(r#"{"text":"{{title}}"}"#, &notice).unwrap();
        let value: Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(value["text"], "逃离塔科夫服务全部正常！");
    }

    #[test]
    fn sends_webhook_with_custom_headers_and_default_json_payload() {
        let server = spawn_mock_server(200, &[], r#"{"ok":true}"#);
        let url = format!("{}hook?token=local-test", server.url);
        let mut headers = BTreeMap::new();
        headers.insert(
            "Authorization".to_string(),
            "Bearer test-header".to_string(),
        );
        let config = WebhookConfig::new(url, headers, None).unwrap();
        let notice = sample_notice();
        let result = send(&test_client(), &config, &notice).unwrap();
        let request = server.finish();
        assert_eq!(result, "HTTP 200");
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/hook?token=local-test");
        assert_eq!(request.header("authorization"), Some("Bearer test-header"));
        assert!(
            request
                .header("content-type")
                .unwrap()
                .starts_with("application/json")
        );
        let value: Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(value["event"], "services_normal");
        assert_eq!(value["check_count"], 3);
    }

    #[test]
    fn reports_non_success_webhook_response() {
        let server = spawn_mock_server(500, &[], "upstream failed");
        let config = WebhookConfig::new(server.url.clone(), BTreeMap::new(), None).unwrap();
        let error = send(&test_client(), &config, &sample_notice()).unwrap_err();
        let _request = server.finish();
        assert!(error.contains("HTTP 500"));
        assert!(error.contains("upstream failed"));
    }
}
