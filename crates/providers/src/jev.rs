//! TypeSafe System One client for source-backed judgments. No provider credential is sent as state.
use anyhow::{Context, Result, ensure};
use panda_core::{
    Call, Cancel, Emit, Message, Provider,
    native_compaction::{Judge, JudgeStats, Kind, Question, choice, probability},
};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

static SHAPES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is:-----BEGIN [A-Z ]*PRIVATE KEY-----.*?-----END [A-Z ]*PRIVATE KEY-----)|\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|sk-[A-Za-z0-9_-]{20,}|(?:AKIA|ASIA)[A-Z0-9]{16}|xox[baprs]-[A-Za-z0-9-]{10,}|eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{4,})\b|(?i:\bBearer\s+[A-Za-z0-9._~+/=-]{8,}|[A-Za-z0-9_.-]*(?:key|token|secret|password|credential)[A-Za-z0-9_.-]*["']?\s*[:=]\s*["']?[^\s"',;<]{8,}|\b[a-z][a-z0-9+.-]*://[^/\s?#<>]+@)|data:[^\s,]+;base64,[a-zA-Z0-9+/=]+"#).unwrap()
});

// The API bounds serialized state at 60,000 characters. Retain every typed item and
// shrink only its text if an unusually large verification batch crosses that limit.
const STATE_CAPS: [usize; 7] = [6000, 1500, 600, 240, 100, 40, 16];
const STATE_CHAR_LIMIT: usize = 60_000;

fn cap_strings(value: &mut Value, limit: usize) {
    match value {
        Value::String(s) => {
            if let Some((end, _)) = s.char_indices().nth(limit) {
                s.truncate(end);
                s.push('…');
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| cap_strings(v, limit)),
        Value::Object(items) => items.values_mut().for_each(|v| cap_strings(v, limit)),
        _ => {}
    }
}

fn json_char_len(c: char) -> usize {
    match c {
        '"' | '\\' | '\x08' | '\x0c' | '\n' | '\r' | '\t' => 2,
        c if (c as u32) < 0x20 => 6,
        _ => 1,
    }
}

fn json_str_char_len(s: &str) -> usize {
    2 + s.chars().map(json_char_len).sum::<usize>()
}

fn number_char_len(n: &serde_json::Number) -> usize {
    use std::fmt::Write;
    struct Counter(usize);
    impl Write for Counter {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0 += s.len();
            Ok(())
        }
    }
    let mut counter = Counter(0);
    let _ = write!(counter, "{n}");
    counter.0
}

fn accumulate_state_lens(value: &Value, totals: &mut [usize; STATE_CAPS.len() + 1]) {
    let add_all = |totals: &mut [usize; STATE_CAPS.len() + 1], n: usize| {
        for t in totals.iter_mut() {
            *t += n;
        }
    };
    match value {
        Value::Null => add_all(totals, 4),
        Value::Bool(true) => add_all(totals, 4),
        Value::Bool(false) => add_all(totals, 5),
        Value::Number(n) => add_all(totals, number_char_len(n)),
        Value::String(s) => {
            add_all(totals, 2);
            for (idx, c) in s.chars().enumerate() {
                let len = json_char_len(c);
                totals[0] += len;
                for (i, &cap) in STATE_CAPS.iter().enumerate() {
                    if idx < cap {
                        totals[i + 1] += len;
                    } else if idx == cap {
                        totals[i + 1] += 1; // '…'
                    }
                }
            }
        }
        Value::Array(items) => {
            add_all(totals, 2 + items.len().saturating_sub(1));
            for item in items {
                accumulate_state_lens(item, totals);
            }
        }
        Value::Object(items) => {
            add_all(totals, 2 + items.len().saturating_sub(1));
            for (k, v) in items {
                add_all(totals, json_str_char_len(k) + 1);
                accumulate_state_lens(v, totals);
            }
        }
    }
}

fn cap_state(state: &mut Value) {
    let mut totals = [0usize; STATE_CAPS.len() + 1];
    accumulate_state_lens(state, &mut totals);
    if totals[0] <= STATE_CHAR_LIMIT {
        return;
    }
    let cap = STATE_CAPS
        .iter()
        .enumerate()
        .find_map(|(i, &cap)| (totals[i + 1] <= STATE_CHAR_LIMIT).then_some(cap))
        .unwrap_or(*STATE_CAPS.last().unwrap());
    cap_strings(state, cap);
}

type Memo = Arc<Mutex<HashMap<[u8; 32], Value>>>;
static SCOPES: LazyLock<Mutex<HashMap<String, Memo>>> = LazyLock::new(Default::default);
pub struct Jev {
    base: String,
    key: String,
    model: String,
    secrets: Vec<String>,
    memo: Memo,
    stats: JudgeStats,
}
impl Jev {
    pub fn new(base: &str, key: &str, model: &str, secrets: Vec<String>) -> Result<Self> {
        let url = reqwest::Url::parse(base)?;
        let loopback = url
            .host_str()
            .is_some_and(|h| matches!(h, "localhost" | "127.0.0.1" | "[::1]"));
        ensure!(
            url.scheme() == "https" || (url.scheme() == "http" && loopback),
            "Jev needs HTTPS or loopback HTTP"
        );
        ensure!(
            url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none(),
            "invalid Jev base URL"
        );
        Ok(Self {
            base: base.trim_end_matches('/').into(),
            key: key.trim().into(),
            model: model.into(),
            secrets,
            memo: Default::default(),
            stats: Default::default(),
        })
    }
    pub fn from_env() -> Result<Self> {
        let key = std::env::var("TYPESAFE_API_KEY").unwrap_or_default();
        let secrets = std::env::vars()
            .filter(|(k, v)| {
                v.len() >= 8
                    && ["KEY", "TOKEN", "SECRET", "PASSWORD", "CREDENTIAL"]
                        .iter()
                        .any(|s| k.ends_with(s))
            })
            .map(|(_, v)| v)
            .collect();
        Self::new(
            &std::env::var("TYPESAFE_BASE_URL")
                .unwrap_or_else(|_| "https://api.typesafe.ai/v1".into()),
            &key,
            &std::env::var("TYPESAFE_MODEL").unwrap_or_else(|_| "jev-1.13.0".into()),
            secrets,
        )
    }
    fn sanitize(&self, data: &mut Value) {
        match data {
            Value::String(s) => *s = self.mask(s),
            Value::Array(items) => items.iter_mut().for_each(|item| self.sanitize(item)),
            Value::Object(items) => items.values_mut().for_each(|item| self.sanitize(item)),
            _ => {}
        }
    }
    fn request(&self, body: &Value, timeout: Duration, cancel: &Cancel) -> Result<Value> {
        ensure!(!self.key.is_empty(), "Jev is unconfigured");
        ensure!(!timeout.is_zero(), "Jev deadline elapsed");
        let client = crate::pool::direct()?;
        crate::pool::runtime()?.block_on(super::subscription::cancellable(cancel, async {
            let response = client
                .post(format!("{}/systemone", self.base))
                .bearer_auth(&self.key)
                .timeout(timeout.min(Duration::from_secs(30)))
                .json(body)
                .send()
                .await?
                .error_for_status()?;
            Ok(response.json().await?)
        }))
    }
}
fn digest(data: &[u8]) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, data)
        .as_ref()
        .try_into()
        .unwrap()
}
impl Judge for Jev {
    fn available(&self) -> bool {
        !self.key.is_empty()
    }
    fn mask(&self, text: &str) -> String {
        let mut owned: Option<String> = None;
        for literal in std::iter::once(&self.key)
            .chain(self.secrets.iter())
            .filter(|s| !s.is_empty())
        {
            let current = owned.as_deref().unwrap_or(text);
            if current.contains(literal.as_str()) {
                owned = Some(current.replace(literal.as_str(), "<REDACTED>"));
            }
        }
        let current = owned.as_deref().unwrap_or(text);
        match SHAPES.replace_all(current, "<REDACTED>") {
            std::borrow::Cow::Borrowed(_) => owned.unwrap_or_else(|| text.to_owned()),
            std::borrow::Cow::Owned(replaced) => replaced,
        }
    }
    fn bind(&mut self, scope: Option<String>) {
        if let Some(scope) = scope {
            let mut scopes = SCOPES.lock().expect("Jev scope lock");
            if scopes.len() >= 64 && !scopes.contains_key(&scope) {
                scopes.clear();
            }
            self.memo = scopes.entry(scope).or_default().clone();
        } else {
            self.memo = Default::default();
        }
    }
    fn stats(&self) -> JudgeStats {
        self.stats.clone()
    }
    fn ask(&mut self, mut q: Question, timeout: Duration, cancel: &Cancel) -> Result<Value> {
        cancel.check()?;
        let cache_key = digest(&serde_json::to_vec(&(
            &self.base,
            &self.model,
            digest(self.key.as_bytes()),
            q.kind,
            q.scoring_tool,
            &q.state,
            &q.questions,
        ))?);
        if let Some(a) = self.memo.lock().expect("Jev memo lock").get(&cache_key) {
            self.stats.reused += 1;
            return Ok(a.clone());
        }
        self.sanitize(&mut q.state);
        if q.kind == Kind::Score {
            if q.scoring_tool
                && let Some(field) = q.state.pointer_mut("/segment/text")
                && let Some(text) = field.as_str()
            {
                let chars: Vec<_> = text.chars().collect();
                if chars.len() > 800 {
                    *field = json!(format!(
                        "{}\n[… {} chars trimmed for scoring …]\n{}",
                        chars[..520].iter().collect::<String>(),
                        chars.len() - 800,
                        chars[chars.len() - 280..].iter().collect::<String>()
                    ));
                }
            }
            if let Some(next) = q.state.get_mut("next")
                && let Some(s) = next.as_str()
            {
                *next = json!(s.chars().take(400).collect::<String>());
            }
        }
        if q.kind == Kind::Score
            && let Some(text) = q.state.pointer_mut("/segment/text")
        {
            cap_strings(text, 1500);
        }
        cap_state(&mut q.state);
        let mut questions = json!(q.questions);
        self.sanitize(&mut questions);
        let body = json!({"model":self.model,"state":q.state,"questions":questions});
        let result = self.request(&body, timeout, cancel);
        let Ok(response) = result else {
            self.stats.failed += 1;
            return result;
        };
        if let Some(usage) = response.get("usage") {
            self.stats.usage.push(usage.clone());
        }
        let answers = response.get("answers").cloned().unwrap_or(Value::Null);
        let complete = q.questions.iter().all(|(k, q)| match q["type"].as_str() {
            Some("noul") => probability(&answers, k).is_some(),
            Some("choice") => {
                choice(&answers, k).is_some_and(|selected| q["criteria"].get(selected).is_some())
            }
            _ => false,
        });
        if complete {
            self.stats.judged += 1;
            let mut memo = self.memo.lock().expect("Jev memo lock");
            if memo.len() >= 2048 {
                memo.clear();
            }
            memo.insert(cache_key, answers.clone());
        } else {
            self.stats.failed += 1;
        }
        // Preserve usable verification answers; absence is distinct from contradiction.
        if complete || matches!(q.kind, Kind::Faithfulness | Kind::Coverage) {
            Ok(answers)
        } else {
            None.context("Jev returned incomplete typed answers")
        }
    }
}

pub struct NativeProvider {
    pub inner: Box<dyn Provider + Send>,
    pub judge: Jev,
}
impl Provider for NativeProvider {
    fn default_model(&self) -> Option<panda_core::ModelId> {
        self.inner.default_model()
    }
    fn model(&self) -> Option<panda_core::ModelId> {
        self.inner.model()
    }
    fn prices(&self) -> Option<panda_core::TokenPrices> {
        self.inner.prices()
    }
    fn compaction_judge(&mut self) -> Option<&mut dyn Judge> {
        Some(&mut self.judge)
    }
    fn reply(
        &mut self,
        system: &str,
        history: &[Message],
        tools: &[Value],
        cancel: &Cancel,
        emit: &mut Emit,
    ) -> Result<(String, Vec<Call>)> {
        self.inner.reply(system, history, tools, cancel, emit)
    }
    fn reply_with_effort(
        &mut self,
        system: &str,
        history: &[Message],
        tools: &[Value],
        cancel: &Cancel,
        emit: &mut Emit,
        effort: Option<&str>,
    ) -> Result<(String, Vec<Call>)> {
        self.inner
            .reply_with_effort(system, history, tools, cancel, emit, effort)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn naive_cap_state(state: &mut Value) {
        for cap in STATE_CAPS {
            if state.to_string().chars().count() <= STATE_CHAR_LIMIT {
                break;
            }
            cap_strings(state, cap);
        }
    }

    #[test]
    fn cap_state_matches_iterative_serialization_across_thresholds() {
        for (count, chunk) in [
            (2, "short"),
            (15, &"a\"b\\c\n\u{0001}é".repeat(1000)),
            (80, &"x".repeat(2000)),
            (500, &"y\t\"z".repeat(100)),
        ] {
            let items: Vec<Value> = (0..count)
                .map(|i| json!({"id": i, "ok": i % 2 == 0, "none": null, "text": chunk}))
                .collect();
            let input = json!({"items": items});
            let mut fast = input.clone();
            let mut expected = input;
            cap_state(&mut fast);
            naive_cap_state(&mut expected);
            assert_eq!(fast, expected);
        }
    }

    #[test]
    fn mask_redacts_matching_secrets_and_preserves_unmatched_text() {
        let jev = Jev::new(
            "http://127.0.0.1:9",
            "top-secret-key",
            "jev-test",
            vec!["other-secret-123".into(), "unused-secret-456".into()],
        )
        .unwrap();
        assert_eq!(jev.mask("plain safe text"), "plain safe text");
        assert_eq!(
            jev.mask("a top-secret-key and other-secret-123"),
            "a <REDACTED> and <REDACTED>"
        );
    }
}
