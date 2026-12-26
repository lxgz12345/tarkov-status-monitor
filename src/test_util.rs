use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Debug)]
pub struct CapturedRequest {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl CapturedRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header_name, _)| header_name.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub struct MockServer {
    pub url: String,
    handle: JoinHandle<CapturedRequest>,
}

impl MockServer {
    pub fn finish(self) -> CapturedRequest {
        self.handle.join().expect("mock server thread panicked")
    }
}

fn read_request(stream: &mut TcpStream) -> CapturedRequest {
    let mut buffer = Vec::new();
    let header_end = loop {
        let mut chunk = [0u8; 4096];
        let read = stream.read(&mut chunk).expect("read mock request");
        assert!(read > 0, "connection closed before HTTP headers arrived");
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break position;
        }
    };

    let head = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().expect("request line");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().expect("request method").to_string();
    let path = parts.next().expect("request path").to_string();

    let mut headers = Vec::new();
    let mut content_length = 0usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim().to_string();
            if name == "content-length" {
                content_length = value.parse().expect("valid Content-Length in mock request");
            }
            headers.push((name, value));
        }
    }

    let mut body = buffer[header_end + 4..].to_vec();
    while body.len() < content_length {
        let mut chunk = [0u8; 4096];
        let read = stream.read(&mut chunk).expect("read mock request body");
        assert!(
            read > 0,
            "connection closed before the request body arrived"
        );
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(content_length);

    CapturedRequest {
        method,
        path,
        headers,
        body,
    }
}

fn write_response(
    stream: &mut TcpStream,
    status: u16,
    extra_headers: &[(String, String)],
    response_body: &str,
) {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Mock Status",
    };
    let mut response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        response_body.len()
    );
    for (name, value) in extra_headers {
        response.push_str(&format!("{name}: {value}\r\n"));
    }
    response.push_str("\r\n");
    response.push_str(response_body);
    stream
        .write_all(response.as_bytes())
        .expect("write mock response");
    stream.flush().expect("flush mock response");
}

/// 启动一个只接受一次 HTTP 请求的本地服务器，返回请求内容。
pub fn spawn_mock_server(
    status: u16,
    extra_headers: &[(&str, &str)],
    response_body: &str,
) -> MockServer {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind mock server");
    let address = listener.local_addr().expect("mock server local address");
    let response_body = response_body.to_string();
    let extra_headers = extra_headers
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect::<Vec<_>>();

    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept mock request");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("set mock read timeout");
        let request = read_request(&mut stream);
        write_response(&mut stream, status, &extra_headers, &response_body);
        request
    });

    MockServer {
        url: format!("http://{address}/"),
        handle,
    }
}

/// 用于并发测试：只有收到 `expected` 个请求后（或等待超时后）才响应。
/// 如果调用方顺序发送两个请求，第一个请求会等待到超时；并行发送则很快通过。
pub fn spawn_barrier_mock_server(
    expected: usize,
    wait: Duration,
) -> (String, JoinHandle<Vec<CapturedRequest>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind barrier mock server");
    let address = listener.local_addr().expect("barrier mock server address");
    let state = Arc::new((Mutex::new(0usize), Condvar::new()));

    let handle = thread::spawn(move || {
        let mut workers = Vec::with_capacity(expected);
        for _ in 0..expected {
            let (mut stream, _) = listener.accept().expect("accept barrier request");
            let state = Arc::clone(&state);
            workers.push(thread::spawn(move || {
                stream
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .expect("set barrier read timeout");
                let request = read_request(&mut stream);
                let (lock, ready) = &*state;
                let mut arrived = lock.lock().expect("lock barrier state");
                *arrived += 1;
                ready.notify_all();
                let (arrived, _timeout) = ready
                    .wait_timeout_while(arrived, wait, |count| *count < expected)
                    .expect("wait on barrier");
                drop(arrived);
                write_response(&mut stream, 200, &[], r#"{"ok":true}"#);
                request
            }));
        }
        workers
            .into_iter()
            .map(|worker| worker.join().expect("barrier worker panicked"))
            .collect()
    });

    (format!("http://{address}/"), handle)
}
