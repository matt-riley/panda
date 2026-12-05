use panda_core::{Cancel, Provider};
use panda_providers::Api;
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};
#[test]
fn auth_failure_and_cancellation() {
    for stall in [false, true] {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", server.local_addr().unwrap());
        let cancel = Cancel::default();
        let signal = cancel.clone();
        let worker = thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut buf = [0; 2048];
            assert!(stream.read(&mut buf).unwrap() > 0);
            if stall {
                signal.stop();
                thread::sleep(Duration::from_millis(250));
            } else {
                stream
                    .write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n")
                    .unwrap();
            }
        });
        let start = Instant::now();
        let err = Api {
            model: "test".into(),
            key: "fixture".into(),
            endpoint,
        }
        .reply("", &[], &[], &cancel, &mut |_| {})
        .unwrap_err();
        assert!(
            err.to_string()
                .contains(if stall { "cancelled" } else { "401" }),
            "{err}"
        );
        assert!(start.elapsed() < Duration::from_secs(2));
        worker.join().unwrap();
    }
}

#[test]
fn classifies_http_retries_and_server_delay() {
    use panda_core::TransientFailure;
    for (status, code, header, expected) in [
        (503, "", "2", Some(2)),
        (429, "rate_limit", "Thu, 01 Jan 1970 00:00:00 GMT", Some(0)),
        (401, "", "0", None),
        (429, "insufficient_quota", "0", None),
        (403, "", "0", None),
    ] {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", server.local_addr().unwrap());
        let worker = thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut buf = [0; 4096];
            assert!(stream.read(&mut buf).unwrap() > 0);
            let body = serde_json::json!({"error":{"code":code}}).to_string();
            write!(stream,"HTTP/1.1 {status} Error\r\nRetry-After: {header}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        });
        let error = Api {
            endpoint,
            model: "fixture".into(),
            key: "fixture".into(),
        }
        .reply("", &[], &[], &Cancel::default(), &mut |_| {})
        .unwrap_err();
        assert_eq!(error.is::<TransientFailure>(), expected.is_some());
        assert_eq!(
            error
                .downcast_ref::<TransientFailure>()
                .and_then(|e| e.retry_after)
                .map(|d| d.as_secs()),
            expected
        );
        worker.join().unwrap();
    }
}

/// Consecutive model requests share one pooled keep-alive connection instead of
/// opening a new one (and, over TLS, a new handshake) for every tool round.
#[test]
fn consecutive_requests_reuse_one_connection() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", server.local_addr().unwrap());
    let accepted = Arc::new(AtomicUsize::new(0));
    let counter = accepted.clone();
    thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            counter.fetch_add(1, Ordering::SeqCst);
            thread::spawn(move || {
                let body = "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
                let mut pending = Vec::new();
                let mut buf = [0; 4096];
                loop {
                    let Ok(n) = stream.read(&mut buf) else { return };
                    if n == 0 {
                        return;
                    }
                    pending.extend_from_slice(&buf[..n]);
                    // One request: headers, then a body of Content-Length bytes.
                    let Some(end) = pending.windows(4).position(|w| w == b"\r\n\r\n") else {
                        continue;
                    };
                    let head = String::from_utf8_lossy(&pending[..end]).to_lowercase();
                    let length: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .map_or(0, |v| v.trim().parse().unwrap());
                    if pending.len() < end + 4 + length {
                        continue;
                    }
                    pending.drain(..end + 4 + length);
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                }
            });
        }
    });
    let mut api = Api {
        model: "test".into(),
        key: String::new(),
        endpoint,
    };
    for _ in 0..2 {
        let (text, _) = api
            .reply("", &[], &[], &Cancel::default(), &mut |_| {})
            .unwrap();
        assert_eq!(text, "ok");
    }
    assert_eq!(accepted.load(Ordering::SeqCst), 1);
}
