//! What Panda knows about the providers it ships with, in one table.
//!
//! Custom providers from `models.json` and the virtual `router` provider are
//! resolved elsewhere; everything specific to a built-in provider lives here so
//! adding or changing one is a single row.

/// How requests reach a built-in provider.
pub enum Wire {
    /// OpenAI-compatible chat completions under this base URL.
    Chat(&'static str),
    /// A native API family from `panda_providers::native::builtin`.
    Native,
    /// The ChatGPT subscription backend.
    Codex,
}

pub struct Builtin {
    pub id: &'static str,
    /// The `:login` picker label, when it differs from the ID.
    pub label: Option<&'static str>,
    /// The API-key environment variable; `None` for subscription login.
    pub key_env: Option<&'static str>,
    /// Listing models requires the API key.
    pub catalogue_needs_key: bool,
    pub wire: Wire,
    /// Accepts image input.
    pub images: bool,
}

/// In picker order.
pub const BUILTINS: [Builtin; 6] = [
    Builtin {
        id: "openai-codex",
        label: Some("OpenAI Codex (ChatGPT subscription)"),
        key_env: None,
        catalogue_needs_key: false,
        wire: Wire::Codex,
        images: true,
    },
    Builtin {
        id: "deepseek",
        label: Some("DeepSeek (API key)"),
        key_env: Some("DEEPSEEK_API_KEY"),
        catalogue_needs_key: true,
        wire: Wire::Chat("https://api.deepseek.com"),
        images: false,
    },
    Builtin {
        id: "openrouter",
        label: Some("OpenRouter (API key)"),
        key_env: Some("OPENROUTER_API_KEY"),
        catalogue_needs_key: false,
        wire: Wire::Chat("https://openrouter.ai/api/v1"),
        images: true,
    },
    Builtin {
        id: "anthropic",
        label: None,
        key_env: Some("ANTHROPIC_API_KEY"),
        catalogue_needs_key: true,
        wire: Wire::Native,
        images: true,
    },
    Builtin {
        id: "openai-api",
        label: None,
        key_env: Some("OPENAI_API_KEY"),
        catalogue_needs_key: true,
        wire: Wire::Native,
        images: true,
    },
    Builtin {
        id: "google",
        label: None,
        key_env: Some("GEMINI_API_KEY"),
        catalogue_needs_key: true,
        wire: Wire::Native,
        images: true,
    },
];

pub fn builtin(id: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|b| b.id == id)
}

pub fn ids() -> impl Iterator<Item = &'static str> {
    BUILTINS.iter().map(|b| b.id)
}

impl Builtin {
    /// The `api` and `baseUrl` advertised in RPC model metadata.
    pub fn rpc_wire(&self) -> Option<(&'static str, &'static str)> {
        match self.wire {
            Wire::Chat(base) => Some(("openai-completions", base)),
            Wire::Codex => Some(("openai-codex-responses", "https://chatgpt.com/backend-api")),
            Wire::Native => {
                panda_providers::native::builtin(self.id).map(|(family, url)| (family.name(), url))
            }
        }
    }
}
