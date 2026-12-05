//! One process-wide async runtime with the HTTP clients bound to it.
//!
//! A turn can make one model request per tool round. Building a fresh runtime and
//! client for each request threw away the connection pool, so every round paid DNS,
//! TCP and TLS again. Pooled connections belong to the runtime that drives them, so
//! the runtime and its clients live together for the life of the process and are
//! never dropped. `block_on` may be called from any thread outside the runtime.
use anyhow::Result;
use reqwest::Client;
use std::sync::OnceLock;
use tokio::runtime::Runtime;

pub(crate) fn runtime() -> Result<&'static Runtime> {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    get_or_try(&RUNTIME, || {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("panda-http")
            .enable_all()
            .build()
    })
}

/// Default policy, as `reqwest::Client::new()`: OpenAI-compatible chat endpoints.
pub(crate) fn plain() -> Result<&'static Client> {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    get_or_try(&CLIENT, || Client::builder().build())
}

/// No redirects: native provider families.
pub(crate) fn direct() -> Result<&'static Client> {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    get_or_try(&CLIENT, || {
        Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
    })
}

/// Subscription requests: no redirects, a Panda user agent and a connect timeout.
pub(crate) fn subscription() -> Result<&'static Client> {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    get_or_try(&CLIENT, crate::subscription::client_builder)
}

fn get_or_try<T, E: Into<anyhow::Error>>(
    cell: &'static OnceLock<T>,
    build: impl FnOnce() -> Result<T, E>,
) -> Result<&'static T> {
    if let Some(value) = cell.get() {
        return Ok(value);
    }
    let value = build().map_err(Into::into)?;
    Ok(cell.get_or_init(|| value))
}
