use reqwest::blocking::Client;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

pub const DEFAULT_STATUS_URL: &str = "https://status.escapefromtarkov.com/api/services";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ServiceStatus {
    pub name: String,
    pub status: i64,
}

#[derive(Deserialize)]
struct ApiService {
    name: String,
    #[serde(deserialize_with = "deserialize_status")]
    status: i64,
}

fn deserialize_status<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    match value {
        Value::Number(number) => number
            .as_i64()
            .ok_or_else(|| serde::de::Error::custom("status 不是整数")),
        Value::String(text) => text
            .trim()
            .parse::<i64>()
            .map_err(|_| serde::de::Error::custom("status 不是整数字符串")),
        Value::Bool(value) => Ok(if value { 1 } else { 0 }),
        _ => Err(serde::de::Error::custom("status 必须是整数")),
    }
}

pub fn parse_services(body: &str) -> Result<Vec<ServiceStatus>, String> {
    let raw: Vec<ApiService> =
        serde_json::from_str(body).map_err(|err| format!("状态接口返回的数据格式无效：{err}"))?;
    if raw.is_empty() {
        return Err("状态接口返回了空的服务列表".to_string());
    }
    if raw.iter().any(|service| service.name.trim().is_empty()) {
        return Err("状态接口返回了空的服务名称".to_string());
    }
    Ok(raw
        .into_iter()
        .map(|service| ServiceStatus {
            name: service.name,
            status: service.status,
        })
        .collect())
}

pub fn fetch_services(client: &Client, url: &str) -> Result<Vec<ServiceStatus>, String> {
    let response = client
        .get(url)
        .send()
        .map_err(|err| format!("请求状态接口失败：{err}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(match status.canonical_reason() {
            Some(reason) => format!("状态接口返回 HTTP {} {reason}", status.as_u16()),
            None => format!("状态接口返回 HTTP {}", status.as_u16()),
        });
    }
    let body = response
        .text()
        .map_err(|err| format!("读取状态接口响应失败：{err}"))?;
    parse_services(&body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::spawn_mock_server;
    use std::time::Duration;

    #[test]
    fn parses_services_and_allows_numeric_string_status() {
        let body = r#"[
            {"_id":"one","name":"Website","status":0},
            {"_id":"two","name":"Forum","status":"1"},
            {"_id":"three","name":"Trading","status":2}
        ]"#;
        let services = parse_services(body).unwrap();
        assert_eq!(
            services,
            vec![
                ServiceStatus {
                    name: "Website".into(),
                    status: 0
                },
                ServiceStatus {
                    name: "Forum".into(),
                    status: 1
                },
                ServiceStatus {
                    name: "Trading".into(),
                    status: 2
                }
            ]
        );
    }

    #[test]
    fn rejects_empty_or_malformed_service_lists() {
        assert!(parse_services("[]").is_err());
        assert!(parse_services(r#"[{"name":"Website","status":"abc"}]"#).is_err());
        assert!(parse_services(r#"[{"name":"","status":0}]"#).is_err());
        assert!(parse_services("not json").is_err());
    }

    #[test]
    fn fetches_services_over_http_and_reports_http_errors() {
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();

        let server = spawn_mock_server(
            200,
            &[],
            r#"[{"name":"Website","status":0},{"name":"Forum","status":1}]"#,
        );
        let services = fetch_services(&client, &server.url).unwrap();
        let request = server.finish();
        assert_eq!(request.method, "GET");
        assert_eq!(services.len(), 2);
        assert_eq!(services[1].status, 1);

        let server = spawn_mock_server(503, &[], r#"upstream unavailable"#);
        let error = fetch_services(&client, &server.url).unwrap_err();
        let _request = server.finish();
        assert!(error.contains("HTTP 503"));
    }
}
