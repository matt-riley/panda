use crate::{safe, ui};
use crossterm::{
    cursor::MoveTo,
    execute,
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use panda_core::Call;
use reedline::{
    KeyCode, KeyModifiers, Reedline, ReedlineEvent, Signal, StatusLine,
    default_vi_insert_keybindings, default_vi_normal_keybindings, default_vi_visual_keybindings,
};
use std::{
    io::{self, Write},
    path::Path,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Thought,
    Text,
    Dim,
    User,
    Tool,
    Added,
    Removed,
}
impl Tone {
    fn paint(self, text: &str, color: bool) -> String {
        if color {
            let role = match self {
                Self::Dim | Self::Thought => Some("muted"),
                Self::User => Some("accent"),
                _ => None,
            };
            if let Some(ratatui::style::Color::Rgb(r, g, b)) =
                role.and_then(crate::terminal_config::color)
            {
                let prefix = match self {
                    Self::User => "1;",
                    Self::Thought => "3;",
                    _ => "",
                };
                return format!("\x1b[{prefix}38;2;{r};{g};{b}m{text}\x1b[0m");
            }
        }
        let code = match self {
            Self::Text => "0",
            Self::Dim => "90",
            Self::Thought => "3;90",
            Self::User => "1;36",
            Self::Tool => "33",
            Self::Added => "32;48;5;22",
            Self::Removed => "91;48;5;52",
        };
        if color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.into()
        }
    }
}

type Row = (Tone, String);
#[derive(Clone)]
enum DisplayRow {
    Plain(Tone, String),
    Markdown(Arc<[ratatui::text::Line<'static>]>, usize),
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut rows = vec![String::new()];
    let mut used = 0;
    let mut append = |g: &str| {
        let cells = g.width();
        if used > 0 && used + cells > width {
            rows.push(String::new());
            used = 0;
        }
        if cells <= width {
            rows.last_mut().unwrap().push_str(g);
            used += cells;
        }
    };
    for g in text.graphemes(true) {
        if g.width() <= width {
            append(g);
        } else {
            for c in g.chars() {
                append(c.encode_utf8(&mut [0; 4]));
            }
        }
    }
    rows
}

#[derive(Clone, Default)]
pub struct Footer {
    pub vim: crate::vim::Vim,
    pub location: String,
    pub session: String,
    pub model: String,
    pub effort: Option<String>,
    pub usage: String,
}
impl Footer {
    pub fn location(root: &Path, home: &Path) -> String {
        let mut label = root
            .strip_prefix(home)
            .map(|p| Path::new("~").join(p))
            .unwrap_or_else(|_| root.into())
            .display()
            .to_string();
        if let Ok(out) = Command::new("git")
            .args(["symbolic-ref", "--short", "-q", "HEAD"])
            .current_dir(root)
            .output()
            && out.status.success()
        {
            label.push_str(&format!(
                " ({})",
                String::from_utf8_lossy(&out.stdout).trim()
            ));
        }
        ui::inline(&label, 256)
    }
    fn render(&self, width: usize, color: bool) -> String {
        let mut right = ui::inline(&self.model, 150);
        if let Some(e) = &self.effort {
            right.push_str(&format!(" · {e}"));
        }
        let left = format!("{}  {} {}", self.vim.label(), self.session, self.usage)
            .trim_end()
            .to_owned();
        let gap = width.saturating_sub(left.width() + right.width()).max(1);
        let stats = if left.width() + right.width() < width {
            format!("{left}{}{right}", " ".repeat(gap))
        } else {
            let available = width.saturating_sub(right.width() + 1);
            if available < self.vim.label().width() {
                left
            } else {
                let short = wrap(&left, available)
                    .into_iter()
                    .next()
                    .unwrap_or_default();
                format!(
                    "{short}{}{right}",
                    " ".repeat(width.saturating_sub(short.width() + right.width()))
                )
            }
        };
        let line = |s: &str| wrap(s, width).into_iter().next().unwrap_or_default();
        Tone::Dim.paint(
            &format!(
                "{}\n{}\n{}",
                "─".repeat(width),
                line(self.vim.hints().as_deref().unwrap_or(&self.location)),
                line(&stats)
            ),
            color,
        )
    }
}
impl StatusLine for Footer {
    fn status(&mut self, _: &str, _: usize, columns: u16, color: bool) -> String {
        self.render(usize::from(columns.saturating_sub(1)).max(1), color)
    }
}

/// Display rows wrapped at `width`. `starts[i]` is where source row `i` begins in
/// `rows`; rows from `dirty` on are stale. Streaming only touches the tail, so a
/// frame re-wraps from the first changed row instead of the whole transcript.
#[derive(Default)]
struct Wrapped {
    width: usize,
    rows: Vec<DisplayRow>,
    starts: Vec<usize>,
    dirty: usize,
}
impl Wrapped {
    /// Rewrap everything: the width, the visible set or a row's expansion changed.
    fn invalidate(&mut self) {
        self.width = 0;
    }
    /// Source row `row` and every row after it changed or were appended.
    fn touch(&mut self, row: usize) {
        self.dirty = self.dirty.min(row);
    }
}
pub struct Screen {
    pub scrollback: Option<crate::scrollback::Scrollback>,
    _alternate: Option<AlternateScreen>,
    pub active: bool,
    pub retry: Option<(u32, std::time::Instant)>,
    live: String,
    selected_tool: Option<usize>,
    tool_rows: std::collections::HashMap<String, usize>,
    pub clipboard: Option<String>,
    pub recalled_images: Option<Vec<String>>,
    thoughts: bool,
    expanded: bool,
    previews: std::collections::HashMap<usize, (usize, String)>,
    color: bool,
    rows: Vec<Row>,
    // Cache wrapped transcript rows across editor repaints and page navigation.
    wrapped: Mutex<Wrapped>,
    replies: std::collections::HashMap<usize, crate::markdown::Reply>,
    current_reply: Option<usize>,
    pub footer: Footer,
    pub commands: std::collections::VecDeque<String>,
    offset: usize,
    input_rows: Arc<AtomicUsize>,
}
impl Screen {
    pub fn open(active: bool) -> io::Result<Self> {
        let alternate = active.then(AlternateScreen::enter).transpose()?;
        if active {
            execute!(io::stdout(), Clear(ClearType::All), MoveTo(0, 0))?;
        }
        Ok(Self {
            _alternate: alternate,
            scrollback: None,
            active,
            retry: None,
            live: String::new(),
            selected_tool: None,
            tool_rows: Default::default(),
            clipboard: None,
            recalled_images: None,
            thoughts: false,
            expanded: false,
            previews: Default::default(),
            color: std::env::var_os("NO_COLOR").is_none(),
            rows: Vec::new(),
            wrapped: Mutex::default(),
            replies: Default::default(),
            current_reply: None,
            offset: 0,
            input_rows: Arc::new(AtomicUsize::new(1)),
            footer: Footer::default(),
            commands: Default::default(),
        })
    }
    pub fn line(&mut self, tone: Tone, text: &str) {
        if self.scrollback.is_some() {
            println!("{}", tone.paint(&safe(text), self.color));
            return;
        }
        if !self.active {
            println!("{text}");
            return;
        }
        self.wrapped.get_mut().unwrap().touch(self.rows.len());
        self.rows.extend(
            safe(text)
                .replace('\t', "    ")
                .split('\n')
                .map(|line| (tone, line.to_owned())),
        );
        self.offset = 0;
    }
    pub fn stream(&mut self, text: &str) {
        if let Some(scroll) = &mut self.scrollback {
            return scroll.stream(text);
        }
        if !self.active {
            print!("{}", safe(text));
            let _ = io::stdout().flush();
            return;
        }
        if !text.is_empty() {
            self.reply().push(text);
        }
    }
    fn reply(&mut self) -> &mut crate::markdown::Reply {
        let index = *self.current_reply.get_or_insert_with(|| {
            let i = self.rows.len();
            self.rows.push((Tone::Text, String::new()));
            i
        });
        self.wrapped.get_mut().unwrap().touch(index);
        self.replies.entry(index).or_default()
    }
    pub fn end_reply(&mut self) {
        self.current_reply = None;
    }
    #[cfg(test)]
    pub(crate) fn has_open_reply(&self) -> bool {
        self.current_reply.is_some()
    }
    pub fn finish_reply(&mut self, text: &str) {
        if let Some(scroll) = &mut self.scrollback {
            return scroll.finish(text);
        }
        if !self.active {
            println!("{}", safe(text));
            return;
        }
        if !text.is_empty() || self.current_reply.is_some() {
            let is_new = self.current_reply.is_none();
            let index = *self.current_reply.get_or_insert_with(|| {
                let i = self.rows.len();
                self.rows.push((Tone::Text, String::new()));
                i
            });
            let changed = self.replies.entry(index).or_default().finish(text);
            if is_new || changed {
                self.wrapped.get_mut().unwrap().touch(index);
            }
        }
        self.end_reply();
    }
    pub fn delta(&mut self, tone: Tone, text: &str) {
        self.wrapped
            .get_mut()
            .unwrap()
            .touch(self.rows.len().saturating_sub(1));
        let clean = safe(text).replace('\t', "    ");
        let mut parts = clean.split('\n');
        let first = parts.next().unwrap_or_default();
        if let Some((prev, last)) = self.rows.last_mut()
            && *prev == tone
        {
            last.push_str(first);
        } else {
            self.rows.push((tone, first.to_owned()));
        }
        self.rows.extend(parts.map(|line| (tone, line.to_owned())));
    }
    pub fn clear(&mut self) {
        self.wrapped.get_mut().unwrap().invalidate();
        self.rows.clear();
        self.replies.clear();
        self.current_reply = None;
        self.previews.clear();
        self.tool_rows.clear();
        self.live.clear();
        self.selected_tool = None;
        self.clipboard = None;
        self.recalled_images = None;
        self.offset = 0;
    }
    pub fn tool_result(&mut self, call: Option<&Call>, text: &str, error: bool) {
        self.live.clear();
        if call.is_some_and(|c| c.name == "edit")
            && !error
            && let Some(hunk) = text.strip_prefix("saved\n")
        {
            for line in hunk.lines() {
                let tone = match line.chars().next() {
                    Some('−') => Tone::Removed,
                    Some('+') => Tone::Added,
                    _ => Tone::Dim,
                };
                self.line(tone, line);
            }
            return;
        }
        if let Some(c) = call.filter(|c| c.name == "edit" && !error && text == "saved") {
            for (key, prefix, tone) in [("old", "−", Tone::Removed), ("new", "+", Tone::Added)] {
                if let Some(snippet) = c.args[key].as_str() {
                    for line in snippet.split('\n').take(8) {
                        self.line(tone, &format!("{prefix} {}", ui::inline(line, 512)));
                    }
                    if snippet.split('\n').nth(8).is_some() {
                        self.line(tone, "  …");
                    }
                }
            }
        }
        let start = self.rows.len();
        if let Some(c) = call {
            self.tool_rows.insert(c.id.clone(), start);
        }
        self.line(
            if error { Tone::Removed } else { Tone::Dim },
            &ui::result(text, false),
        );
        self.previews
            .insert(start, (self.rows.len(), safe(text).replace('\t', "    ")));
    }
    fn dimensions() -> (usize, usize) {
        let (cols, rows) = terminal::size().unwrap_or((80, 24));
        (
            usize::from(cols.saturating_sub(1)).max(1),
            usize::from(rows),
        )
    }
    fn reflow(&self, width: usize) {
        let mut guard = self.wrapped.lock().unwrap();
        let cache = &mut *guard;
        if cache.width != width {
            cache.width = width;
            cache.dirty = 0;
        }
        let mut from = cache.dirty.min(cache.starts.len()).min(self.rows.len());
        if from == self.rows.len() && cache.starts.len() == from {
            cache.dirty = usize::MAX;
            return;
        }
        // An expanded preview replaces the rows it covers; restart at its first row.
        if let Some(start) = self
            .previews
            .iter()
            .filter(|&(&i, (end, _))| {
                i < from && from < *end && (self.expanded || self.selected_tool == Some(i))
            })
            .map(|(&i, _)| i)
            .min()
        {
            from = start;
        }
        let keep = cache.starts.get(from).copied().unwrap_or(cache.rows.len());
        cache.rows.truncate(keep);
        cache.starts.truncate(from);
        let mut skip = 0;
        for (i, (tone, s)) in self.rows.iter().enumerate().skip(from) {
            cache.starts.push(cache.rows.len());
            if i < skip || (*tone == Tone::Thought && !self.thoughts) {
                continue;
            }
            if let Some(reply) = self.replies.get(&i) {
                let rows = reply.rows(width);
                for idx in 0..rows.len() {
                    cache
                        .rows
                        .push(DisplayRow::Markdown(Arc::clone(&rows), idx));
                }
                continue;
            }
            if (self.expanded || self.selected_tool == Some(i))
                && let Some((end, full)) = self.previews.get(&i)
            {
                skip = *end;
                for line in full.lines() {
                    cache.rows.extend(
                        wrap(line, width)
                            .into_iter()
                            .map(|s| DisplayRow::Plain(*tone, s)),
                    );
                }
            } else {
                cache.rows.extend(
                    wrap(s, width)
                        .into_iter()
                        .map(|s| DisplayRow::Plain(*tone, s)),
                );
            }
        }
        cache.dirty = usize::MAX;
    }
    pub fn body(&self) -> String {
        let (w, h) = Self::dimensions();
        let input_rows = self.input_rows.load(Ordering::Relaxed);
        self.reflow(w);
        let cache = self.wrapped.lock().unwrap();
        let live: Vec<_> = self.live.lines().rev().take(3).collect();
        let count = h.saturating_sub(5 + input_rows + live.len());
        let end = cache
            .rows
            .len()
            .saturating_sub(self.offset.min(cache.rows.len().saturating_sub(count)));
        let start = end.saturating_sub(count);
        let mut out = String::new();
        for row in &cache.rows[start..end] {
            out.push_str(&match row {
                DisplayRow::Plain(tone, s) => tone.paint(s, self.color),
                DisplayRow::Markdown(lines, idx) => crate::markdown::ansi(&lines[*idx], self.color),
            });
            out.push('\n');
        }
        out.push_str(&"\n".repeat(count.saturating_sub(end - start)));
        for line in live.into_iter().rev() {
            out.push_str(&Tone::Dim.paint(&ui::inline(line, w / 2), self.color));
            out.push('\n');
        }
        out.push_str(&Tone::Dim.paint(&"─".repeat(w), self.color));
        out.push('\n');
        out
    }
    pub fn select_tool(&mut self, id: &str) -> anyhow::Result<()> {
        let index = *self
            .tool_rows
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("no expandable result with ID {id}"))?;
        self.selected_tool = if self.selected_tool == Some(index) {
            None
        } else {
            Some(index)
        };
        self.wrapped.lock().unwrap().invalidate();
        Ok(())
    }
    pub fn clear_live(&mut self) {
        self.live.clear();
    }
    fn page_size(&self, height: usize) -> usize {
        let live = self.live.lines().take(3).count();
        height
            .saturating_sub(5 + self.input_rows.load(Ordering::Relaxed) + live)
            .max(1)
    }
    pub fn live_chunk(&mut self, chunk: &str) {
        self.live.push_str(&safe(chunk).replace('\t', "    "));
        if self.live.len() > 4096 {
            let start = self.live.ceil_char_boundary(self.live.len() - 4096);
            self.live.drain(..start);
        }
    }
    pub fn draw_working(
        &self,
        frame: &mut ratatui::Frame,
        draft: &str,
        cursor: usize,
        selection: Option<(usize, usize)>,
        elapsed: std::time::Duration,
    ) {
        use crate::renderer::{ACCENT, MUTED, ink};
        use ratatui::{
            layout::{Constraint, Layout},
            style::{Color, Modifier},
            text::Line,
            widgets::{Block, Borders, Paragraph},
        };
        let area = frame.area();
        if area.is_empty() {
            return;
        }
        let width = usize::from(area.width.saturating_sub(1)).max(1);
        let prompt_width = width.saturating_sub(2).max(1);
        let mut draft_lines = vec![Line::from("❯ ")];
        let mut width_used = 0;
        let mut caret = (0, 0);
        for (offset, grapheme) in draft.grapheme_indices(true) {
            let newline = grapheme == "\n" || grapheme == "\r\n";
            let display = if grapheme == "\t" { "    " } else { grapheme };
            if !newline && width_used > 0 && width_used + display.width() > prompt_width {
                draft_lines.push(Line::from("│ "));
                width_used = 0;
            }
            if offset <= cursor {
                caret = (draft_lines.len() - 1, width_used);
            }
            if newline {
                draft_lines.push(Line::from("│ "));
                width_used = 0;
            } else {
                let style = if selection.is_some_and(|(start, end)| (start..end).contains(&offset))
                {
                    ratatui::style::Style::default().add_modifier(Modifier::REVERSED)
                } else {
                    Default::default()
                };
                draft_lines
                    .last_mut()
                    .unwrap()
                    .push_span(ratatui::text::Span::styled(display, style));
                width_used += display.width();
            }
        }
        if cursor == draft.len() {
            caret = (draft_lines.len() - 1, width_used);
        }
        let prompt_height =
            (draft_lines.len().clamp(1, 4) as u16).min(area.height.saturating_sub(5).max(1));
        let [history, activity, prompt, footer] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(prompt_height + 2),
            Constraint::Length(2),
        ])
        .areas(area);
        self.reflow(width);
        let cached = self.wrapped.lock().unwrap();
        let live: Vec<_> = self
            .live
            .lines()
            .rev()
            .take(3.min(history.height.into()))
            .collect();
        let room = usize::from(history.height).saturating_sub(live.len());
        let mut lines: Vec<_> = cached
            .rows
            .iter()
            .skip(cached.rows.len().saturating_sub(room))
            .map(|row| {
                let (tone, text) = match row {
                    DisplayRow::Plain(t, s) => (t, s),
                    DisplayRow::Markdown(lines, idx) => {
                        let line = &lines[*idx];
                        return if self.color {
                            line.clone()
                        } else {
                            Line::raw(line.to_string())
                        };
                    }
                };
                let color = match tone {
                    Tone::Thought | Tone::Dim => MUTED,
                    Tone::Text => Color::Reset,
                    Tone::User => ACCENT,
                    Tone::Tool => Color::Yellow,
                    Tone::Added => Color::Green,
                    Tone::Removed => Color::Red,
                };
                Line::from(text.as_str()).style(ink(color, self.color))
            })
            .collect();
        lines.extend(
            live.into_iter()
                .rev()
                .map(|s| Line::from(s).style(ink(MUTED, self.color))),
        );
        frame.render_widget(Paragraph::new(lines), history);
        let spinner = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]
            [(elapsed.as_millis() / 125 % 10) as usize];
        let hints = if width >= 65 {
            "   Enter steer · Alt-Enter queue · Ctrl-C stop"
        } else {
            ""
        };
        let status = format!(
            "{spinner} Working…  {}:{:02}{hints}",
            elapsed.as_secs() / 60,
            elapsed.as_secs() % 60
        );
        let status = self
            .retry
            .and_then(|(attempt, deadline)| {
                deadline
                    .checked_duration_since(std::time::Instant::now())
                    .map(|t| {
                        format!(
                            "{spinner} Retry {attempt}/3 in {}s · Ctrl-C stop",
                            t.as_secs_f64().ceil()
                        )
                    })
            })
            .unwrap_or(status);
        frame.render_widget(
            Paragraph::new(status).style(ink(ACCENT, self.color).add_modifier(Modifier::BOLD)),
            activity,
        );
        let block = Block::default()
            .borders(Borders::TOP | Borders::BOTTOM)
            .border_style(ink(MUTED, self.color));
        let inner = block.inner(prompt);
        frame.render_widget(block, prompt);
        let (row, column) = caret;
        let skip = (row + 1).saturating_sub(inner.height.into());
        let prompt_lines = draft_lines
            .into_iter()
            .skip(skip)
            .take(inner.height.into())
            .collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(prompt_lines), inner);
        let stats = self.footer.render(width, false);
        let footer_lines: Vec<_> = stats.lines().skip(1).map(Line::from).collect();
        frame.render_widget(
            Paragraph::new(footer_lines).style(ink(MUTED, self.color)),
            footer,
        );
        if inner.height > 0 && inner.width > 0 {
            frame.set_cursor_position((
                inner.x + (2 + column).min(usize::from(inner.width - 1)) as u16,
                inner.y + ((row.saturating_sub(skip)) as u16).min(inner.height - 1),
            ));
        }
    }
    pub fn read(&mut self, editor: &mut Option<Reedline>) -> io::Result<Signal> {
        let mut engine = editor.take().unwrap();
        if self.active {
            engine = engine.with_status_line(Box::new(self.footer.clone()));
            execute!(io::stdout(), Clear(ClearType::All), MoveTo(0, 0))?;
        }
        let signal = loop {
            let signal = engine.read_line(&ui::Status(self))?;
            if let Signal::HostCommand(action) = &signal {
                if action.starts_with(':') {
                    break signal;
                }
                if action == "paste-image" {
                    match crate::attachments::clipboard() {
                        Ok(image) => {
                            self.clipboard = Some(image);
                            self.line(Tone::Dim, "Clipboard image attached · :detach to remove");
                        }
                        Err(e) => self.line(Tone::Removed, &e.to_string()),
                    }
                    continue;
                }
                if action == "expand" || action == "thoughts" {
                    if action == "expand" {
                        self.expanded = !self.expanded;
                    } else {
                        self.thoughts = !self.thoughts;
                    }
                    self.wrapped.lock().unwrap().invalidate();
                    continue;
                }
                let (w, h) = Self::dimensions();
                self.reflow(w);
                let page = self.page_size(h);
                self.offset = if action == "page-up" {
                    self.offset
                        .saturating_add(page)
                        .min(self.wrapped.lock().unwrap().rows.len().saturating_sub(page))
                } else {
                    self.offset.saturating_sub(page)
                };
                continue;
            }
            break signal;
        };
        *editor = Some(engine);
        Ok(signal)
    }
}
thread_local! {
    static IN_ALTERNATE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// A picker can open before, inside or independently of the fullscreen UI.
pub struct AlternateScreen(bool);
impl AlternateScreen {
    pub fn enter() -> io::Result<Self> {
        let owner = !IN_ALTERNATE.get();
        if owner {
            execute!(io::stdout(), EnterAlternateScreen)?;
            IN_ALTERNATE.set(true);
        }
        Ok(Self(owner))
    }
}
impl Drop for AlternateScreen {
    fn drop(&mut self) {
        if self.0 {
            IN_ALTERNATE.set(false);
            let _ = execute!(io::stdout(), LeaveAlternateScreen);
        }
    }
}
// Reedline measures the editable buffer before rendering its prompt. Reserve those
// physical rows so multiline paste grows upwards and the footer stays in view.
struct InputLayout(Arc<AtomicUsize>);
impl reedline::Highlighter for InputLayout {
    fn highlight(&self, line: &str, _cursor: usize) -> reedline::StyledText {
        let width = Screen::dimensions().0 + 1;
        let rows = line
            .split('\n')
            .map(|s| (2 + s.width()).div_ceil(width))
            .sum();
        self.0.store(rows, Ordering::Relaxed);
        let mut text = reedline::StyledText::default();
        text.push((Default::default(), line.to_owned()));
        text
    }
}
impl Screen {
    pub fn editor(&mut self, root: &Path) -> Reedline {
        let mut insert = default_vi_insert_keybindings();
        use reedline::MenuBuilder;
        insert.add_binding(
            KeyModifiers::NONE,
            KeyCode::Tab,
            ReedlineEvent::UntilFound(vec![
                ReedlineEvent::Menu("completion".into()),
                ReedlineEvent::MenuNext,
            ]),
        );
        insert.add_binding(
            KeyModifiers::CONTROL,
            KeyCode::Char('g'),
            ReedlineEvent::OpenEditor,
        );
        insert.add_binding(
            KeyModifiers::CONTROL,
            KeyCode::Char('v'),
            ReedlineEvent::ExecuteHostCommand("paste-image".into()),
        );
        let mut normal = default_vi_normal_keybindings();
        for bindings in [&mut insert, &mut normal] {
            bindings.add_binding(
                KeyModifiers::CONTROL,
                KeyCode::Char('x'),
                ReedlineEvent::ExecuteHostCommand(":copy".into()),
            );
        }
        let mut visual = default_vi_visual_keybindings();
        if self.active {
            for bindings in [&mut insert, &mut normal, &mut visual] {
                for (key, name) in [('o', "expand"), ('t', "thoughts")] {
                    bindings.add_binding(
                        KeyModifiers::CONTROL,
                        KeyCode::Char(key),
                        ReedlineEvent::ExecuteHostCommand(name.into()),
                    );
                }
                for (key, name) in [
                    (KeyCode::PageUp, "page-up"),
                    (KeyCode::PageDown, "page-down"),
                ] {
                    bindings.add_binding(
                        KeyModifiers::NONE,
                        key,
                        ReedlineEvent::ExecuteHostCommand(name.into()),
                    );
                }
            }
        }
        self.footer.vim = crate::vim::Vim::new(insert, normal, visual);
        Reedline::create()
            .with_completer(Box::new(crate::attachments::Completion(root.into())))
            .with_menu(reedline::ReedlineMenu::EngineCompleter(Box::new(
                reedline::ColumnarMenu::default().with_name("completion"),
            )))
            .with_highlighter(Box::new(InputLayout(self.input_rows.clone())))
            .with_edit_mode(Box::new(self.footer.vim.clone()))
            .use_bracketed_paste(true)
            .with_ansi_colors(std::env::var_os("NO_COLOR").is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn snapshot(screen: &Screen) -> Vec<String> {
        screen
            .wrapped
            .lock()
            .unwrap()
            .rows
            .iter()
            .map(|row| match row {
                DisplayRow::Plain(tone, s) => tone.paint(s, false),
                DisplayRow::Markdown(lines, idx) => crate::markdown::ansi(&lines[*idx], false),
            })
            .collect()
    }

    proptest! {
        /// Re-wrapping only the changed tail gives exactly what a full rebuild gives.
        #[test]
        fn incremental_reflow_matches_full_rebuild(
            steps in prop::collection::vec((0u8..6, "[a-z \\n#*`]{0,24}"), 1..40),
            width in 4usize..40,
        ) {
            let mut screen = Screen::open(false).unwrap();
            screen.active = true;
            for (n, (kind, text)) in steps.iter().enumerate() {
                match kind {
                    0 => screen.line(Tone::Dim, text),
                    1 => screen.stream(text),
                    2 => screen.finish_reply(text),
                    3 => screen.delta(Tone::Thought, text),
                    4 => screen.delta(Tone::Text, text),
                    _ => {
                        let call = Call {
                            id: format!("c{n}"),
                            name: "read".into(),
                            args: serde_json::json!({}),
                        };
                        screen.tool_result(Some(&call), &format!("{text}\n{text}"), false);
                        if n % 3 == 0 {
                            screen.select_tool(&call.id).unwrap();
                        }
                    }
                }
                screen.reflow(width);
                let incremental = snapshot(&screen);
                screen.wrapped.get_mut().unwrap().invalidate();
                screen.reflow(width);
                prop_assert_eq!(incremental, snapshot(&screen));
            }
        }
    }

    #[test]
    fn streamed_reply_matches_reopening_the_saved_session() {
        use crate::{active::display, show};
        use panda_core::{Call, Cancel, Emit, Event, Message, Provider, Store, turn};
        struct Script(&'static str);
        impl Provider for Script {
            fn reply(
                &mut self,
                _: &str,
                _: &[Message],
                _: &[serde_json::Value],
                _: &Cancel,
                emit: &mut Emit,
            ) -> anyhow::Result<(String, Vec<Call>)> {
                for c in self.0.chars() {
                    emit(Event::Text(c.to_string()));
                }
                Ok((self.0.into(), vec![]))
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let mut db = panda_local::store::Disk::open(dir.path(), dir.path(), None).unwrap();
        let mut live = Screen::open(false).unwrap();
        live.active = true;
        show(&db, &mut live).unwrap();
        let text = "## Answer\n\n- **bold** and `inline`\n\n```rs\nfn main() {}\n```";
        live.line(Tone::User, "you> review");
        let coding = panda_coding::Coding {
            workspace: panda_memory::Files(Default::default()),
            skills: panda_memory::EmptySkills,
        };
        let mut completed = 0;
        turn(
            &mut Script(text),
            &mut db,
            &coding,
            "review".into(),
            &Cancel::default(),
            &mut |event| {
                if matches!(event, Event::AssistantComplete(_)) {
                    let before = live.body();
                    display(event, &mut live, &mut Default::default());
                    assert_eq!(live.body(), before);
                    completed += 1;
                } else {
                    display(event, &mut live, &mut Default::default());
                    live.reflow(37);
                }
            },
        )
        .unwrap();
        live.footer.usage = crate::usage(&db.load().unwrap());
        assert_eq!(completed, 1);
        assert!(
            matches!(db.load().unwrap().history.last(),Some(Message::Assistant{text:raw,..}) if raw==text)
        );
        let id = db.id();
        drop(db);
        let db = panda_local::store::Disk::open(dir.path(), dir.path(), Some(id)).unwrap();
        let mut resumed = Screen::open(false).unwrap();
        resumed.active = true;
        show(&db, &mut resumed).unwrap();
        assert_eq!(live.body(), resumed.body());
        for w in [11, 37, 80] {
            let frame = |s: &Screen| {
                let mut term =
                    ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, 30)).unwrap();
                term.draw(|f| s.draw_working(f, "", 0, None, std::time::Duration::ZERO))
                    .unwrap();
                term.backend().buffer().clone()
            };
            assert_eq!(frame(&live), frame(&resumed));
        }
        live.active = false;
        resumed.active = false;
    }

    #[test]
    fn oversized_grapheme_preserves_both_characters() {
        assert_eq!(wrap("🪀𑩗", 2), ["🪀", "𑩗"]);
    }

    #[test]
    fn work_indicator_is_above_prompt_even_with_a_draft() {
        let mut screen = Screen::open(false).unwrap();
        for (draft, label) in [
            ("", "Working"),
            ("correction", "Working"),
            ("correction", "Retry 1/3"),
        ] {
            if label.starts_with("Retry") {
                screen.retry = Some((
                    1,
                    std::time::Instant::now() + std::time::Duration::from_secs(4),
                ));
            }
            let mut term =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 18)).unwrap();
            term.draw(|f| {
                screen.draw_working(f, draft, draft.len(), None, std::time::Duration::ZERO)
            })
            .unwrap();
            let buf = term.backend().buffer();
            let lines = buf
                .content
                .chunks(40)
                .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
                .collect::<Vec<_>>();
            let status = lines.iter().position(|l| l.contains(label)).unwrap();
            assert!(lines[status + 1].contains("──"));
            assert!(lines[status + 2].contains(&format!("❯ {draft}")));
            assert!(lines[status + 3].contains("──"));
            assert!(lines.len() <= 18);
        }
    }
    proptest! {
        #[test]
        fn layout_fits_terminal_cells(text in any::<String>(), width in 2usize..160) {
            let clean=ui::inline(&text,256);
            let rows=wrap(&clean,width);
            prop_assert!(rows.iter().all(|s|s.width()<=width));
            prop_assert_eq!(rows.concat(),clean);
        }
    }

    proptest! {
        #[test]
        fn busy_and_picker_frames_fit_small_terminals(w in 1u16..95, h in 1u16..30, draft in ".{0,64}") {
            let screen=Screen::open(false).unwrap();
            let mut term=ratatui::Terminal::new(ratatui::backend::TestBackend::new(w,h)).unwrap();
            term.draw(|f|screen.draw_working(f,&draft,draft.len(),None,std::time::Duration::from_secs(123))).unwrap();
            let labels=vec![draft.clone()];
            term.draw(|f| crate::renderer::picker(f,"Reasoning effort",&draft,&labels,crate::renderer::PickerResults{hint:None,ids:&[0],pos:0,preview:None},false)).unwrap();
            term.draw(|f| crate::renderer::picker(f,"Resume session",&draft,&labels,crate::renderer::PickerResults{hint:None,ids:&[0],pos:0,preview:Some(&draft)},false)).unwrap();
            prop_assert_eq!(term.backend().buffer().content.len(),usize::from(w)*usize::from(h));
        }
    }

    #[test]
    fn footer_uses_two_status_rows_below_the_rule() {
        let footer = Footer {
            vim: Default::default(),
            effort: None,
            location: "~:code (main)".into(),
            session: "Plan".into(),
            usage: "↑6 ↓12".into(),
            model: "deepseek/flash".into(),
        };
        let plain = footer.render(60, false);
        let rows: Vec<_> = plain.lines().collect();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0], "─".repeat(60));
        assert_eq!(rows[1], "~:code (main)");
        assert_eq!(rows[2].width(), 60);
        assert!(rows[2].starts_with("insert  Plan"));
        assert!(rows[2].ends_with("deepseek/flash"));
        assert!(!plain.contains('\x1b'));
    }

    #[test]
    fn finish_reply_with_unchanged_text_preserves_wrapped_cache() {
        let mut screen = Screen::open(false).unwrap();
        screen.active = true;
        screen.stream("Hello **world**");
        screen.reflow(40);
        assert_eq!(screen.wrapped.lock().unwrap().dirty, usize::MAX);

        // Finishing with the already-streamed text must not dirty the cache.
        screen.finish_reply("Hello **world**");
        assert_eq!(screen.wrapped.lock().unwrap().dirty, usize::MAX);

        // Appending a new line only dirties the newly appended row, not row 0.
        screen.line(Tone::Dim, "Clipboard image attached · :detach to remove");
        assert_eq!(screen.wrapped.lock().unwrap().dirty, 1);
        screen.active = false;
    }

    #[test]
    fn tabs_are_expanded_in_tool_previews_live_output_and_working_draft() {
        let mut screen = Screen::open(false).unwrap();
        screen.active = true;
        let call = Call {
            id: "t1".into(),
            name: "read".into(),
            args: serde_json::json!({"path": "a.txt"}),
        };
        screen.tool_result(Some(&call), "col1\tcol2", false);
        screen.select_tool("t1").unwrap();
        screen.reflow(20);
        {
            let cache = screen.wrapped.lock().unwrap();
            let rendered: Vec<_> = cache
                .rows
                .iter()
                .map(|r| match r {
                    DisplayRow::Plain(_, s) => s.clone(),
                    DisplayRow::Markdown(lines, idx) => lines[*idx].to_string(),
                })
                .collect();
            assert!(rendered.iter().any(|s| s.contains("col1    col2")));
            assert!(rendered.iter().all(|s| !s.contains('\t')));
        }

        screen.live_chunk("live\tchunk");
        assert!(screen.live.contains("live    chunk"));
        assert!(!screen.live.contains('\t'));

        let draft = "\ta";
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(30, 12)).unwrap();
        term.draw(|f| screen.draw_working(f, draft, draft.len(), None, std::time::Duration::ZERO))
            .unwrap();
        let buf = term.backend().buffer();
        let lines = buf
            .content
            .chunks(30)
            .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
            .collect::<Vec<_>>();
        assert!(lines.iter().any(|l| l.contains("live    chunk")));
        assert!(lines.iter().any(|l| l.contains("❯     a")));
        assert!(lines.iter().all(|l| !l.contains('\t')));
        // Cursor should be after "❯ " (2) + "    " (4) + "a" (1) = column 7.
        assert_eq!(term.get_cursor_position().unwrap().x, 7);
        screen.active = false;
    }

    #[test]
    fn clear_live_removes_pinned_output_and_page_size_accounts_for_live_rows() {
        let mut screen = Screen::open(false).unwrap();
        assert_eq!(screen.page_size(24), 18);

        screen.live_chunk("line 1\nline 2\nline 3\nline 4");
        // Live area is capped at 3 lines.
        assert_eq!(screen.page_size(24), 15);
        assert_eq!(screen.page_size(6), 1);
        assert!(screen.body().contains("line 4"));

        screen.clear_live();
        assert_eq!(screen.page_size(24), 18);
        assert!(!screen.body().contains("line 4"));
    }
}
