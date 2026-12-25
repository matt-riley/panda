use super::*;
use anyhow::{Context, Result, bail, ensure};
use reqwest::{Client, Url, header::HeaderValue};
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
};

pub(super) const VERSION: &str = "2025-06-18";
const LIMIT: usize = 4 * 1024 * 1024;

#[derive(Debug)]
pub(super) struct Disconnected;
impl std::fmt::Display for Disconnected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MCP HTTP connection or session ended")
    }
}
impl std::error::Error for Disconnected {}

#[derive(Debug)]
pub(super) struct LoginRequired;
impl std::fmt::Display for LoginRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MCP login required")
    }
}
impl std::error::Error for LoginRequired {}

pub(super) enum Connection {
    Stdio {
        child: Child,
        // Keep the per-server directory alive until shutdown and remove it on drop.
        _scratch: Option<tempfile::TempDir>,
        input: ChildStdin,
        output: BufReader<ChildStdout>,
        line: Vec<u8>,
    },
    Http {
        client: Client,
        url: Url,
        session: Option<HeaderValue>,
        credentials: Option<auth::Credentials>,
    },
}

impl Connection {
    pub fn open(
        spec: &ServerSpec,
        root: &Path,
        sandbox: Option<&crate::sandbox::Native>,
        credentials: Option<auth::Credentials>,
    ) -> Result<Self> {
        match (&spec.command, &spec.url) {
            (Some(program), None) => {
                let (mut c, scratch) = if let Some(native) = sandbox {
                    ensure!(
                        !spec.env.contains_key("HOME") && !spec.env.contains_key("TMPDIR"),
                        "Panda sets HOME and TMPDIR for project MCP servers"
                    );
                    let args = spec.args.iter().map(String::as_str).collect::<Vec<_>>();
                    let (command, scratch) =
                        native.project_server_command(root, Path::new(program), &args)?;
                    (Command::from(command), Some(scratch))
                } else {
                    let mut c = Command::new(program);
                    c.args(&spec.args).current_dir(root).env_clear();
                    for name in ["PATH", "HOME", "LANG", "LC_ALL", "TMPDIR", "SystemRoot"] {
                        if let Some(v) = std::env::var_os(name) {
                            c.env(name, v);
                        }
                    }
                    (c, None)
                };
                c.envs(&spec.env)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .kill_on_drop(true)
                    .process_group(0);
                let mut child = c.spawn().context("starting MCP server")?;
                let input = child.stdin.take().context("missing MCP stdin")?;
                let output = BufReader::new(child.stdout.take().context("missing MCP stdout")?);
                Ok(Self::Stdio {
                    child,
                    _scratch: scratch,
                    input,
                    output,
                    line: Vec::new(),
                })
            }
            (None, Some(raw)) => {
                ensure!(
                    sandbox.is_none(),
                    "project MCP configuration supports only local stdio commands; configure HTTP servers in $PANDA_HOME/mcp.json"
                );
                let url = Url::parse(raw)?;
                ensure!(
                    matches!(url.scheme(), "https" | "http")
                        && url.username().is_empty()
                        && url.password().is_none(),
                    "invalid MCP HTTP URL"
                );
                Ok(Self::Http {
                    client: Client::builder()
                        .redirect(reqwest::redirect::Policy::none())
                        .build()?,
                    url,
                    session: None,
                    credentials,
                })
            }
            _ => bail!("specify one MCP command or url"),
        }
    }
    async fn write(input: &mut ChildStdin, body: &Value) -> Result<()> {
        let mut line = serde_json::to_vec(body)?;
        ensure!(line.len() <= LIMIT, "MCP request too large");
        line.push(b'\n');
        input.write_all(&line).await?;
        input.flush().await?;
        Ok(())
    }
    pub async fn exchange(&mut self, body: Value, id: Option<u64>) -> Result<Value> {
        match self {
            Self::Stdio {
                input,
                output,
                line,
                ..
            } => {
                Self::write(input, &body).await?;
                let Some(id) = id else { return Ok(Value::Null) };
                loop {
                    loop {
                        let buf = output.fill_buf().await?;
                        ensure!(!buf.is_empty(), "MCP server disconnected");
                        let end = buf.iter().position(|b| *b == b'\n');
                        let n = end.map_or(buf.len(), |i| i + 1);
                        ensure!(line.len() + n <= LIMIT, "MCP frame too large");
                        line.extend_from_slice(&buf[..n]);
                        output.consume(n);
                        if end.is_some() {
                            break;
                        }
                    }
                    let message: Value =
                        serde_json::from_slice(&*line).context("invalid MCP JSON-RPC frame")?;
                    line.clear();
                    if message.get("method").is_some() && message.get("id").is_some() {
                        let reply = if message["method"] == "ping" {
                            json!({"jsonrpc":"2.0","id":message["id"],"result":{}})
                        } else {
                            json!({"jsonrpc":"2.0","id":message["id"],"error":{"code":-32601,"message":"Unsupported client method"}})
                        };
                        Self::write(input, &reply).await?;
                    } else if let Some(payload) = response(&message, id, false)? {
                        return Ok(payload);
                    }
                }
            }
            Self::Http {
                client,
                url,
                session,
                credentials,
            } => {
                let mut req = client
                    .post(url.clone())
                    .header("accept", "application/json, text/event-stream")
                    .json(&body);
                if body["method"] != "initialize" {
                    req = req.header("MCP-Protocol-Version", VERSION);
                }
                if let Some(s) = session.as_ref() {
                    req = req.header("Mcp-Session-Id", s);
                }
                if let Some(auth) = credentials {
                    req = req.header(
                        reqwest::header::AUTHORIZATION,
                        auth.token()?.ok_or(LoginRequired)?,
                    );
                }
                let mut res = req.send().await.map_err(|_| Disconnected)?;
                if res.status() == reqwest::StatusCode::UNAUTHORIZED && credentials.is_some() {
                    return Err(LoginRequired.into());
                }
                if res.status() == reqwest::StatusCode::NOT_FOUND && session.is_some() {
                    return Err(Disconnected.into());
                }
                ensure!(
                    res.status().is_success(),
                    "MCP HTTP status {}",
                    res.status().as_u16()
                );
                if body["method"] == "initialize" {
                    *session = res.headers().get("Mcp-Session-Id").cloned();
                }
                let Some(id) = id else { return Ok(Value::Null) };
                let sse = res
                    .headers()
                    .get("content-type")
                    .and_then(|s| s.to_str().ok())
                    .is_some_and(is_sse_content_type);
                let mut bytes = Vec::new();
                let mut event = String::new();
                while let Some(chunk) = res.chunk().await.map_err(|_| Disconnected)? {
                    ensure!(
                        bytes.len() + event.len() + chunk.len() <= LIMIT,
                        "MCP HTTP response too large"
                    );
                    bytes.extend_from_slice(&chunk);
                    if sse {
                        let mut pos = 0;
                        while let Some(rel) = bytes[pos..].iter().position(|b| *b == b'\n') {
                            let end = pos + rel;
                            let line =
                                std::str::from_utf8(&bytes[pos..end])?.trim_end_matches('\r');
                            pos = end + 1;
                            if line.is_empty() && !event.is_empty() {
                                let message = serde_json::from_str(&event)?;
                                event.clear();
                                if let Some(payload) =
                                    response(&message, id, credentials.is_some())?
                                {
                                    return Ok(payload);
                                }
                            } else if let Some(data) = line.strip_prefix("data:") {
                                event.push_str(data.strip_prefix(' ').unwrap_or(data));
                                event.push('\n');
                            }
                        }
                        if pos > 0 {
                            bytes.drain(..pos);
                        }
                    }
                }
                if sse {
                    return Err(Disconnected.into());
                }
                response(&serde_json::from_slice(&bytes)?, id, credentials.is_some())?
                    .context("MCP response ID mismatch")
            }
        }
    }
    pub async fn close(&mut self) {
        match self {
            Self::Stdio { child, input, .. } => {
                let _ = input.shutdown().await;
                if let Some(pid) = child.id() {
                    unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
                }
                let _ = child.wait().await;
            }
            Self::Http {
                client,
                url,
                session: Some(id),
                credentials,
            } => {
                let mut req = client.delete(url.clone());
                if let Some(auth) = credentials {
                    let Ok(Some(token)) = auth.token() else {
                        return;
                    };
                    req = req.header(reqwest::header::AUTHORIZATION, token);
                }
                let _ = req
                    .header("Mcp-Session-Id", id.clone())
                    .header("MCP-Protocol-Version", VERSION)
                    .timeout(Duration::from_secs(2))
                    .send()
                    .await;
            }
            _ => {}
        }
    }
}
fn is_sse_content_type(header: &str) -> bool {
    header
        .split(';')
        .next()
        .is_some_and(|media_type| media_type.trim().eq_ignore_ascii_case("text/event-stream"))
}

fn response(msg: &Value, id: u64, authenticated: bool) -> Result<Option<Value>> {
    ensure!(msg["jsonrpc"] == "2.0", "invalid MCP JSON-RPC version");
    if msg.get("method").is_some() || msg["id"].as_u64() != Some(id) {
        return Ok(None);
    }
    if let Some(err) = msg.get("error") {
        if authenticated {
            bail!(
                "MCP server reported a request error (code {})",
                err["code"].as_i64().unwrap_or(-32603)
            );
        }
        bail!(
            "MCP error {}: {}",
            err["code"],
            err["message"].as_str().unwrap_or("request failed")
        )
    }
    ensure!(
        !authenticated || msg["result"]["isError"] != true,
        "authenticated MCP tool reported an error"
    );
    Ok(Some(
        msg.get("result")
            .context("MCP response missing result")?
            .clone(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{io::AsyncReadExt, net::TcpListener};

    #[test]
    fn sse_content_type_matches_rfc9110_case_and_whitespace() {
        assert!(is_sse_content_type("text/event-stream"));
        assert!(is_sse_content_type("Text/Event-Stream; charset=utf-8"));
        assert!(is_sse_content_type("  TEXT/EVENT-STREAM ; charset=utf-8"));
        assert!(is_sse_content_type("text/event-stream\t;charset=utf-8"));
        assert!(!is_sse_content_type("application/json"));
        assert!(!is_sse_content_type("text/event-stream-extra"));
        assert!(!is_sse_content_type(""));
    }

    #[tokio::test]
    async fn http_sse_parses_chunked_multiline_and_case_insensitive_header() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = socket.read(&mut buf).await.unwrap();

            // Send response headers with mixed-case Content-Type and OWS around ';',
            // followed by chunked SSE events split across writes and with CRLF endings.
            let headers = concat!(
                "HTTP/1.1 200 OK\r\n",
                "Content-Type: Text/Event-Stream ; charset=utf-8\r\n",
                "Transfer-Encoding: chunked\r\n",
                "\r\n"
            );
            socket.write_all(headers.as_bytes()).await.unwrap();

            let chunks = [
                ": comment line\r\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\r\n\r\n",
                "event: message\r\ndata: {\"jsonrpc\":\"2.0\",",
                "\"id\":7,\n",
                "data: \"result\":{\"answer\":42}}\r\n\r\n",
            ];
            for chunk in chunks {
                let frame = format!("{:x}\r\n{}\r\n", chunk.len(), chunk);
                socket.write_all(frame.as_bytes()).await.unwrap();
                socket.flush().await.unwrap();
            }
            socket.write_all(b"0\r\n\r\n").await.unwrap();
            socket.flush().await.unwrap();
        });

        let dir = tempfile::tempdir().unwrap();
        let spec: ServerSpec = serde_json::from_value(json!({
            "url": format!("http://{addr}/mcp")
        }))
        .unwrap();
        let mut conn = Connection::open(&spec, dir.path(), None, None).unwrap();
        let result = conn
            .exchange(
                json!({"jsonrpc":"2.0","id":7,"method":"tools/list"}),
                Some(7),
            )
            .await
            .unwrap();
        assert_eq!(result, json!({"answer": 42}));
        server.await.unwrap();
    }
}
