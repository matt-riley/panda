//! Single-shot, cancellable inference against a host-selected compatible endpoint.
use anyhow::{Result, ensure};
use panda_core::Cancel;
use serde_json::Value;
use std::time::Duration;

pub fn request(base: &str, key: &str, task: &str, body: &Value, cancel: &Cancel) -> Result<Value> {
    let (path, timeout) = match task {
        "classify" => ("chat/completions", Duration::from_secs(60)),
        "generate_image" => ("images/generations", Duration::from_secs(120)),
        _ => anyhow::bail!("unsupported inference task"),
    };
    let client = crate::pool::direct()?;
    let mut req = client
        .post(format!("{}/{path}", base.trim_end_matches('/')))
        .timeout(timeout)
        .json(body);
    if !key.is_empty() {
        req = req.bearer_auth(key);
    }
    crate::pool::runtime()?.block_on(super::subscription::cancellable(cancel, async {
        let mut response =
            super::checked(req.send().await.map_err(super::transport_error)?).await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(super::transport_error)? {
            ensure!(
                bytes.len() + chunk.len() <= 12 * 1024 * 1024,
                "inference response exceeds 12 MiB"
            );
            bytes.extend_from_slice(&chunk);
        }
        Ok(serde_json::from_slice(&bytes)?)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };

    #[test]
    fn consecutive_inference_requests_reuse_one_pooled_connection() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", server.local_addr().unwrap());
        let accepted = Arc::new(AtomicUsize::new(0));
        let counter = accepted.clone();
        thread::spawn(move || {
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                counter.fetch_add(1, Ordering::SeqCst);
                thread::spawn(move || {
                    let body = json!({"ok": true}).to_string();
                    let mut pending = Vec::new();
                    let mut buf = [0; 4096];
                    loop {
                        let Ok(n) = stream.read(&mut buf) else { return };
                        if n == 0 {
                            return;
                        }
                        pending.extend_from_slice(&buf[..n]);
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
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        )
                        .unwrap();
                    }
                });
            }
        });

        for _ in 0..2 {
            let reply = request(&endpoint, "", "classify", &json!({}), &Cancel::default()).unwrap();
            assert_eq!(reply["ok"], true);
        }
        assert_eq!(accepted.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn mid_body_truncation_maps_to_transient_failure() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", server.local_addr().unwrap());
        let worker = thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut buf = [0; 2048];
            let _ = stream.read(&mut buf);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n{\"partial")
                .unwrap();
            drop(stream);
        });
        let err = request(&endpoint, "", "classify", &json!({}), &Cancel::default()).unwrap_err();
        assert!(err.is::<panda_core::TransientFailure>(), "{err}");
        worker.join().unwrap();
    }
}
