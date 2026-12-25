//! A reply keeps its Markdown source until layout. Token boundaries never become
//! document boundaries, so later input can complete fences and reference links.
use ratatui::{
    prelude::IntoCrossterm,
    style::Style,
    text::{Line, Span},
};
use std::sync::{Arc, Mutex};
use unicode_width::UnicodeWidthStr;

#[derive(Clone)]
struct Theme;
impl tui_markdown::StyleSheet for Theme {
    fn heading(&self, _: u8) -> Style {
        Style::new().fg(crate::renderer::ACCENT).bold()
    }
    fn heading_marker(&self, _: u8) -> &str {
        ""
    }
    fn code(&self) -> Style {
        Style::new().light_yellow()
    }
    fn code_block_fence(&self) -> &str {
        "──"
    }
}

struct LayoutCache {
    width: usize,
    source_len: usize,
    rows: Arc<[Line<'static>]>,
    /// Byte offset in `sanitized` up to which `prefix_rows` are committed.
    prefix_end: usize,
    prefix_rows: Vec<Line<'static>>,
}

#[derive(Default)]
pub struct Reply {
    source: String,
    sanitized: String,
    has_ref_def: bool,
    layout: Mutex<Option<LayoutCache>>,
    #[cfg(test)]
    parsed_bytes: std::sync::atomic::AtomicUsize,
}
impl Reply {
    pub fn push(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.source.push_str(text);
        let prev_len = self.sanitized.len();
        self.sanitized
            .push_str(&crate::safe(text).replace('\t', "    "));
        if !self.has_ref_def {
            let from = self
                .sanitized
                .floor_char_boundary(prev_len.saturating_sub(1));
            if self.sanitized[from..].contains("]:") {
                self.has_ref_def = true;
            }
        }
    }
    /// Ensures the reply matches `text`. Returns `true` if the content changed.
    pub fn finish(&mut self, text: &str) -> bool {
        if self.source != text {
            self.source.clear();
            self.sanitized.clear();
            self.has_ref_def = false;
            *self.layout.get_mut().unwrap() = None;
            self.push(text);
            true
        } else {
            false
        }
    }
    pub fn rows(&self, width: usize) -> Arc<[Line<'static>]> {
        let mut guard = self.layout.lock().unwrap();
        if let Some(cache) = guard.as_ref()
            && cache.width == width
            && cache.source_len == self.sanitized.len()
        {
            return Arc::clone(&cache.rows);
        }

        // Try incremental prefix reuse when appending to an existing same-width layout
        // without reference link definitions.
        if !self.has_ref_def
            && let Some(cache) = guard.as_mut()
            && cache.width == width
            && cache.source_len < self.sanitized.len()
        {
            let new_split = find_safe_split(&self.sanitized, cache.prefix_end);
            let split = new_split.max(cache.prefix_end);
            if split > 0 && is_safe_tail(&self.sanitized[split..]) {
                if split > cache.prefix_end {
                    let chunk = self.sanitized[cache.prefix_end..split].trim_end_matches('\n');
                    if !chunk.is_empty() {
                        if !cache.prefix_rows.is_empty() {
                            cache.prefix_rows.push(Line::default());
                        }
                        cache.prefix_rows.extend(self.render_slice(chunk, width));
                    }
                    cache.prefix_end = split;
                }
                let tail = &self.sanitized[cache.prefix_end..];
                let tail_rows = self.render_slice(tail, width);
                let mut combined =
                    Vec::with_capacity(cache.prefix_rows.len() + 1 + tail_rows.len());
                combined.extend(cache.prefix_rows.iter().cloned());
                if !cache.prefix_rows.is_empty() {
                    combined.push(Line::default());
                }
                combined.extend(tail_rows);
                let rows: Arc<[Line<'static>]> = combined.into();
                cache.source_len = self.sanitized.len();
                cache.rows = Arc::clone(&rows);
                return rows;
            }
        }

        // Full render fallback (first render, width change, ref-def present, or unsafe tail).
        let (prefix_end, prefix_rows, rows_vec) = if !self.has_ref_def {
            let split = find_safe_split(&self.sanitized, 0);
            if split > 0 && is_safe_tail(&self.sanitized[split..]) {
                let prefix = self.sanitized[..split].trim_end_matches('\n');
                let p_rows = self.render_slice(prefix, width);
                let t_rows = self.render_slice(&self.sanitized[split..], width);
                let mut combined = Vec::with_capacity(p_rows.len() + 1 + t_rows.len());
                combined.extend(p_rows.iter().cloned());
                if !p_rows.is_empty() {
                    combined.push(Line::default());
                }
                combined.extend(t_rows);
                (split, p_rows, combined)
            } else {
                (0, Vec::new(), self.render_slice(&self.sanitized, width))
            }
        } else {
            (0, Vec::new(), self.render_slice(&self.sanitized, width))
        };

        let rows: Arc<[Line<'static>]> = rows_vec.into();
        *guard = Some(LayoutCache {
            width,
            source_len: self.sanitized.len(),
            rows: Arc::clone(&rows),
            prefix_end,
            prefix_rows,
        });
        rows
    }

    fn render_slice(&self, input: &str, width: usize) -> Vec<Line<'static>> {
        #[cfg(test)]
        self.parsed_bytes
            .fetch_add(input.len(), std::sync::atomic::Ordering::Relaxed);
        let options =
            tui_markdown::Options::new(Theme).table_width(width.clamp(1, u16::MAX as usize) as u16);
        let text = tui_markdown::from_str_with_options(input, &options);
        let mut rows = Vec::new();
        for line in &text.lines {
            let mut row = Line::default();
            let mut used = 0;
            let mut append = |s: &str, style: Style| {
                let cells = s.width();
                if used > 0 && used + cells > width {
                    rows.push(std::mem::take(&mut row));
                    used = 0;
                }
                if cells > width {
                    return;
                }
                if let Some(last) = row.spans.last_mut()
                    && last.style == style
                {
                    last.content.to_mut().push_str(s);
                } else {
                    row.spans.push(Span::styled(s.to_owned(), style));
                }
                used += cells;
            };
            for g in line.styled_graphemes(text.style) {
                // Character entities may decode to controls after source sanitization.
                if g.symbol.chars().any(char::is_control) {
                    continue;
                }
                if g.symbol.width() > width {
                    for ch in g.symbol.chars() {
                        append(ch.encode_utf8(&mut [0; 4]), g.style);
                    }
                } else {
                    append(g.symbol, g.style);
                }
            }
            rows.push(row);
        }
        rows
    }
}

/// Checks whether a line starts a plain paragraph (not a list, blockquote,
/// heading, fence, table, HTML block, thematic break, or indented block).
fn is_plain_paragraph_start(line: &str) -> bool {
    let Some(first) = line.chars().next() else {
        return false;
    };
    !matches!(
        first,
        ' ' | '\t' | '-' | '*' | '+' | '>' | '|' | '#' | '~' | '`' | '<' | '[' | '_' | '=' | '0'
            ..='9'
    )
}

fn is_safe_tail(tail: &str) -> bool {
    let first_line = tail.lines().next().unwrap_or("");
    !first_line.is_empty() && is_plain_paragraph_start(first_line)
}

fn parse_fence(line: &str) -> Option<(char, usize)> {
    let trimmed = line
        .strip_prefix("   ")
        .or_else(|| line.strip_prefix("  "))
        .or_else(|| line.strip_prefix(' '))
        .unwrap_or(line);
    let ch = trimmed.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    (count >= 3).then_some((ch, count))
}

/// Finds the latest safe byte offset `> from` in `input` that falls immediately
/// after one or more blank lines outside any open code fence, following a plain
/// paragraph or closed code fence, and immediately before a plain paragraph.
fn find_safe_split(input: &str, from: usize) -> usize {
    let slice = &input[from..];
    let mut fence: Option<(char, usize)> = None;
    let mut in_plain_block = false;
    let mut closed_fence = false;
    let mut at_block_start = true;
    let mut pending_split: Option<usize> = None;
    let mut best_split = 0;

    let mut pos = 0;
    for raw_line in slice.split_inclusive('\n') {
        let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
        pos += raw_line.len();

        if let Some((fc, fcount)) = fence {
            if let Some((c, n)) = parse_fence(line)
                && c == fc
                && n >= fcount
                && line.trim().chars().all(|x| x == fc)
            {
                fence = None;
                closed_fence = true;
            }
            continue;
        }

        if line.is_empty() {
            if (in_plain_block || closed_fence || pending_split.is_some())
                && raw_line.ends_with('\n')
            {
                pending_split = Some(from + pos);
            }
            in_plain_block = false;
            closed_fence = false;
            at_block_start = true;
            continue;
        }

        if let Some(split_pos) = pending_split.take()
            && is_plain_paragraph_start(line)
        {
            best_split = split_pos;
        }

        if at_block_start {
            at_block_start = false;
            if let Some(f) = parse_fence(line) {
                fence = Some(f);
            } else if is_plain_paragraph_start(line) {
                in_plain_block = true;
            }
        } else if in_plain_block {
            // A setext underline (`===` or `---`) or table delimiter (`|`) could turn
            // the paragraph into another block type; treat it as non-plain.
            if line.contains('|') || line.trim().chars().all(|c| matches!(c, '=' | '-')) {
                in_plain_block = false;
            }
        }
    }

    best_split
}

pub fn ansi(line: &Line<'_>, color: bool) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for span in &line.spans {
        if color && span.style != Style::default() {
            let style: ratatui::crossterm::style::ContentStyle = span.style.into_crossterm();
            write!(out, "{}", style.apply(span.content.as_ref())).unwrap();
        } else {
            out.push_str(&span.content);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const SAMPLE: &str = "## Review\n\n- **bold** and `inline`\n- [see][doc]\n\n```rust\nlet x = \"**literal**\";\n```\n\n[doc]: https://example.org";

    #[test]
    fn every_character_boundary_including_partial_fences() {
        for width in [2, 11, 44, 80] {
            let mut resumed = Reply::default();
            resumed.finish(SAMPLE);
            let expected = resumed.rows(width);
            for (split, _) in SAMPLE.char_indices() {
                let mut live = Reply::default();
                live.push(&SAMPLE[..split]);
                let _ = live.rows(width);
                live.push(&SAMPLE[split..]);
                assert_eq!(live.rows(width), expected);
            }
        }
        let mut reply = Reply::default();
        reply.finish(SAMPLE);
        let rows = reply.rows(100);
        let plain = rows
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(plain.contains("Review") && !plain.contains("## Review"));
        assert!(plain.contains("bold and inline") && plain.contains("**literal**"));
        assert!(rows.iter().flat_map(|l| &l.spans).any(|s| {
            s.content.contains("bold")
                && s.style
                    .add_modifier
                    .contains(ratatui::style::Modifier::BOLD)
        }));
    }

    #[test]
    fn rows_cache_reuses_arc_and_streams_incrementally() {
        let mut live = Reply::default();
        let mut full = String::new();
        for i in 0..40 {
            let chunk = if i == 0 {
                format!("Paragraph {i} with **bold** text and `code`.")
            } else {
                format!("\n\nParagraph {i} with **bold** text and `code`.")
            };
            full.push_str(&chunk);
            live.push(&chunk);
            let rows = live.rows(80);
            let cached = live.rows(80);
            assert!(Arc::ptr_eq(&rows, &cached));
        }

        let mut oneshot = Reply::default();
        oneshot.finish(&full);
        assert_eq!(live.rows(80), oneshot.rows(80));

        // Incremental prefix caching keeps total parsed bytes linear in document size
        // instead of O(N^2) (~20x full.len() for 40 chunks).
        let parsed = live.parsed_bytes.load(std::sync::atomic::Ordering::Relaxed);
        assert!(
            parsed < full.len() * 4,
            "expected linear incremental parsing (< {}), parsed {parsed} bytes",
            full.len() * 4
        );
    }

    proptest! {
        #[test]
        fn chunk_partitions_match_one_shot_after_each_redraw(
            tokens in prop::collection::vec(prop_oneof![
                Just("**".to_owned()), Just("\n```".to_owned()), Just("~".to_owned()),
                Just("\n- ".to_owned()),Just("&#27;".to_owned()),Just("🪀𑩗".to_owned()),
                Just("\n|---|---|\n".to_owned()),".{0,7}"
            ],0..36),
            cuts in prop::collection::vec(1usize..14,1..12), width in 2usize..96
        ) {
            let source=tokens.concat();
            let characters:Vec<_>=source.char_indices().map(|(i,_)|i).chain([source.len()]).collect();
            let mut live=Reply::default();
            let mut start=0;
            for amount in cuts.iter().cycle(){
                if start+1>=characters.len(){break;}
                let end=(start+amount).min(characters.len()-1);
                live.push(&source[characters[start]..characters[end]]);
                let mut resumed=Reply::default();
                resumed.finish(&source[..characters[end]]);
                let rows=live.rows(width);
                prop_assert!(rows.iter().all(|l|l.width()<=width && !ansi(l,false).chars().any(char::is_control)));
                prop_assert_eq!(rows,resumed.rows(width));
                start=end;
            }
        }
    }
}
