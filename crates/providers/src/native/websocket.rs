use super::*;
use anyhow::Context;
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{self, client::IntoClientRequest},
};

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    #[default]
    Sse,
    Websocket,
    Auto,
}

const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

fn ws_transport_error(error: tungstenite::Error, context: &'static str) -> anyhow::Error {
    match error {
        tungstenite::Error::Io(_)
        | tungstenite::Error::Tls(_)
        | tungstenite::Error::ConnectionClosed
        | tungstenite::Error::AlreadyClosed
        | tungstenite::Error::Protocol(
            tungstenite::error::ProtocolError::HandshakeIncomplete
            | tungstenite::error::ProtocolError::ResetWithoutClosingHandshake,
        ) => panda_core::TransientFailure {
            reason: format!("provider WebSocket connection interrupted ({context})"),
            retry_after: None,
        }
        .into(),
        other => anyhow::Error::from(other).context(context),
    }
}

pub(super) async fn request(
    api: &NativeApi,
    body: &mut Value,
    cancel: &Cancel,
    emit: &mut Emit<'_>,
) -> Result<Option<(String, Vec<Call>)>> {
    let mut url = api.url()?;
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    url.set_scheme(scheme)
        .map_err(|_| anyhow::anyhow!("invalid WebSocket endpoint"))?;
    let mut request = url.as_str().into_client_request()?;
    if !api.api.key.is_empty() {
        let (name, value) = if api.family == Family::Azure {
            ("api-key", api.api.key.clone())
        } else {
            ("authorization", format!("Bearer {}", api.api.key))
        };
        request.headers_mut().insert(name, value.parse()?);
    }
    let (mut socket, _) = match connect_async(request).await {
        Ok(connection) => connection,
        Err(tungstenite::Error::Http(r))
            if api.transport == Transport::Auto
                && matches!(r.status().as_u16(), 404 | 405 | 426 | 501) =>
        {
            return Ok(None);
        }
        Err(tungstenite::Error::Http(r))
            if matches!(r.status().as_u16(), 408 | 429 | 500 | 502 | 503 | 504 | 529) =>
        {
            let delay = r
                .headers()
                .get("Retry-After")
                .and_then(|v| v.to_str().ok())
                .and_then(crate::retry_after);
            return Err(panda_core::TransientFailure {
                reason: format!("WebSocket handshake failed ({})", r.status()),
                retry_after: delay,
            }
            .into());
        }
        Err(tungstenite::Error::Http(r)) => bail!("WebSocket handshake failed ({})", r.status()),
        Err(error) => {
            return Err(ws_transport_error(
                error,
                "could not establish provider WebSocket",
            ));
        }
    };
    let fields = body.as_object_mut().context("invalid Responses request")?;
    fields.remove("stream");
    fields.insert("type".into(), json!("response.create"));
    // A failed write may already have reached the provider.
    cancel.mark_response_started();
    socket
        .send(tungstenite::Message::text(body.to_string()))
        .await
        .map_err(|e| ws_transport_error(e, "sending response.create"))?;
    let mut decoder = wire::Responses::default();
    let mut total: usize = 0;
    while !decoder.complete() {
        let message = socket
            .next()
            .await
            .context("incomplete WebSocket response")?
            .map_err(|e| ws_transport_error(e, "reading WebSocket response"))?;
        match message {
            tungstenite::Message::Text(text) => {
                total = total.saturating_add(text.len());
                ensure!(total <= MAX_RESPONSE_BYTES, "response size limit");
                decoder.event(serde_json::from_str(&text)?, emit)?
            }
            tungstenite::Message::Ping(_) => socket
                .flush()
                .await
                .map_err(|e| ws_transport_error(e, "flushing WebSocket pong"))?,
            tungstenite::Message::Pong(_) => (),
            _ => bail!("incomplete or invalid WebSocket response"),
        }
    }
    let replay = std::mem::take(&mut decoder.replay);
    let reply = decoder.finish()?;
    api.replay(replay, emit);
    Ok(Some(reply))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn test_api(endpoint: String, transport: Transport) -> NativeApi {
        NativeApi {
            transport,
            family: Family::Responses,
            provider: "openai-api".into(),
            api: Api {
                endpoint,
                model: "gpt-test".into(),
                key: String::new(),
            },
            max_tokens: 1024,
            images: false,
        }
    }

    #[test]
    fn handshake_transient_status_and_io_errors_map_to_transient_failure() {
        let rt = crate::pool::runtime().unwrap();
        rt.block_on(async {
            // 1. 429 with Retry-After -> TransientFailure with retry_after
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let endpoint = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                sock.write_all(
                    b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 7\r\nContent-Length: 0\r\n\r\n",
                )
                .await
                .unwrap();
            });
            let api = test_api(endpoint, Transport::Websocket);
            let mut body = json!({"model":"gpt-test","stream":true});
            let err = request(&api, &mut body, &Cancel::default(), &mut |_| {})
                .await
                .unwrap_err();
            let transient = err.downcast_ref::<panda_core::TransientFailure>().unwrap();
            assert_eq!(transient.retry_after, Some(Duration::from_secs(7)));
            server.await.unwrap();

            // 2. 503 -> TransientFailure
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let endpoint = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                sock.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
                    .await
                    .unwrap();
            });
            let api = test_api(endpoint, Transport::Auto);
            let mut body = json!({"model":"gpt-test","stream":true});
            let err = request(&api, &mut body, &Cancel::default(), &mut |_| {})
                .await
                .unwrap_err();
            assert!(err.is::<panda_core::TransientFailure>());
            server.await.unwrap();

            // 3. Transport I/O EOF during handshake -> TransientFailure
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let endpoint = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                let (sock, _) = listener.accept().await.unwrap();
                drop(sock);
            });
            let api = test_api(endpoint, Transport::Websocket);
            let mut body = json!({"model":"gpt-test","stream":true});
            let err = request(&api, &mut body, &Cancel::default(), &mut |_| {})
                .await
                .unwrap_err();
            assert!(err.is::<panda_core::TransientFailure>());
            server.await.unwrap();
        });
    }

    #[test]
    fn websocket_enforces_16_mib_cumulative_response_limit() {
        let rt = crate::pool::runtime().unwrap();
        rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let endpoint = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
                let first = ws.next().await.unwrap().unwrap();
                let sent: Value = serde_json::from_str(first.to_text().unwrap()).unwrap();
                assert_eq!(sent["type"], "response.create");
                assert!(sent.get("stream").is_none());

                let chunk = "a".repeat(1024 * 1024);
                let frame = json!({"type":"response.output_text.delta","delta":chunk}).to_string();
                for _ in 0..17 {
                    if ws
                        .send(tungstenite::Message::text(frame.clone()))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            });
            let api = test_api(endpoint, Transport::Websocket);
            let mut body = json!({"model":"gpt-test","stream":true});
            let err = request(&api, &mut body, &Cancel::default(), &mut |_| {})
                .await
                .unwrap_err();
            assert!(err.to_string().contains("response size limit"), "{err}");
            server.await.unwrap();
        });
    }
}
