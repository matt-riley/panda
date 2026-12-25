mod accounting;
pub mod sdk;
use accounting::tracked;
pub use accounting::{Attempt, FailedUsage, IdentifiedProvider, ModelId, TokenPrices, UsageRecord};
mod checkpoint_files;
pub mod native_compaction;
pub mod oauth;
mod recovery;
mod tool_batch;
mod tool_details;
use anyhow::{Result, bail};
pub use checkpoint_files::CheckpointFiles;
pub use recovery::{RequestPolicy, TransientFailure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
pub use tool_details::{ImagePosition, OutputItem, Part, Replacement, ToolDetails, parts};

#[derive(Default, Clone)]
pub struct Cancel {
    stopped: Arc<AtomicBool>,
    deadline: Option<std::time::Instant>,
    response_started: Arc<AtomicBool>,
}
impl Cancel {
    pub fn for_request(&self, timeout_ms: Option<u32>) -> Self {
        let deadline = timeout_ms
            .map(|ms| std::time::Instant::now() + std::time::Duration::from_millis(ms.into()));
        Self {
            stopped: self.stopped.clone(),
            deadline,
            response_started: Arc::default(),
        }
    }
    pub fn mark_response_started(&self) {
        self.response_started.store(true, Ordering::Release);
    }
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release)
    }
    pub fn reset(&self) {
        self.stopped.store(false, Ordering::Release)
    }
    pub fn check(&self) -> Result<()> {
        if self.stopped.load(Ordering::Acquire) {
            bail!("cancelled")
        }
        if self
            .deadline
            .is_some_and(|deadline| std::time::Instant::now() >= deadline)
        {
            return Err(TransientFailure {
                reason: "provider request timed out".into(),
                retry_after: None,
            }
            .into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub args: Value,
}
/// The text is suitable for terminal output. Image data URLs travel separately.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ToolOutput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<ToolDetails>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
}

impl From<String> for ToolOutput {
    fn from(text: String) -> Self {
        Self {
            text,
            images: Vec::new(),
            details: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Message {
    /// Provider-signed reasoning metadata belongs only to the originating backend.
    Replay(ProviderReplay),
    Bash {
        command: String,
        outcome: sdk::ShellOutcome,
        exclude: bool,
    },
    CodemodeStore(StoreWrites),
    Truncated(LengthStop),
    BranchSummary(String),
    User(String),
    Reasoning(String),
    Images {
        text: String,
        urls: Vec<String>,
    },
    Assistant {
        text: String,
        calls: Vec<Call>,
    },
    Result {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        details: Option<ToolDetails>,
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<String>,
        #[serde(default, rename = "isError")]
        is_error: bool,
        #[serde(default, rename = "nestedReads", skip_serializing_if = "Vec::is_empty")]
        nested_reads: Vec<String>,
        #[serde(
            default,
            rename = "nestedWrites",
            skip_serializing_if = "Vec::is_empty"
        )]
        nested_writes: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderReplay {
    pub provider: String,
    pub model: String,
    pub family: String,
    pub blocks: Vec<Value>,
}

/// Pi's branch-local codemode-store custom entry. Applied in delete-then-set order.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StoreWrites {
    pub set: std::collections::BTreeMap<String, Value>,
    pub delete: std::collections::BTreeSet<String>,
}

impl StoreWrites {
    pub fn is_empty(&self) -> bool {
        self.set.is_empty() && self.delete.is_empty()
    }
}

/// A terminal provider response. Tool fragments are audit data, never executable calls.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LengthStop {
    pub text: String,
    pub reasoning: String,
    pub tool_fragments: Vec<Value>,
    pub output_tokens: Option<u64>,
    pub output_limit: Option<u64>,
}
impl LengthStop {
    fn early(&self) -> bool {
        matches!((self.output_tokens, self.output_limit), (Some(used), Some(limit)) if used < limit)
    }
}
impl std::fmt::Display for LengthStop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("provider stopped: length")
    }
}
impl std::error::Error for LengthStop {}
#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum Mode {
    Plan,
    #[default]
    Code,
}
#[derive(Default, Clone, Serialize, Deserialize, Debug)]
pub struct Session {
    #[serde(default, skip_serializing_if = "RequestPolicy::is_default")]
    pub request_policy: RequestPolicy,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disable_auto_retry: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disable_auto_compaction: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelId>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub responders: std::collections::BTreeMap<usize, ModelId>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub preferences: std::collections::BTreeMap<usize, (Option<ModelId>, Option<String>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attempts: Vec<Attempt>,
    #[serde(default, skip_serializing_if = "native_compaction::Schedule::is_empty")]
    pub native_schedule: native_compaction::Schedule,
    #[serde(
        default,
        skip_serializing_if = "native_compaction::Thresholds::is_default"
    )]
    pub compaction_thresholds: native_compaction::Thresholds,
    #[serde(default)]
    pub usage: Vec<UsageRecord>,
    #[serde(default)]
    pub model_window: Option<u64>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub parent: Option<i64>,
    #[serde(default)]
    pub checkpoint: Option<Checkpoint>,
    #[serde(default)]
    pub reasoning: Option<String>,
    #[serde(default)]
    pub context_budget: Option<usize>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "keepRecentTokens"
    )]
    pub keep_recent_tokens: Option<u64>,
    #[serde(skip)]
    pub invocation_keep_recent_tokens: Option<u64>,
    // Imported context edits replace contributions to the model while keeping
    // history positions stable for checkpoints and branch navigation.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub context_edits: std::collections::BTreeMap<usize, Vec<Message>>,
    pub history: Vec<Message>,
    pub active: bool,
    pub mode: Mode,
    pub revision: u64,
}
#[derive(Default, Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<String>,
    pub through: usize,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<CheckpointFiles>,
}

impl From<String> for Message {
    fn from(value: String) -> Self {
        Self::User(value)
    }
}
impl Session {
    fn resolved_at(&self, i: usize) -> &[Message] {
        match self.context_edits.get(&i) {
            Some(replacement) => replacement,
            None if matches!(
                self.history[i],
                Message::Truncated(_)
                    | Message::CodemodeStore(_)
                    | Message::Bash { exclude: true, .. }
            ) =>
            {
                &[]
            }
            None => std::slice::from_ref(&self.history[i]),
        }
    }

    pub fn resolved(&self, range: std::ops::Range<usize>) -> Vec<Message> {
        range
            .flat_map(|i| self.resolved_at(i))
            .filter_map(|m| match m {
                Message::Bash {
                    command,
                    outcome,
                    exclude,
                } => (!exclude).then(|| Message::User(outcome.context(command))),
                other => Some(other.for_context().into_owned()),
            })
            .collect()
    }

    pub fn projected(&self) -> Vec<Message> {
        let mut out = Vec::new();
        let mut from = 0;
        if let Some(c) = &self.checkpoint
            && c.through <= self.history.len()
        {
            from = c.through;
            out.push(Message::User(format!(
                "Earlier conversation summary:\n{}",
                c.summary_with_files()
            )));
        }
        out.extend(self.resolved(from..self.history.len()));
        out
    }
    pub fn context_bytes(&self) -> usize {
        json_len(&self.projected())
    }
    pub fn token_budget(&self) -> u64 {
        let window = self.model_window.filter(|&n| n > 0).unwrap_or(65536);
        window - (window / 4).min(16384)
    }
    /// History index the latest checkpoint summarises up to, or 0 with no checkpoint.
    pub fn checkpoint_through(&self) -> usize {
        self.checkpoint.as_ref().map_or(0, |c| c.through)
    }
    pub fn estimated_tokens(&self, system: &str, tools: &[Value]) -> u64 {
        self.estimate_tokens(system, tools, &|| self.context_bytes())
    }
    /// `context_bytes` is only called when no usable usage reading exists, so a
    /// caller that also needs the size can share one projection.
    fn estimate_tokens(
        &self,
        system: &str,
        tools: &[Value],
        context_bytes: &dyn Fn() -> usize,
    ) -> u64 {
        let estimate = |bytes: usize| (bytes as u64).div_ceil(4);
        let checkpoint = self.checkpoint_through();
        if let Some(u) = self.usage.last().filter(|u| {
            u.checkpoint_through == checkpoint
                && u.through > checkpoint
                && u.through <= self.history.len()
                && !self.history[u.through - 1..]
                    .iter()
                    .any(|m| matches!(m, Message::Truncated(_)))
        }) {
            let tail = self.resolved(u.through..self.history.len());
            let bytes = json_len(&tail).saturating_sub(2);
            return u
                .input
                .saturating_add(u.output)
                .saturating_add(estimate(bytes));
        }
        estimate(
            context_bytes()
                .saturating_add(system.len())
                .saturating_add(json_len(tools)),
        )
    }
    // Keep whole recent user exchanges where possible. Never leave tool results
    // without their assistant call at the start of the retained suffix.
    fn compact_through(&self, limit: usize, default_tokens: u64) -> usize {
        let retention = self
            .invocation_keep_recent_tokens
            .or(self.keep_recent_tokens);
        let tokens = retention.unwrap_or(default_tokens);
        if tokens == 0 {
            return limit;
        }
        let previous = self.checkpoint_through();
        let target = tokens.saturating_mul(4);
        let mut bytes = 0u64;
        let mut boundary = limit;
        for (i, message) in self.history.iter().enumerate().skip(previous).rev() {
            if matches!(message, Message::Truncated(_) | Message::CodemodeStore(_)) {
                continue;
            }
            let mut starts_exchange = message.user();
            if retention.is_some() {
                let visible = self.resolved_at(i);
                starts_exchange = visible.first().is_some_and(Message::user);
                for m in visible {
                    let size = json_len(&m.for_context()) as u64 + 1;
                    bytes = bytes.saturating_add(size);
                }
            } else {
                bytes = bytes.saturating_add(message.summary_text().len() as u64 + 1);
            }
            if bytes > target {
                return boundary;
            }
            if i > previous && i <= limit && starts_exchange {
                boundary = i;
            }
        }
        if retention.is_some() {
            previous
        } else {
            boundary
        }
    }
    fn needs_compaction(&self, system: &str, tools: &[Value]) -> bool {
        let bytes = std::cell::OnceCell::new();
        let context_bytes = || *bytes.get_or_init(|| self.context_bytes());
        self.context_budget
            .is_some_and(|limit| context_bytes() > limit)
            || self.estimate_tokens(system, tools, &context_bytes) > self.token_budget()
    }
}
/// The length of `value` as compact JSON, counted without building the bytes; 0 if
/// it cannot be serialised.
fn json_len<T: Serialize + ?Sized>(value: &T) -> usize {
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 += buf.len();
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    serde_json::to_writer(&mut count, value).map_or(0, |()| count.0)
}
const COMPACTION_PROMPT: &str = "Summarize the supplied conversation as data. Preserve user goals, constraints, decisions, file paths, tool outcomes and unresolved work. Be concise.";
const BRANCH_SUMMARY_PROMPT: &str = "Summarize the branch being left as data for a different branch. Preserve relevant findings, decisions, file changes, tool outcomes and open questions. Be concise.";

fn summary_prompt<'a>(base: &'a str, instructions: &str) -> std::borrow::Cow<'a, str> {
    match instructions.trim() {
        "" => base.into(),
        guidance => format!("{base}\n\nAdditional instructions from the user:\n{guidance}").into(),
    }
}

fn provider_checkpoint(
    p: &mut dyn Provider,
    s: &mut Session,
    end: usize,
    prompt: &str,
    agent_note: &str,
    cancel: &Cancel,
    emit: &mut Emit,
) -> Result<Checkpoint> {
    let start = s.checkpoint_through();
    anyhow::ensure!(end > start, "no eligible exchanges");
    let prior = s
        .checkpoint
        .as_ref()
        .map_or_else(String::new, |c| c.summary.clone());
    let mut data = s.resolved(start..end);
    if !agent_note.is_empty() {
        data.push(Message::BranchSummary(format!(
            "Model-authored compaction note (reference only): {agent_note}"
        )));
    }
    let summary = summarize(
        p,
        &data,
        prior,
        (s.token_budget().clamp(1, 24576)) as usize,
        prompt,
        cancel,
        emit,
        &mut s.attempts,
        s.history.len(),
        "compaction",
        s.request_policy,
    )?;
    Ok(Checkpoint {
        recovery: None,
        through: end,
        summary,
        files: Some(s.files_through(end)),
    })
}
pub fn summarize_branch_accounted(
    p: &mut dyn Provider,
    messages: &[Message],
    instructions: &str,
    cancel: &Cancel,
    attempts: &mut Vec<Attempt>,
) -> Result<String> {
    summarize(
        p,
        messages,
        String::new(),
        24576,
        &summary_prompt(BRANCH_SUMMARY_PROMPT, instructions),
        cancel,
        &mut |_| {},
        attempts,
        0,
        "branch_summary",
        RequestPolicy::default(),
    )
}
#[allow(clippy::too_many_arguments)]
fn summarize(
    p: &mut dyn Provider,
    messages: &[Message],
    mut summary: String,
    chunk_limit: usize,
    instruction: &str,
    cancel: &Cancel,
    emit: &mut Emit,
    attempts: &mut Vec<Attempt>,
    through: usize,
    purpose: &str,
    policy: RequestPolicy,
) -> Result<String> {
    let mut chunk = String::new();
    let mut summarize =
        |summary: &mut String, chunk: &mut String, p: &mut dyn Provider| -> Result<()> {
            cancel.check()?;
            let input = [Message::User(format!(
                "Prior summary:\n{summary}\nTranscript data:\n{chunk}"
            ))];
            let (next, calls) = recovery::request(policy, cancel, emit, |attempt, _| {
                tracked(
                    p,
                    attempts,
                    through,
                    purpose,
                    &mut |_| attempt.mark_response_started(),
                    |p, events| p.reply(instruction, &input, &[], attempt, events),
                )
            })?;
            anyhow::ensure!(
                calls.is_empty() && !next.trim().is_empty(),
                "empty summary or unexpected tool call"
            );
            cancel.check()?;
            *summary = next;
            chunk.clear();
            Ok(())
        };
    for message in messages {
        if matches!(message, Message::CodemodeStore(_) | Message::Replay(_)) {
            continue;
        }
        for ch in message.summary_text().chars().chain(std::iter::once('\n')) {
            chunk.push(ch);
            if chunk.len() >= chunk_limit {
                summarize(&mut summary, &mut chunk, p)?;
            }
        }
    }
    if !chunk.is_empty() {
        summarize(&mut summary, &mut chunk, p)?;
    }
    Ok(summary)
}
impl Message {
    // The model already sees the shell output in the result text. Its structured
    // copy is for session lookup and must not consume the context budget twice.
    fn for_context(&self) -> std::borrow::Cow<'_, Self> {
        if let Self::Result {
            details: Some(ToolDetails::Shell { .. }),
            ..
        } = self
        {
            let mut message = self.clone();
            if let Self::Result { details, .. } = &mut message {
                *details = None;
            }
            std::borrow::Cow::Owned(message)
        } else {
            std::borrow::Cow::Borrowed(self)
        }
    }

    pub fn summary_text(&self) -> String {
        match self {
            Self::Bash {
                command, outcome, ..
            } => outcome.context(command),
            Self::Images { text, urls } => format!("{text} [{} attached images]", urls.len()),
            Self::Result {
                id, text, images, ..
            } if !images.is_empty() => {
                format!("Tool {id}: {text} [{} images]", images.len())
            }
            other => serde_json::to_string(&other.for_context()).unwrap_or_default(),
        }
    }
    pub fn user(&self) -> bool {
        matches!(self, Self::User(_) | Self::Images { .. })
    }
}
/// Submit one prefix-warming request without adding messages or dispatching tool calls.
pub fn warm(
    p: &mut dyn Provider,
    store: &mut dyn Store,
    tools: &dyn Toolset,
    cancel: &Cancel,
) -> Result<()> {
    let mut session = store.load()?;
    anyhow::ensure!(!session.active, "acknowledge interrupted turn first");
    let mut input = session.projected();
    input.push(Message::User("Reply OK without calling tools.".into()));
    let schemas = tools.schemas_for(&session);
    let system = tools.system()?;
    let attempt = cancel.for_request(session.request_policy.timeout_ms);
    let result = tracked(
        p,
        &mut session.attempts,
        session.history.len(),
        "warm",
        &mut |_| {},
        |p, events| {
            p.reply_with_effort(
                &system,
                &input,
                &schemas,
                &attempt,
                events,
                session.reasoning.as_deref(),
            )
        },
    );
    store.save(&mut session)?;
    result.map(|_| ())
}

pub fn compact(p: &mut dyn Provider, store: &mut dyn Store, cancel: &Cancel) -> Result<()> {
    compact_with_instructions(p, store, "", cancel)
}
pub fn compact_with_instructions(
    p: &mut dyn Provider,
    store: &mut dyn Store,
    instructions: &str,
    cancel: &Cancel,
) -> Result<()> {
    let mut s = store.load()?;
    anyhow::ensure!(!s.active, "acknowledge interrupted turn first");
    let limit = s.history.len();
    native_compaction::commit(
        p,
        store,
        &mut s,
        native_compaction::Request::manual(limit, instructions),
        cancel,
        &mut |_| {},
    )
    .map(|_| ())
}
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    Truncated {
        text: String,
        retrying: bool,
    },
    Retry {
        attempt: u32,
        seconds: u64,
    },
    Responder(String),
    BackingModel(ModelId),
    Replay(ProviderReplay),
    Reasoning(String),
    ToolOutput(String),
    CompactionNotice(String),
    Text(String),
    AssistantComplete(String),
    Usage(Value),
    Calling(Call),
    ModelAttempt(Attempt),
    NestedRead(String),
    NestedWrite(String),
    NestedCall {
        parent: String,
        call: Call,
    },
    ResultDetails {
        id: String,
        details: ToolDetails,
    },
    // Local display attachments for the immediately following tool result.
    ResultImages(Vec<String>),
    /// The outcome of the call `id`. `is_error` is authoritative: never infer it from `text`.
    /// On the `panda-v1` wire it stays `{"type":"result","data":"<text>"}`.
    #[serde(serialize_with = "result_wire")]
    Result {
        id: String,
        text: String,
        is_error: bool,
    },
}
/// The `panda-v1` JSON shape of `Event::Result`: the text alone, as before the event
/// carried its call id and error flag.
fn result_wire<S: serde::Serializer>(
    _id: &str,
    text: &str,
    _is_error: &bool,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_str(text)
}
pub type Emit<'a> = dyn FnMut(Event) + 'a;
pub trait Provider {
    fn default_model(&self) -> Option<ModelId> {
        None
    }
    fn model(&self) -> Option<ModelId> {
        None
    }
    fn prices(&self) -> Option<TokenPrices> {
        None
    }
    fn compaction_judge(&mut self) -> Option<&mut dyn native_compaction::Judge> {
        None
    }
    fn reply_with_effort(
        &mut self,
        system: &str,
        history: &[Message],
        tools: &[Value],
        cancel: &Cancel,
        emit: &mut Emit,
        _effort: Option<&str>,
    ) -> Result<(String, Vec<Call>)> {
        self.reply(system, history, tools, cancel, emit)
    }
    fn reply(
        &mut self,
        system: &str,
        history: &[Message],
        tools: &[Value],
        cancel: &Cancel,
        emit: &mut Emit,
    ) -> Result<(String, Vec<Call>)>;
}
pub trait Store {
    fn compaction_scope(&self) -> Option<String> {
        None
    }
    fn load(&self) -> Result<Session>;
    fn save(&mut self, s: &mut Session) -> Result<()>;
    fn save_checkpoint(&mut self, s: &mut Session) -> Result<()> {
        self.save(s)
    }
}
mod tool_policy;
pub use tool_policy::{Access, OutputKind, ToolDefinition, validate as validate_tool_args};

pub trait Toolset: Sync {
    /// Declare each tool's access explicitly. The scheduler may overlap read-only calls.
    fn definitions(&self, mode: Mode) -> Vec<ToolDefinition>;

    fn schemas_for(&self, session: &Session) -> Vec<Value> {
        self.definitions(session.mode)
            .into_iter()
            .map(|d| d.schema)
            .collect()
    }
    fn nested_definitions(&self, session: &Session) -> Vec<ToolDefinition> {
        let visible = self.schemas_for(session);
        self.definitions(session.mode)
            .into_iter()
            .filter(|d| {
                d.composable(session.mode)
                    && visible
                        .iter()
                        .any(|schema| schema["function"]["name"] == d.name())
            })
            .collect()
    }
    /// The caller commits any returned branch-local writes atomically with the tool result.
    fn run(
        &self,
        session: &Session,
        call: &Call,
        cancel: &Cancel,
        emit: &mut Emit,
    ) -> Result<(ToolOutput, StoreWrites)>;

    fn system(&self) -> Result<String>;
    fn schemas(&self, mode: Mode) -> Vec<Value> {
        self.schemas_for(&Session {
            mode,
            ..Session::default()
        })
    }
}

/// Apply the nested tool policy before entering the shared session dispatcher.
pub fn run_nested(
    tools: &dyn Toolset,
    session: &Session,
    call: &Call,
    cancel: &Cancel,
) -> Result<ToolOutput> {
    run_nested_with_events(tools, session, call, cancel, &mut |_| {})
}
pub fn run_nested_with_events(
    tools: &dyn Toolset,
    session: &Session,
    call: &Call,
    cancel: &Cancel,
    emit: &mut Emit,
) -> Result<ToolOutput> {
    let definition = tools
        .nested_definitions(session)
        .into_iter()
        .find(|d| d.name() == call.name && d.composable(session.mode))
        .ok_or_else(|| anyhow::anyhow!("unavailable nested tool {}", call.name))?;
    definition.validate(&call.args)?;
    let (output, writes) = tools.run(session, call, cancel, emit)?;
    anyhow::ensure!(
        writes.is_empty(),
        "nested tool returned unexpected session store writes"
    );
    Ok(output)
}

/// Session-introspection tools act on the turn rather than the workspace. The turn loop
/// answers them when the toolset it drives declares them: view_context reports that
/// toolset's prompt and visible declarations, and a successful self_compact call schedules
/// compaction after the turn. Every other call goes to the toolset.
fn dispatch(
    tools: &dyn Toolset,
    session: &Session,
    call: &Call,
    cancel: &Cancel,
    emit: &mut Emit,
) -> Result<(ToolOutput, StoreWrites)> {
    if matches!(call.name.as_str(), "view_context" | "self_compact") {
        let schemas = tools.schemas_for(session);
        if let Some(schema) = schemas
            .iter()
            .find(|s| s["function"]["name"] == call.name.as_str())
        {
            validate_tool_args(&schema["function"]["parameters"], &call.args, &call.name)?;
            let text = if call.name == "view_context" {
                native_compaction::context_info(session, &tools.system()?, &schemas).to_string()
            } else {
                "Compaction requested at the next safe boundary.".to_owned()
            };
            return Ok((text.into(), StoreWrites::default()));
        }
    }
    tools.run(session, call, cancel, emit)
}

pub fn turn(
    p: &mut dyn Provider,
    store: &mut dyn Store,
    tools: &dyn Toolset,
    input: String,
    cancel: &Cancel,
    emit: &mut Emit,
) -> Result<()> {
    turn_with_input(p, store, tools, input, cancel, emit, &mut |_| Vec::new())
}

pub fn turn_with_input(
    p: &mut dyn Provider,
    store: &mut dyn Store,
    tools: &dyn Toolset,
    input: String,
    cancel: &Cancel,
    emit: &mut Emit,
    pending: &mut dyn FnMut(bool) -> Vec<String>,
) -> Result<()> {
    turn_message(p, store, tools, Message::User(input), cancel, emit, pending)
}
pub fn turn_message(
    p: &mut dyn Provider,
    store: &mut dyn Store,
    tools: &dyn Toolset,
    input: Message,
    cancel: &Cancel,
    emit: &mut Emit,
    pending: &mut dyn FnMut(bool) -> Vec<String>,
) -> Result<()> {
    drive_turn(p, store, tools, Some(input), cancel, emit, &mut |idle| {
        pending(idle).into_iter().map(Message::User).collect()
    })
}

/// Stamp the latest attempt and this round's usage reading with the current history end.
/// `copy_cost` carries the attempt's priced cost onto the reading (a completed reply).
fn record_reading(s: &mut Session, reading: Option<UsageRecord>, copy_cost: bool) {
    let through = s.history.len();
    if let Some(attempt) = s.attempts.last_mut() {
        attempt.through = through;
        if let Some(u) = &mut attempt.usage {
            u.through = through;
        }
    }
    if let Some(mut u) = reading {
        if copy_cost {
            u.cost = s
                .attempts
                .last()
                .and_then(|a| a.usage.as_ref())
                .and_then(|u| u.cost);
        }
        u.through = through;
        u.checkpoint_through = s.checkpoint_through();
        s.usage.push(u);
    }
}
fn drive_turn(
    p: &mut dyn Provider,
    store: &mut dyn Store,
    tools: &dyn Toolset,
    input: Option<Message>,
    cancel: &Cancel,
    emit: &mut Emit,
    pending: &mut dyn FnMut(bool) -> Vec<Message>,
) -> Result<()> {
    let mut s = store.load()?;
    if input.is_some() {
        anyhow::ensure!(
            !s.active,
            "interrupted turn: acknowledge unknown outcomes before continuing"
        );
    } else {
        anyhow::ensure!(s.active, "no interrupted request to retry");
        let last_assistant = s
            .history
            .iter()
            .rposition(|m| matches!(m, Message::Assistant { .. }));
        if let Some(i) = last_assistant
            && let Message::Assistant { calls, .. } = &s.history[i]
        {
            anyhow::ensure!(
                calls.iter().all(|c| s.history[i + 1..]
                    .iter()
                    .any(|m| matches!(m,Message::Result{id,..} if id==&c.id))),
                "acknowledge unknown tool outcomes before retrying"
            );
        }
    }
    cancel.check()?;
    let system = tools.system()?;
    let boundary_compacted =
        if let Some(input) = input.as_ref().filter(|_| !s.disable_auto_compaction) {
            let used = s
                .estimated_tokens(&system, &tools.schemas_for(&s))
                .saturating_add(native_compaction::tokens(&input.summary_text()));
            native_compaction::before_turn(&mut s, store, p, used, input, cancel, emit)?
        } else {
            false
        };
    let turn_start = if input.is_some() {
        s.history.len()
    } else {
        s.history.iter().rposition(Message::user).unwrap_or(0)
    };
    let mut retried_length = false;
    s.active = true;
    if s.model.is_none() {
        s.model = p.default_model();
    }
    if let Some(input) = input {
        s.history.push(input);
        s.preferences
            .insert(s.history.len(), (s.model.clone(), s.reasoning.clone()));
    }
    store.save(&mut s)?;
    let mut pending_image_exchange = None;
    for round in 0..64 {
        cancel.check()?;
        // A summary cannot carry image bytes. Keep an unread image and its
        // tool call together, including when a steering message arrived.
        let keep = pending_image_exchange.take().unwrap_or_else(|| {
            if s.history.last().is_some_and(Message::user) {
                s.history.len() - 1
            } else {
                s.history.len()
            }
        });
        let mut compacted = round == 0 && boundary_compacted;
        let schemas = tools.schemas_for(&s);
        let previous = s.checkpoint_through();
        if !s.disable_auto_compaction
            && !boundary_compacted
            && s.needs_compaction(&system, &schemas)
            && keep > previous
        {
            let request =
                native_compaction::Request::automatic(keep, (s.token_budget() / 4).min(20000));
            compacted = native_compaction::commit(p, store, &mut s, request, cancel, emit)?;
        }
        let (text, calls, thought, reading, replay) = loop {
            let mut replay = None;
            let mut reading = None;
            let mut thought = String::new();
            let mut relay = |e| {
                if let Event::Replay(data) = e {
                    replay = Some(data);
                    return;
                }
                if let Event::Usage(u) = &e {
                    reading = UsageRecord::from_event(u);
                }
                if let Event::Reasoning(t) = &e {
                    thought.push_str(t);
                }
                emit(e);
            };
            let history = s.projected();
            let reply = recovery::request(
                s.request_policy.enabled(!s.disable_auto_retry),
                cancel,
                &mut relay,
                |attempt, events| {
                    tracked(
                        p,
                        &mut s.attempts,
                        s.history.len(),
                        "turn",
                        events,
                        |p, events| {
                            p.reply_with_effort(
                                &system,
                                &history,
                                &schemas,
                                attempt,
                                events,
                                s.reasoning.as_deref(),
                            )
                        },
                    )
                },
            );
            if reply.is_err() {
                store.save(&mut s)?;
            }
            match reply {
                Ok((text, calls)) => break (text, calls, thought, reading, replay),
                Err(e) if e.is::<LengthStop>() => {
                    let mut partial = e.downcast::<LengthStop>()?;
                    partial.reasoning = thought;
                    let retrying = partial.early() && !retried_length && !s.disable_auto_retry;
                    let notice = Event::Truncated {
                        text: partial.text.clone(),
                        retrying,
                    };
                    s.history.push(Message::Truncated(partial));
                    record_reading(&mut s, reading, false);
                    // All tool results from this attempt are already durable. A terminal
                    // cutoff leaves no outstanding tool operation to acknowledge.
                    s.active = retrying;
                    store.save(&mut s)?;
                    emit(notice);
                    if !retrying {
                        bail!("provider stopped: length; partial reply saved");
                    }
                    retried_length = true;
                    cancel.check()?;
                    if !s.disable_auto_compaction && !compacted && turn_start > previous {
                        compacted = native_compaction::commit(
                            p,
                            store,
                            &mut s,
                            native_compaction::Request::automatic(turn_start, 0),
                            cancel,
                            emit,
                        )?;
                    }
                }
                Err(e)
                    if !s.disable_auto_compaction
                        && !compacted
                        && !retried_length
                        && e.is::<ContextOverflow>()
                        && keep > previous =>
                {
                    compacted = native_compaction::commit(
                        p,
                        store,
                        &mut s,
                        native_compaction::Request::automatic(keep, 0),
                        cancel,
                        emit,
                    )?;
                    if !compacted {
                        return Err(e);
                    }
                }
                Err(e) => return Err(e),
            }
        };
        cancel.check()?;
        let mut ids = std::collections::HashSet::new();
        anyhow::ensure!(
            calls.iter().all(|c| !c.id.is_empty() && ids.insert(&c.id)),
            "duplicate or missing tool ID"
        );
        if let Some(replay) = replay {
            s.history.push(Message::Replay(replay));
        }
        if !thought.is_empty() {
            s.history.push(Message::Reasoning(thought));
        }
        emit(Event::AssistantComplete(text.clone()));
        if let Some(id) = s.attempts.last().and_then(|a| a.model.clone()) {
            s.responders.insert(s.history.len(), id);
        }
        s.history.push(Message::Assistant {
            text,
            calls: calls.clone(),
        });
        record_reading(&mut s, reading, true);
        let idle = calls.is_empty();
        if !idle {
            store.save(&mut s)?;
        }
        let definitions = tools.definitions(s.mode);
        let mut remaining = calls.as_slice();
        while !remaining.is_empty() {
            cancel.check()?;
            let readers = remaining
                .iter()
                .take(4)
                .take_while(|call| {
                    definitions
                        .iter()
                        .any(|d| d.name() == call.name && d.access == Access::Read)
                })
                .count();
            let (group, rest) = remaining.split_at(readers.max(1));
            remaining = rest;
            for call in group {
                emit(Event::Calling(call.clone()));
            }
            let mut completed = if readers > 1 {
                tool_batch::parallel_reads(tools, &s, group, cancel)
            } else {
                Vec::new()
            }
            .into_iter();
            for call in group.iter().cloned() {
                cancel.check()?;
                let mut nested_reads = std::collections::BTreeSet::new();
                let mut nested_writes = std::collections::BTreeSet::new();
                let mut model_attempts = Vec::new();
                let mut handle = |event| match event {
                    Event::ModelAttempt(a) => model_attempts.push(a),
                    Event::NestedRead(path) => {
                        nested_reads.insert(path);
                    }
                    Event::NestedWrite(path) => {
                        nested_writes.insert(path);
                    }
                    other => emit(other),
                };
                let result = match completed.next() {
                    Some(done) => {
                        for event in done.events {
                            handle(event)
                        }
                        done.result
                    }
                    None => dispatch(tools, &s, &call, cancel, &mut handle),
                };
                if !model_attempts.is_empty() {
                    s.attempts.extend(model_attempts);
                    store.save(&mut s)?;
                }
                let is_error = result.is_err();
                let (output, writes) = result.unwrap_or_else(|e| {
                    let mut output = ToolOutput::from(format!("tool error: {e}"));
                    if let Ok(failure) = e.downcast::<sdk::ToolFailure>() {
                        output.details = Some(failure.details);
                    }
                    (output, StoreWrites::default())
                });
                cancel.check()?;
                if !output.images.is_empty() && pending_image_exchange.is_none() {
                    pending_image_exchange = s.history.iter().rposition(Message::user);
                }
                if call.name == "self_compact" && !is_error {
                    s.native_schedule.agent_note = Some(
                        call.args["note"]
                            .as_str()
                            .unwrap_or("")
                            .chars()
                            .take(4000)
                            .collect(),
                    );
                }
                if !writes.is_empty() {
                    s.history.push(Message::CodemodeStore(writes));
                }
                let (details, images) = (output.details.clone(), output.images.clone());
                s.history.push(Message::Result {
                    details: output.details,
                    id: call.id.clone(),
                    is_error,
                    nested_reads: nested_reads.into_iter().collect(),
                    nested_writes: nested_writes.into_iter().collect(),
                    text: output.text.clone(),
                    images: output.images,
                });
                store.save(&mut s)?;
                if let Some(details) = details {
                    emit(Event::ResultDetails {
                        id: call.id.clone(),
                        details,
                    });
                }
                if !images.is_empty() {
                    emit(Event::ResultImages(images));
                }
                emit(Event::Result {
                    id: call.id,
                    text: output.text,
                    is_error,
                });
            }
        }
        let queued = pending(idle);
        if idle && queued.is_empty() {
            s.active = false;
            store.save(&mut s)?;
            if s.native_schedule.agent_note.is_some() {
                let limit = turn_start;
                // A completed reply and its tools remain durable if a subsequent request fails.
                if let Err(error) = native_compaction::commit(
                    p,
                    store,
                    &mut s,
                    native_compaction::Request::automatic(limit, 0),
                    cancel,
                    emit,
                ) {
                    emit(Event::CompactionNotice(format!(
                        "Agent compaction request: {error}"
                    )));
                }
            }
            return Ok(());
        }
        if !queued.is_empty() {
            s.history.extend(queued);
            store.save(&mut s)?;
        }
    }
    bail!("turn limit reached")
}

// Close an interrupted exchange without dispatching its outstanding calls.
pub fn acknowledge(store: &mut dyn Store) -> Result<()> {
    let mut s = store.load()?;
    if !s.active {
        return Ok(());
    }
    let mut completed = Vec::new();
    for msg in s.history.iter().rev() {
        match msg {
            Message::Assistant { calls, .. } => {
                let pending: Vec<_> = calls
                    .iter()
                    .filter(|c| !completed.contains(&c.id))
                    .map(|c| c.id.clone())
                    .collect();
                for id in pending {
                    s.history.push(Message::Result {
                        details: None,
                        id,
                        is_error: true,
                        nested_reads: vec![],
                        nested_writes: vec![],
                        images: vec![],
                        text: "Interrupted: outcome unknown; inspect workspace before retrying."
                            .into(),
                    })
                }
                break;
            }
            Message::Result { id, .. } => completed.push(id.clone()),
            Message::Reasoning(_) | Message::CodemodeStore(_) | Message::Replay(_) => {}
            Message::Bash { .. } | Message::BranchSummary(_) | Message::Truncated(_) => break,
            Message::User(_) | Message::Images { .. } => break,
        }
    }
    s.active = false;
    store.save(&mut s)
}

#[derive(Debug)]
pub struct ContextOverflow;
impl std::fmt::Display for ContextOverflow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "provider context window exceeded")
    }
}
impl std::error::Error for ContextOverflow {}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn retention_uses_the_visible_exchange_after_a_checkpoint(
            text in ".{1,120}", tokens in 0u64..160,
        ) {
            let mut session = Session {
                checkpoint: Some(Checkpoint { through: 1, summary: "prior summary".into(), ..Default::default() }),
                history: vec![
                    Message::User("already covered".into()),
                    Message::User("old".repeat(400)),
                    Message::Assistant { text: "obsolete".into(), calls: vec![] },
                    Message::User("omitted".repeat(400)),
                ],
                keep_recent_tokens: Some(tokens),
                ..Session::default()
            };
            let exchange = vec![
                Message::User("check".into()),
                Message::Assistant { text: String::new(), calls: vec![Call {
                    id: "c".into(), name: "shell".into(), args: serde_json::json!({}),
                }] },
                Message::Result { details: None, id: "c".into(), text, images: vec![], is_error: true, nested_reads: vec![], nested_writes: vec![] },
            ];
            // An imported edit can replace several raw messages at one index.
            let bytes = serde_json::to_vec(&exchange).unwrap().len() - 1;
            session.context_edits.insert(2, exchange);
            session.context_edits.insert(3, vec![]);
            let end = session.history.len();
            let expected = if bytes as u64 <= tokens * 4 { 2 } else { end };
            prop_assert_eq!(session.compact_through(end, 0), expected);
        }
    }

    #[test]
    fn estimate_tokens_tail_respects_excluded_bash_and_context_edits() {
        let mut session = Session {
            history: vec![
                Message::User("q".into()),
                Message::Assistant {
                    text: "a".into(),
                    calls: vec![],
                },
                Message::Bash {
                    command: "seq 1 1000".into(),
                    outcome: sdk::ShellOutcome {
                        output: "x".repeat(4000),
                        exit_code: Some(0),
                        cancelled: false,
                        truncated: false,
                        elapsed_ms: Some(0),
                        full_output_path: None,
                    },
                    exclude: true,
                },
                Message::User("huge raw tail".repeat(400)),
            ],
            usage: vec![UsageRecord {
                checkpoint_through: 0,
                through: 2,
                input: 100,
                output: 50,
                ..Default::default()
            }],
            ..Session::default()
        };
        // Replace index 3 with empty edit; index 2 is excluded Bash -> tail is empty.
        session.context_edits.insert(3, vec![]);
        assert_eq!(session.estimated_tokens("", &[]), 150);

        // Replacing index 3 with a short message counts only that resolved message.
        let edited = Message::User("short".into());
        session.context_edits.insert(3, vec![edited.clone()]);
        let expected_tail_bytes = json_len(&[edited]).saturating_sub(2);
        assert_eq!(
            session.estimated_tokens("", &[]),
            150 + (expected_tail_bytes as u64).div_ceil(4)
        );
    }
}
