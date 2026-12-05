//! User-owned OpenAI-compatible providers from the state directory's models.json.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    #[serde(default)]
    pub providers: BTreeMap<String, Endpoint>,
    #[serde(default, rename = "virtualModels")]
    pub routes: BTreeMap<String, crate::routing::Route>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Endpoint {
    #[serde(default)]
    pub transport: panda_providers::native::Transport,
    pub base_url: String,
    pub api_key: Option<String>,
    pub api: Option<String>,
    pub models: Vec<Model>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Model {
    #[serde(default)]
    pub inference: BTreeSet<String>,
    pub id: String,
    pub name: Option<String>,
    pub context_window: u64,
    pub max_tokens: u64,
    #[serde(default = "text_only")]
    pub input: Vec<String>,
    pub cost: Option<panda_core::TokenPrices>,
}

/// How a provider ID is served; see [`Catalog::resolve`].
pub enum ProviderKind<'a> {
    /// The virtual `router` provider over `virtualModels`.
    Router,
    /// A user-owned endpoint from models.json.
    Custom(&'a Endpoint),
    /// The built-in ChatGPT subscription.
    Subscription(&'static crate::builtins::Builtin),
    /// A built-in API-key provider.
    Builtin(&'static crate::builtins::Builtin),
}

fn text_only() -> Vec<String> {
    vec!["text".into()]
}
pub fn valid_provider(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id.as_bytes()[0].is_ascii_alphabetic()
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
}

impl Catalog {
    pub fn read(state: &Path) -> Result<Self> {
        let path = state.join("models.json");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let result: Self =
            serde_json::from_slice(&fs::read(&path)?).context("invalid models.json")?;
        for (id, ep) in &result.providers {
            ensure!(
                valid_provider(id) && !matches!(id.as_str(), "openai" | "codex" | "router"),
                "invalid models.json provider id {id}"
            );
            let url = panda_providers::endpoint_url(&ep.base_url)
                .with_context(|| format!("invalid baseUrl for {id} in models.json"))?;
            ensure!(url, "invalid baseUrl for {id} in models.json");
            ensure!(
                ep.api
                    .as_deref()
                    .is_none_or(|api| api == "openai-completions"
                        || panda_providers::native::Family::parse(api).is_ok()),
                "unsupported API for {id} in models.json"
            );
            ensure!(
                ep.transport != panda_providers::native::Transport::Websocket
                    || matches!(
                        ep.api.as_deref(),
                        Some("openai-responses" | "azure-openai-responses")
                    ),
                "WebSocket transport requires a Responses API for {id}"
            );
            if let Some(key) = &ep.api_key {
                ensure!(
                    !key.trim().is_empty() && !key.starts_with('!'),
                    "invalid apiKey for {id} in models.json"
                );
            }
            ensure!(!ep.models.is_empty(), "no models for {id} in models.json");
            let mut seen = BTreeSet::new();
            for model in &ep.models {
                ensure!(
                    model
                        .inference
                        .iter()
                        .all(|t| matches!(t.as_str(), "generate_image" | "classify"))
                        && (model.inference.is_empty()
                            || ep.api.as_deref().is_none_or(|a| a == "openai-completions")),
                    "unsupported inference capability or API family for {id}/{}",
                    model.id
                );

                ensure!(
                    !model.id.is_empty()
                        && !model.id.chars().any(char::is_whitespace)
                        && seen.insert(&model.id),
                    "empty, duplicate or invalid model ID for {id}"
                );
                ensure!(
                    model.context_window >= model.max_tokens && model.max_tokens > 0,
                    "invalid contextWindow/maxTokens for {id}/{}",
                    model.id
                );
                ensure!(
                    model.input.iter().any(|s| s == "text")
                        && model.input.iter().all(|s| s == "text" || s == "image"),
                    "invalid input capabilities for {id}/{}",
                    model.id
                );
                ensure!(
                    model.cost.as_ref().is_none_or(|p| p.valid()),
                    "invalid cost for {id}/{}",
                    model.id
                );
            }
        }
        for (name, route) in &result.routes {
            ensure!(
                !name.is_empty() && !name.chars().any(char::is_whitespace),
                "invalid virtual model ID"
            );
            for target in route.targets() {
                ensure!(
                    target.provider != "router" && !target.model.is_empty(),
                    "virtual model {name} must target a physical model"
                );
                if let Some(ep) = result.providers.get(&target.provider) {
                    ep.model(&target.model)?;
                } else {
                    ensure!(
                        crate::builtins::builtin(&target.provider).is_some(),
                        "unknown backing provider {}",
                        target.provider
                    );
                }
            }
        }
        Ok(result)
    }

    /// What kind of provider `id` names. Custom endpoints from models.json
    /// shadow built-ins of the same ID; `router` can never be a custom ID.
    pub fn resolve(&self, id: &str) -> Option<ProviderKind<'_>> {
        use crate::builtins::Wire;
        if id == "router" {
            return Some(ProviderKind::Router);
        }
        if let Some(ep) = self.providers.get(id) {
            return Some(ProviderKind::Custom(ep));
        }
        crate::builtins::builtin(id).map(|b| match b.wire {
            Wire::Codex => ProviderKind::Subscription(b),
            Wire::Chat(_) | Wire::Native => ProviderKind::Builtin(b),
        })
    }

    pub fn ids(&self) -> Vec<&str> {
        let mut ids: Vec<&str> = crate::builtins::ids().collect();
        ids.extend(
            self.providers
                .keys()
                .map(String::as_str)
                .filter(|id| crate::builtins::builtin(id).is_none()),
        );
        ids.extend((!self.routes.is_empty()).then_some("router"));
        ids
    }
}

impl Endpoint {
    pub fn url(&self) -> String {
        format!("{}/chat/completions", self.base_url.trim_end_matches('/'))
    }
    pub fn model(&self, id: &str) -> Result<&Model> {
        self.models
            .iter()
            .find(|m| m.id == id)
            .with_context(|| format!("model {id} missing from models.json"))
    }
    pub fn key(&self, state: &Path, id: &str) -> Result<String> {
        let Some(config) = self.api_key.as_deref() else {
            return Ok(String::new());
        };
        let key = if config
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        {
            crate::read_key(state, config, id)
                .with_context(|| format!("set {config} or use :login {id}"))?
        } else {
            config.to_owned()
        };
        ensure!(!key.trim().is_empty(), "empty credential for {id}");
        Ok(key.trim().into())
    }
}

/// A built-in provider's cached model listing, stored as `catalog-{id}.json`.
#[derive(Serialize, Deserialize, Default)]
pub struct Listing {
    /// Model IDs with their context windows.
    pub models: Vec<(String, Option<u64>)>,
    #[serde(default)]
    pub prices: BTreeMap<String, panda_core::TokenPrices>,
    #[serde(default)]
    pub output_limits: BTreeMap<String, u64>,
    #[serde(default)]
    pub efforts: BTreeMap<String, Vec<String>>,
}

/// Earlier releases stored only the model rows in `catalog-{id}.json`.
#[derive(Deserialize)]
#[serde(untagged)]
enum StoredListing {
    Legacy(Vec<(String, Option<u64>)>),
    Current(Listing),
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        result => Ok(Some(result?)),
    }
}
/// As a resource: no symlink anywhere in the path, a regular file, at most 1 MiB.
fn read_resource(path: &Path) -> Result<Option<Vec<u8>>> {
    Ok(panda_local::resources::optional_text(path)?.map(String::into_bytes))
}

type Reader = fn(&Path) -> Result<Option<Vec<u8>>>;

/// An optional legacy side file. Each is metadata recovered on its own: if it is
/// unreadable or malformed it counts as a cache miss, so it can never break the
/// model rows or another field.
fn read_legacy<T: serde::de::DeserializeOwned + Default>(read: Reader, path: &Path) -> T {
    read(path)
        .ok()
        .flatten()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

impl Listing {
    /// The cached listing for `id`, empty when none is cached.
    pub fn read(state: &Path, id: &str) -> Result<Self> {
        Self::read_with(state, id, read_optional)
    }
    /// For the Codemode model list, which reads on behalf of scripts: refuse symlinks
    /// and oversized files as other script-facing resources do.
    pub fn read_resource(state: &Path, id: &str) -> Result<Self> {
        Self::read_with(state, id, read_resource)
    }
    fn read_with(state: &Path, id: &str, read: Reader) -> Result<Self> {
        if !valid_provider(id) {
            return Ok(Self::default());
        }
        let models = match read(&state.join(format!("catalog-{id}.json")))? {
            Some(bytes) => match serde_json::from_slice(&bytes)? {
                StoredListing::Current(listing) => return Ok(listing),
                StoredListing::Legacy(models) => models,
            },
            None => Vec::new(),
        };
        // Earlier releases kept the rest in side files beside the model rows.
        let subscription = crate::builtins::builtin(id)
            .is_some_and(|b| matches!(b.wire, crate::builtins::Wire::Codex));
        Ok(Self {
            models,
            prices: read_legacy(read, &state.join(format!("catalog-{id}-prices.json"))),
            output_limits: read_legacy(read, &state.join(format!("catalog-{id}-output.json"))),
            efforts: if subscription {
                read_legacy(read, &state.join("codex-efforts.json"))
            } else {
                BTreeMap::new()
            },
        })
    }

    pub fn write(&self, state: &Path, id: &str) -> Result<()> {
        crate::write_json_atomic(state, state.join(format!("catalog-{id}.json")), self)
    }

    pub fn window(&self, model: &str) -> Option<u64> {
        self.models
            .iter()
            .find(|(m, _)| m == model)
            .and_then(|(_, n)| *n)
    }

    pub fn output_limit(&self, model: &str) -> Option<u64> {
        self.output_limits.get(model).copied().filter(|&n| n > 0)
    }
}

pub fn logged_out(state: &Path, id: &str) -> Result<bool> {
    ensure!(valid_provider(id), "invalid provider ID");
    Ok(state.join(format!("{id}.logged-out")).try_exists()?)
}
pub fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => Ok(result?),
    }
}

type ModelRows = Vec<(String, String)>;

struct ScopePattern {
    matcher: globset::GlobMatcher,
    effort: Option<String>,
}
fn patterns(scope: &str) -> Result<Vec<ScopePattern>> {
    scope
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|part| {
            let (pattern, effort) = part
                .trim()
                .rsplit_once(':')
                .map_or((part.trim(), None), |(p, e)| (p, Some(e.to_owned())));
            ensure!(!pattern.is_empty(), "empty model pattern");
            let glob = if pattern.contains(['*', '?', '[']) {
                pattern.into()
            } else {
                format!("*{}*", globset::escape(pattern))
            };
            Ok(ScopePattern {
                matcher: globset::GlobBuilder::new(&glob)
                    .case_insensitive(true)
                    .build()?
                    .compile_matcher(),
                effort,
            })
        })
        .collect()
}
pub fn scope_effort(scope: &str, provider: &str, model: &str) -> Result<Option<String>> {
    Ok(patterns(scope)?
        .into_iter()
        .find(|p| p.matcher.is_match(model) || p.matcher.is_match(format!("{provider}/{model}")))
        .and_then(|p| p.effort))
}
pub fn available_models(state: &Path, scope: &str) -> Result<(ModelRows, Vec<String>)> {
    let catalog = Catalog::read(state)?;
    let patterns = patterns(scope)?;
    let mut rows = Vec::new();
    let mut errors = Vec::new();
    for id in catalog.ids() {
        if !crate::configured(state, id)? {
            continue;
        }
        match crate::model_entries(state, id, true) {
            Ok(models) => rows.extend(
                models
                    .into_iter()
                    .filter(|(m, _)| {
                        catalog.providers.contains_key(id) || crate::canonical_model(id, m).0 == id
                    })
                    .map(|(m, _)| (id.to_owned(), m)),
            ),
            Err(e) => errors.push(format!("{id}: {e:#}")),
        }
    }
    if patterns.is_empty() {
        return Ok((rows, errors));
    }
    let mut filtered = Vec::new();
    for pat in patterns {
        for (id, m) in &rows {
            if (pat.matcher.is_match(m) || pat.matcher.is_match(format!("{id}/{m}")))
                && !filtered.contains(&(id.clone(), m.clone()))
            {
                filtered.push((id.clone(), m.clone()));
            }
        }
    }
    Ok((filtered, errors))
}

/// Return public wire metadata. Keep provider credentials in the connection factory.
pub fn rpc_model(state: &Path, id: &panda_core::ModelId) -> Result<serde_json::Value> {
    use serde_json::json;
    ensure!(valid_provider(&id.provider), "invalid model provider");
    let configured = Catalog::read(state)?;
    let builtin = match configured.resolve(&id.provider) {
        Some(ProviderKind::Custom(endpoint)) => {
            let m = endpoint.model(&id.model)?;
            let mut value = json!({"id":m.id,"name":m.name.as_ref().unwrap_or(&m.id),"provider":id.provider,
                "api":endpoint.api.as_deref().unwrap_or("openai-completions"),"baseUrl":endpoint.base_url,"reasoning":true,"input":m.input,"contextWindow":m.context_window,"maxTokens":m.max_tokens});
            if let Some(cost) = &m.cost {
                value["cost"] = json!(cost);
            }
            return Ok(value);
        }
        Some(ProviderKind::Router) => {
            let route = configured
                .routes
                .get(&id.model)
                .context("unknown virtual model")?;
            return Ok(
                json!({"id":id.model,"name":id.model,"provider":id.provider,"contextWindow":route.window(&configured),
                "reasoning":!route.efforts.is_empty(),"input":if route.image.is_some(){vec!["text","image"]}else{vec!["text"]}}),
            );
        }
        Some(ProviderKind::Subscription(b) | ProviderKind::Builtin(b)) => Some(b),
        None => None,
    };
    let Some((builtin, (api, url))) = builtin.and_then(|b| Some((b, b.rpc_wire()?))) else {
        return Ok(json!({"id":id.model,"name":id.model,"provider":id.provider}));
    };
    let mut value = json!({"id":id.model,"name":id.model,"provider":id.provider,"api":api,"baseUrl":url,
        "reasoning":true,"input":if builtin.images{vec!["text","image"]}else{vec!["text"]}});
    let listing = Listing::read(state, &id.provider)?;
    if let Some(n) = listing.window(&id.model) {
        value["contextWindow"] = json!(n);
    }
    if let Some(n) = listing.output_limit(&id.model) {
        value["maxTokens"] = json!(n);
    }
    if let Some(cost) = listing.prices.get(&id.model) {
        value["cost"] = json!(cost);
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::Listing;
    use std::fs;

    #[test]
    fn a_bad_legacy_side_file_leaves_the_model_rows_usable() {
        let temp = tempfile::tempdir().unwrap();
        let dir = &temp.path().canonicalize().unwrap();
        fs::write(dir.join("catalog-openai-codex.json"), r#"[["gpt",400000]]"#).unwrap();
        fs::write(dir.join("codex-efforts.json"), "not json").unwrap();
        for listing in [
            Listing::read(dir, "openai-codex").unwrap(),
            Listing::read_resource(dir, "openai-codex").unwrap(),
        ] {
            assert_eq!(listing.window("gpt"), Some(400000));
            assert!(listing.efforts.is_empty());
        }
        fs::write(dir.join("catalog-openrouter.json"), r#"[["m",8]]"#).unwrap();
        fs::write(dir.join("catalog-openrouter-prices.json"), "{").unwrap();
        fs::write(dir.join("catalog-openrouter-output.json"), r#"{"m":4}"#).unwrap();
        let listing = Listing::read(dir, "openrouter").unwrap();
        assert_eq!(listing.window("m"), Some(8));
        assert!(listing.prices.is_empty());
        assert_eq!(listing.output_limit("m"), Some(4));
    }

    #[test]
    fn script_facing_listing_refuses_a_symlinked_cache() {
        let temp = tempfile::tempdir().unwrap();
        // Canonical, so the only symlink in the path is the cache file itself.
        let dir = &temp.path().canonicalize().unwrap();
        fs::write(dir.join("elsewhere.json"), r#"[["m",1]]"#).unwrap();
        std::os::unix::fs::symlink(
            dir.join("elsewhere.json"),
            dir.join("catalog-openrouter.json"),
        )
        .unwrap();
        assert!(Listing::read_resource(dir, "openrouter").is_err());
        assert_eq!(Listing::read(dir, "openrouter").unwrap().models.len(), 1);
    }

    #[test]
    fn listing_reads_the_legacy_layout() {
        let state = tempfile::tempdir().unwrap();
        let dir = state.path();
        fs::write(
            dir.join("catalog-openrouter.json"),
            r#"[["a/one",8192],["a/two",null]]"#,
        )
        .unwrap();
        fs::write(
            dir.join("catalog-openrouter-output.json"),
            r#"{"a/one":128,"a/two":0}"#,
        )
        .unwrap();
        fs::write(
            dir.join("catalog-openrouter-prices.json"),
            r#"{"a/one":{"input":1.0,"output":2.0}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("codex-efforts.json"),
            r#"{"gpt-x":["low","high"]}"#,
        )
        .unwrap();

        let listing = Listing::read(dir, "openrouter").unwrap();
        assert_eq!(listing.models.len(), 2);
        assert_eq!(listing.window("a/one"), Some(8192));
        assert_eq!(listing.window("a/two"), None);
        assert_eq!(listing.output_limit("a/one"), Some(128));
        assert_eq!(listing.output_limit("a/two"), None);
        assert_eq!(listing.prices["a/one"].output, 2.0);
        assert!(
            listing.efforts.is_empty(),
            "efforts belong to the subscription"
        );

        // The subscription's efforts lived in codex-efforts.json, even without a model list.
        let codex = Listing::read(dir, "openai-codex").unwrap();
        assert!(codex.models.is_empty());
        assert_eq!(codex.efforts["gpt-x"], ["low", "high"]);

        // Side files alone still apply when no model list was cached.
        fs::remove_file(dir.join("catalog-openrouter.json")).unwrap();
        assert_eq!(
            Listing::read(dir, "openrouter")
                .unwrap()
                .output_limit("a/one"),
            Some(128)
        );
    }

    #[test]
    fn listing_record_replaces_side_files() {
        let state = tempfile::tempdir().unwrap();
        let dir = state.path();
        fs::write(
            dir.join("catalog-openrouter-output.json"),
            r#"{"a/one":128}"#,
        )
        .unwrap();
        let mut listing = Listing {
            models: vec![("a/one".into(), Some(4096))],
            ..Listing::default()
        };
        listing.output_limits.insert("a/one".into(), 64);
        listing.efforts.insert("a/one".into(), vec!["high".into()]);
        listing.write(dir, "openrouter").unwrap();

        let read = Listing::read(dir, "openrouter").unwrap();
        assert_eq!(read.window("a/one"), Some(4096));
        assert_eq!(read.output_limit("a/one"), Some(64));
        assert_eq!(read.efforts["a/one"], ["high"]);
        assert!(Listing::read(dir, "../x").unwrap().models.is_empty());
    }
}
