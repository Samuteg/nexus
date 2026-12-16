use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub highlight: bool,
    pub tag: bool,
    pub link: Option<LinkTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    Wiki {
        target: String,
        alias: Option<String>,
    },
    Url(String),
    Image(String),
}

#[derive(Clone, Debug)]
pub struct InlineSpan {
    pub text: String,
    pub style: InlineStyle,
}

// Headings are parsed once and kept in the index for Phase 2 (document
// outline); the reader currently renders blocks directly instead.
#[allow(dead_code)]
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    pub line: usize,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct LinkRef {
    pub target: String,
    // Kept for Phase 2 (link graph and rename-refactor); unused in Phase 1.
    #[allow(dead_code)]
    pub alias: Option<String>,
    pub context: String,
    #[allow(dead_code)]
    pub line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedMeta {
    pub tags: Vec<String>,
    pub links: Vec<LinkRef>,
    pub headings: Vec<Heading>,
    pub props: Vec<(String, String)>,
    pub has_frontmatter: bool,
}

fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

fn frontmatter_bounds(content: &str) -> Option<(usize, usize)> {
    let mut lines = content.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim_end_matches(['\r', '\n']).trim() != "---" {
        return None;
    }
    let mut offset = first.len();
    for line in lines {
        let clean = line.trim_end_matches(['\r', '\n']);
        if clean.trim() == "---" {
            return Some((first.len(), offset));
        }
        offset += line.len();
    }
    None
}

pub fn parse_frontmatter(content: &str) -> (Vec<(String, String)>, usize) {
    let Some((start, end)) = frontmatter_bounds(content) else {
        return (Vec::new(), 0);
    };
    let body = &content[start..end];
    let mut props: Vec<(String, String)> = Vec::new();
    let mut current_list: Option<usize> = None;
    for line in body.lines() {
        let clean = line.trim_end_matches('\r');
        if clean.trim() == "---" {
            continue;
        }
        if clean.trim_start().starts_with("- ") && current_list.is_some() {
            if let Some(idx) = current_list {
                let item = clean.trim_start()[2..].trim().to_string();
                if !props[idx].1.is_empty() {
                    props[idx].1.push_str(", ");
                }
                props[idx].1.push_str(&item);
            }
            continue;
        }
        if let Some((key, value)) = clean.split_once(':') {
            let key = key.trim().to_string();
            if key.is_empty() {
                continue;
            }
            let value = normalize_prop_value(value);
            if value.is_empty() {
                current_list = Some(props.len());
            } else {
                current_list = None;
            }
            props.push((key, value));
        }
    }
    (props, end)
}

/// The parsed value of a `key: value` line: YAML-style `[a, b]` lists are
/// flattened into `a, b` so comparisons and edits see the same text.
fn normalize_prop_value(value: &str) -> String {
    let value = value.trim();
    if value.starts_with('[') && value.ends_with(']') {
        value[1..value.len() - 1]
            .split(',')
            .map(|v| v.trim().trim_matches('"').trim_matches('\''))
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        value.to_string()
    }
}

/// A frontmatter key must be non-empty and free of characters that would
/// break the `key: value` line structure.
pub fn is_valid_key(key: &str) -> bool {
    !key.trim().is_empty() && !key.contains([':', '\r', '\n'])
}

/// A frontmatter value must fit on a single line.
pub fn is_valid_value(value: &str) -> bool {
    !value.contains(['\r', '\n'])
}

/// Writes `props` as the note's frontmatter, editing only the lines that
/// changed: untouched property lines keep their original bytes (indentation,
/// quoting, list style) and lines the parser does not understand (comments,
/// blank lines, stray `- item` continuations) are reemitted byte-for-byte in
/// their original position. The rest of the document is spliced in
/// byte-for-byte. A note without frontmatter gains a new block at the top;
/// clearing every property removes the block. Keys are matched
/// case-insensitively and the original spelling of an edited key is kept.
pub fn replace_frontmatter(content: &str, props: &[(String, String)]) -> String {
    let newline = if content.split('\n').next().unwrap_or("").ends_with('\r') {
        "\r\n"
    } else {
        "\n"
    };
    let Some((start, end)) = frontmatter_bounds(content) else {
        if props.is_empty() {
            return content.to_string();
        }
        let mut out = String::from("---");
        out.push_str(newline);
        for (key, value) in props {
            out.push_str(key);
            out.push_str(": ");
            out.push_str(value);
            out.push_str(newline);
        }
        out.push_str("---");
        out.push_str(newline);
        out.push_str(content);
        return out;
    };

    // Everything after the closing fence, byte-for-byte.
    let tail = &content[end..];
    let fence_end = tail.find('\n').map(|i| i + 1).unwrap_or(tail.len());
    // The closing fence may end the file without a newline; keep it that way.
    let fence_terminator = tail[..fence_end]
        .trim_start_matches(' ')
        .trim_start_matches('-');
    let body = &tail[fence_end..];
    if props.is_empty() {
        return body.to_string();
    }

    // Walk the block line by line, grouping each property with its `- item`
    // continuation lines (mirroring `parse_frontmatter`) and keeping every
    // other line as an orphan chunk that is reemitted untouched.
    enum Item {
        Prop {
            key: String,
            value: String,
            lines: Vec<String>,
        },
        Orphan {
            lines: Vec<String>,
        },
    }
    let mut items: Vec<Item> = Vec::new();
    let mut orphans: Vec<String> = Vec::new();
    let mut open_list: Option<usize> = None;
    // The block text always ends with the newline before the closing fence;
    // drop it so the split does not produce a phantom empty line.
    let inner = content[start..end].strip_suffix('\n').unwrap_or("");
    for line in inner.split('\n') {
        let clean = line.trim_end_matches('\r');
        if clean.trim() == "---" {
            continue;
        }
        if clean.trim_start().starts_with("- ") {
            if let Some(i) = open_list {
                if let Some(Item::Prop { value, lines, .. }) = items.get_mut(i) {
                    if !value.is_empty() {
                        value.push_str(", ");
                    }
                    value.push_str(clean.trim_start()[2..].trim());
                    lines.push(line.to_string());
                    continue;
                }
            }
            orphans.push(line.to_string());
            continue;
        }
        if let Some((key, value)) = clean.split_once(':') {
            let key = key.trim().to_string();
            if !key.is_empty() {
                if !orphans.is_empty() {
                    items.push(Item::Orphan {
                        lines: std::mem::take(&mut orphans),
                    });
                }
                let value = normalize_prop_value(value);
                open_list = if value.is_empty() {
                    Some(items.len())
                } else {
                    None
                };
                items.push(Item::Prop {
                    key,
                    value,
                    lines: vec![line.to_string()],
                });
                continue;
            }
        }
        orphans.push(line.to_string());
    }
    if !orphans.is_empty() {
        items.push(Item::Orphan { lines: orphans });
    }

    // Match each source property to the requested one (first
    // case-insensitive match wins; later duplicates of the same key are left
    // unmatched and therefore dropped).
    let mut claimed = vec![false; props.len()];
    let assigned: Vec<Option<usize>> = items
        .iter()
        .map(|item| match item {
            Item::Prop { key, .. } => props
                .iter()
                .enumerate()
                .find(|(j, (want, _))| !claimed[*j] && want.to_lowercase() == key.to_lowercase())
                .map(|(j, _)| {
                    claimed[j] = true;
                    j
                }),
            Item::Orphan { .. } => None,
        })
        .collect();

    // Rebuild the block in source order, reusing the original line bytes
    // whenever a property is untouched.
    let mut out = String::from("---");
    out.push_str(newline);
    for (i, item) in items.iter().enumerate() {
        match item {
            Item::Orphan { lines } => {
                for line in lines {
                    out.push_str(line);
                    out.push('\n');
                }
            }
            Item::Prop { value, lines, .. } => {
                let Some(j) = assigned[i] else {
                    // Removed (or duplicate) property: its lines go with it.
                    continue;
                };
                if *value == props[j].1 {
                    for line in lines {
                        out.push_str(line);
                        out.push('\n');
                    }
                } else {
                    // Rewrite the line, keeping the original `key:` prefix.
                    let raw = &lines[0];
                    let colon = raw.find(':').map(|i| i + 1).unwrap_or(0);
                    out.push_str(&raw[..colon]);
                    out.push(' ');
                    out.push_str(&props[j].1);
                    out.push_str(newline);
                }
            }
        }
    }
    // Requested properties with no source group (new keys) are appended.
    for (j, (key, value)) in props.iter().enumerate() {
        if !claimed[j] {
            out.push_str(key);
            out.push_str(": ");
            out.push_str(value);
            out.push_str(newline);
        }
    }
    out.push_str("---");
    out.push_str(fence_terminator);
    out.push_str(body);
    out
}

/// Validates and writes one frontmatter property, returning the updated text
/// or `None` when the key or value is not allowed. An existing key is found
/// case-insensitively and replaced in place, keeping its position and the
/// original spelling of the key; any later duplicates of the key are removed.
/// A new key is appended at the end of the block. An empty value removes the
/// property instead of writing `key:` with nothing after it.
pub fn set_frontmatter_property(content: &str, key: &str, value: &str) -> Option<String> {
    if !is_valid_key(key) || !is_valid_value(value) {
        return None;
    }
    if value.is_empty() {
        return Some(remove_frontmatter_property(content, key));
    }
    let (mut props, _) = parse_frontmatter(content);
    let target = key.to_lowercase();
    match props.iter_mut().find(|(k, _)| k.to_lowercase() == target) {
        Some(slot) => slot.1 = value.to_string(),
        None => props.push((key.to_string(), value.to_string())),
    }
    // Later duplicates of an edited key are dropped: the first occurrence,
    // now updated, is the one that survives.
    let mut seen: Vec<String> = Vec::new();
    props.retain(|(k, _)| {
        let lower = k.to_lowercase();
        if seen.contains(&lower) {
            false
        } else {
            seen.push(lower);
            true
        }
    });
    Some(replace_frontmatter(content, &props))
}

/// Removes every occurrence of `key` (case-insensitive) from the frontmatter
/// and returns the updated text; a key that is not present leaves the text
/// unchanged. Removing the last property removes the whole block.
pub fn remove_frontmatter_property(content: &str, key: &str) -> String {
    let (props, _) = parse_frontmatter(content);
    let target = key.to_lowercase();
    let kept: Vec<(String, String)> = props
        .iter()
        .filter(|(k, _)| k.to_lowercase() != target)
        .cloned()
        .collect();
    if kept.len() == props.len() {
        return content.to_string();
    }
    replace_frontmatter(content, &kept)
}

pub fn parse_meta(content: &str) -> ParsedMeta {
    let (props, frontmatter_end) = parse_frontmatter(content);
    let mut meta = ParsedMeta {
        props,
        has_frontmatter: frontmatter_end > 0,
        ..Default::default()
    };

    // YAML tags.
    for (key, value) in &meta.props {
        if key.eq_ignore_ascii_case("tags") || key.eq_ignore_ascii_case("tag") {
            for tag in value.split([',', ' ']) {
                let t = tag.trim().trim_start_matches('#');
                if !t.is_empty() && !meta.tags.iter().any(|x| x == t) {
                    meta.tags.push(t.to_string());
                }
            }
        }
    }

    let mut in_code = false;
    let mut fence = String::new();
    for (idx, raw) in content.split('\n').enumerate() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim_start();
        if idx == 0 && trimmed == "---" && meta.has_frontmatter {
            in_code = true;
            fence = "__frontmatter__".to_string();
            continue;
        }
        if in_code {
            if fence == "__frontmatter__" {
                if trimmed == "---" {
                    in_code = false;
                }
                continue;
            }
            if trimmed.starts_with(&fence) {
                in_code = false;
            }
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = true;
            fence = trimmed.chars().take(3).collect();
            continue;
        }

        if let Some((level, text)) = heading_of(line) {
            meta.headings.push(Heading {
                level,
                text,
                line: idx,
            });
        }

        // Wiki links.
        let mut search = line;
        let mut base = 0usize;
        while let Some(start) = search.find("[[") {
            let abs_start = base + start;
            let rest = &line[abs_start + 2..];
            if let Some(end) = rest.find("]]") {
                let inner = &rest[..end];
                let (target, alias) = match inner.split_once('|') {
                    Some((a, b)) => (a.trim(), Some(b.trim().to_string())),
                    None => (inner.trim(), None),
                };
                if !target.is_empty() {
                    meta.links.push(LinkRef {
                        target: target.to_string(),
                        alias,
                        context: line.trim().chars().take(180).collect(),
                        line: idx,
                    });
                }
                base = abs_start + 2 + end + 2;
                search = &line[base..];
            } else {
                break;
            }
        }

        // Inline tags outside code spans.
        let mut prev: Option<char> = None;
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        let mut in_inline_code = false;
        while i < chars.len() {
            let c = chars[i];
            if c == '`' {
                in_inline_code = !in_inline_code;
                i += 1;
                prev = Some(c);
                continue;
            }
            if !in_inline_code
                && c == '#'
                && (prev.is_none()
                    || prev
                        .map(|p| p.is_whitespace() || "([{".contains(p))
                        .unwrap_or(false))
            {
                let mut tag = String::new();
                let mut j = i + 1;
                while j < chars.len() && is_tag_char(chars[j]) {
                    tag.push(chars[j]);
                    j += 1;
                }
                if !tag.is_empty()
                    && tag.chars().any(|c| c.is_alphabetic())
                    && !meta.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag))
                {
                    meta.tags.push(tag);
                }
                i = j;
                prev = chars.get(i.saturating_sub(1)).copied();
                continue;
            }
            prev = Some(c);
            i += 1;
        }
    }
    meta
}

pub fn heading_of(line: &str) -> Option<(u8, String)> {
    let trimmed = line.trim_start();
    let level = trimmed.chars().take_while(|c| *c == '#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let rest = &trimmed[level..];
    if !rest.starts_with(' ') && !rest.is_empty() {
        return None;
    }
    let text = rest.trim().trim_end_matches('#').trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some((level as u8, text))
    }
}

pub fn word_count(content: &str) -> usize {
    content
        .split_whitespace()
        .filter(|w| w.chars().any(|c| c.is_alphanumeric()))
        .count()
}

pub fn char_count(content: &str) -> usize {
    content.chars().count()
}

/// Checkbox rule shared by the storage indexer, `toggle_task` and the task
/// metadata parser: `trimmed` is a line already stripped of its indent.
/// Returns `(done, body)` with `body` being everything after the marker and
/// its separating space, so the rest of the line is preserved byte for byte.
pub fn task_line_body(trimmed: &str) -> Option<(bool, &str)> {
    trimmed
        .strip_prefix("- [ ] ")
        .map(|r| (false, r))
        .or_else(|| trimmed.strip_prefix("* [ ] ").map(|r| (false, r)))
        .or_else(|| trimmed.strip_prefix("- [x] ").map(|r| (true, r)))
        .or_else(|| trimmed.strip_prefix("- [X] ").map(|r| (true, r)))
        .or_else(|| trimmed.strip_prefix("* [x] ").map(|r| (true, r)))
        .or_else(|| trimmed.strip_prefix("* [X] ").map(|r| (true, r)))
}

/// Metadata parsed from a task line, after the checkbox marker. Inline syntax,
/// each token separated by whitespace; text stays plain and readable, so the
/// body keeps working in any other markdown client.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskMeta {
    /// Task text with the consumed metadata tokens removed and whitespace
    /// collapsed. A line without metadata keeps its body exactly as written
    /// (only trimmed), matching what the indexer stored before this existed.
    pub text: String,
    /// `!p1` (alta), `!p2` (média), `!p3` (baixa); case-insensitive on the
    /// letter. Other `!pN` tokens (`!p0`, `!p4`, `!px`) are not metadata and
    /// stay in the text.
    pub priority: Option<u8>,
    /// `@YYYY-MM-DD` with a valid calendar date (leap years included). An
    /// invalid date is not metadata: it stays in the text.
    pub due: Option<String>,
    /// First `#projeto/<nome>` token on the line; later ones remain plain
    /// text. The name keeps its original case for display.
    pub project: Option<String>,
}

/// Valid calendar date for `@YYYY-MM-DD`, including leap days: `2024-02-29`
/// is valid, `2025-02-29` and `2026-02-30` are not.
fn is_valid_date(token: &str) -> bool {
    let bytes = token.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        token[0..4].parse::<i32>(),
        token[5..7].parse::<u32>(),
        token[8..10].parse::<u32>(),
    ) else {
        return false;
    };
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    day <= days[(month - 1) as usize]
}

/// Single parser for task metadata, shared by the storage indexer and the
/// Tasks sidebar. `body` is the text after the checkbox marker.
pub fn parse_task_metadata(body: &str) -> TaskMeta {
    let mut meta = TaskMeta::default();
    let mut consumed = false;
    let mut kept: Vec<&str> = Vec::new();
    for token in body.split_whitespace() {
        // The first valid token of each type wins; duplicates and invalid
        // tokens are not metadata and remain in the display text.
        if meta.priority.is_none() {
            let bytes = token.as_bytes();
            if bytes.len() == 3
                && bytes[0] == b'!'
                && (bytes[1] == b'p' || bytes[1] == b'P')
                && matches!(bytes[2], b'1'..=b'3')
            {
                meta.priority = Some(bytes[2] - b'0');
                consumed = true;
                continue;
            }
        }
        if meta.due.is_none()
            && token.starts_with('@')
            && token.len() == 11
            && is_valid_date(&token[1..])
        {
            meta.due = Some(token[1..].to_string());
            consumed = true;
            continue;
        }
        if meta.project.is_none() {
            if let Some(name) = token.strip_prefix("#projeto/") {
                if !name.is_empty() {
                    meta.project = Some(name.to_string());
                    consumed = true;
                    continue;
                }
            }
        }
        kept.push(token);
    }
    meta.text = if consumed {
        kept.join(" ")
    } else {
        body.trim().to_string()
    };
    meta
}

/// Expand note-template placeholders. Every occurrence of `{{date}}` becomes
/// the local date key, `{{title}}` the requested note name and `{{now}}` the
/// local date-time label. Unknown placeholders stay untouched, so a template
/// without any of the three is returned unchanged.
pub fn expand_template(content: &str, title: &str, date_key: &str, now_label: &str) -> String {
    content
        .replace("{{date}}", date_key)
        .replace("{{title}}", title)
        .replace("{{now}}", now_label)
}

pub fn toggle_task(content: &str, line_index: usize) -> Option<(Range<usize>, String)> {
    let mut offset = 0usize;
    for (idx, raw) in content.split_inclusive('\n').enumerate() {
        let start = offset;
        let end = offset + raw.len();
        if idx == line_index {
            let line = raw.trim_end_matches(['\r', '\n']);
            let trimmed = line.trim_start();
            let indent = line.len() - trimmed.len();
            let (checked, body) = task_line_body(trimmed)?;
            let marker = if checked { "[ ]" } else { "[x]" };
            let bullet = if trimmed.starts_with('*') { "*" } else { "-" };
            // Keep the original line ending (CRLF, LF, or none at EOF).
            let ending = &raw[line.len()..];
            let new_line = format!(
                "{}{} {} {}{}",
                " ".repeat(indent),
                bullet,
                marker,
                body,
                ending
            );
            return Some((start..end, new_line));
        }
        offset = end;
    }
    None
}

pub fn excerpt_around(content: &str, needle: &str, radius: usize) -> String {
    if needle.is_empty() {
        return String::new();
    }
    let lower = content.to_lowercase();
    let Some(pos) = lower.find(&needle.to_lowercase()) else {
        return String::new();
    };
    let mut start = pos.saturating_sub(radius);
    while start > 0 && !content.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (pos + needle.len() + radius).min(content.len());
    while end < content.len() && !content.is_char_boundary(end) {
        end += 1;
    }
    let snippet = content[start..end]
        .replace(['\n', '\r', '#', '[', ']', '*', '`', '>', '|'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        snippet,
        if end < content.len() { "…" } else { "" }
    )
}

pub fn parse_inline(text: &str) -> Vec<InlineSpan> {
    let mut out = Vec::new();
    parse_inner(text, &InlineStyle::default(), &mut out, 0);
    out
}

/// Parse inline markdown specifically for task items (checkboxes at start of line)
pub fn parse_task_inline(text: &str) -> Vec<InlineSpan> {
    let mut out = Vec::new();
    // Check if line starts with a task marker
    let trimmed = text.trim_start();
    if trimmed.starts_with("- [ ] ")
        || trimmed.starts_with("- [x] ")
        || trimmed.starts_with("- [X] ")
        || trimmed.starts_with("* [ ] ")
        || trimmed.starts_with("* [x] ")
        || trimmed.starts_with("* [X] ")
    {
        // Add a special "task" style for the checkbox
        let style = InlineStyle {
            tag: true, // reuse tag field for task marker
            ..Default::default()
        };
        let marker_end = if trimmed.starts_with('*') {
            "* [ ] ".len()
        } else {
            "- [ ] ".len()
        };
        push_span(&mut out, &trimmed[..marker_end], &style);
        parse_inner(&trimmed[marker_end..], &InlineStyle::default(), &mut out, 0);
    } else {
        parse_inner(text, &InlineStyle::default(), &mut out, 0);
    }
    out
}

fn push_span(out: &mut Vec<InlineSpan>, text: &str, style: &InlineStyle) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if &last.style == style {
            last.text.push_str(text);
            return;
        }
    }
    out.push(InlineSpan {
        text: text.to_string(),
        style: style.clone(),
    });
}

/// True when the marker at `i` is not preceded by an alphanumeric character —
/// the only position where CommonMark lets `_` open emphasis.
fn at_word_start(text: &str, i: usize) -> bool {
    text[..i]
        .chars()
        .next_back()
        .map(|c| !c.is_alphanumeric())
        .unwrap_or(true)
}

/// Offset (relative to `from`) of the next `_` that may close emphasis: one not
/// followed by an alphanumeric character.
fn find_underscore_close(text: &str, from: usize) -> Option<usize> {
    let mut offset = 0;
    while let Some(found) = text[from + offset..].find('_') {
        let at = from + offset + found;
        let closes = text[at + 1..]
            .chars()
            .next()
            .map(|c| !c.is_alphanumeric())
            .unwrap_or(true);
        if closes {
            return Some(at - from);
        }
        offset = found + 1;
    }
    None
}

fn parse_inner(text: &str, style: &InlineStyle, out: &mut Vec<InlineSpan>, depth: u8) {
    if depth > 6 || text.is_empty() {
        push_span(out, text, style);
        return;
    }
    let mut i = 0usize;
    let mut plain_start = 0usize;
    let bytes = text.as_bytes();
    let len = text.len();

    while i < len {
        let rest = &text[i..];
        let mut matched = false;

        // Inline code: no nested syntax.
        if rest.starts_with('`') {
            if let Some(end) = text[i + 1..].find('`') {
                if i > plain_start {
                    push_span(out, &text[plain_start..i], style);
                }
                let mut s = style.clone();
                s.code = true;
                push_span(out, &text[i + 1..i + 1 + end], &s);
                i = i + 1 + end + 1;
                plain_start = i;
                matched = true;
            }
        }

        if !matched && (rest.starts_with("**") || rest.starts_with("__")) {
            let marker = &rest[..2];
            let underscore = marker == "__";
            let can_open = !underscore || at_word_start(text, i);
            let close = if underscore {
                find_underscore_close(text, i + 2)
            } else {
                text[i + 2..].find(marker)
            };
            if can_open {
                if let Some(end) = close {
                    if end > 0 {
                        if i > plain_start {
                            push_span(out, &text[plain_start..i], style);
                        }
                        let mut s = style.clone();
                        s.bold = true;
                        parse_inner(&text[i + 2..i + 2 + end], &s, out, depth + 1);
                        i = i + 2 + end + 2;
                        plain_start = i;
                        matched = true;
                    }
                }
            }
        }

        if !matched && rest.starts_with("~~") {
            if let Some(end) = text[i + 2..].find("~~") {
                if end > 0 {
                    if i > plain_start {
                        push_span(out, &text[plain_start..i], style);
                    }
                    let mut s = style.clone();
                    s.strike = true;
                    parse_inner(&text[i + 2..i + 2 + end], &s, out, depth + 1);
                    i = i + 2 + end + 2;
                    plain_start = i;
                    matched = true;
                }
            }
        }

        if !matched && rest.starts_with("==") {
            if let Some(end) = text[i + 2..].find("==") {
                if end > 0 {
                    if i > plain_start {
                        push_span(out, &text[plain_start..i], style);
                    }
                    let mut s = style.clone();
                    s.highlight = true;
                    parse_inner(&text[i + 2..i + 2 + end], &s, out, depth + 1);
                    i = i + 2 + end + 2;
                    plain_start = i;
                    matched = true;
                }
            }
        }

        if !matched && (rest.starts_with('*') || rest.starts_with('_')) {
            let underscore = rest.starts_with('_');
            // CommonMark: `_` cannot open or close emphasis inside a word, so
            // `snake_case_name` stays literal while `*a*b*c*` still italicises.
            if !underscore || at_word_start(text, i) {
                let close = if underscore {
                    find_underscore_close(text, i + 1)
                } else {
                    text[i + 1..].find('*')
                };
                if let Some(end) = close {
                    if end > 0 {
                        if i > plain_start {
                            push_span(out, &text[plain_start..i], style);
                        }
                        let mut s = style.clone();
                        s.italic = true;
                        parse_inner(&text[i + 1..i + 1 + end], &s, out, depth + 1);
                        i = i + 1 + end + 1;
                        plain_start = i;
                        matched = true;
                    }
                }
            }
        }

        if !matched && rest.starts_with("[[") {
            if let Some(end) = rest.find("]]") {
                if i > plain_start {
                    push_span(out, &text[plain_start..i], style);
                }
                let inner = &rest[2..end];
                let (target, alias) = match inner.split_once('|') {
                    Some((a, b)) => (a.trim().to_string(), Some(b.trim().to_string())),
                    None => (inner.trim().to_string(), None),
                };
                let mut s = style.clone();
                s.link = Some(LinkTarget::Wiki { target, alias });
                push_span(out, inner_for_display(inner), &s);
                i += end + 2;
                plain_start = i;
                matched = true;
            }
        }

        if !matched && rest.starts_with("![") {
            if let Some(close) = rest.find("](") {
                if let Some(end) = rest[close + 2..].find(')') {
                    if i > plain_start {
                        push_span(out, &text[plain_start..i], style);
                    }
                    let alt = &rest[2..close];
                    let url = &rest[close + 2..close + 2 + end];
                    let mut s = style.clone();
                    s.link = Some(LinkTarget::Image(url.to_string()));
                    push_span(out, alt, &s);
                    i += close + 2 + end + 1;
                    plain_start = i;
                    matched = true;
                }
            }
        }

        if !matched && rest.starts_with('[') {
            if let Some(close) = rest.find("](") {
                if let Some(end) = rest[close + 2..].find(')') {
                    if i > plain_start {
                        push_span(out, &text[plain_start..i], style);
                    }
                    let label = &rest[1..close];
                    let url = &rest[close + 2..close + 2 + end];
                    let mut s = style.clone();
                    s.link = Some(LinkTarget::Url(url.to_string()));
                    push_span(out, label, &s);
                    i += close + 2 + end + 1;
                    plain_start = i;
                    matched = true;
                }
            }
        }

        if !matched && rest.starts_with('#') {
            let prev = if i == 0 {
                None
            } else {
                text[..i].chars().next_back()
            };
            let boundary = prev
                .map(|c| c.is_whitespace() || "([{".contains(c))
                .unwrap_or(true);
            if boundary {
                let mut end = i + 1;
                for (off, c) in text[i + 1..].char_indices() {
                    if is_tag_char(c) {
                        end = i + 1 + off + c.len_utf8();
                    } else {
                        break;
                    }
                }
                let tag = &text[i + 1..end];
                if !tag.is_empty() && tag.chars().any(|c| c.is_alphabetic()) {
                    if i > plain_start {
                        push_span(out, &text[plain_start..i], style);
                    }
                    let mut s = style.clone();
                    s.tag = true;
                    push_span(out, tag, &s);
                    i = end;
                    plain_start = i;
                    matched = true;
                }
            }
        }

        if matched {
            continue;
        }
        // Advance one full character.
        i += 1;
        while i < len && !text.is_char_boundary(i) {
            i += 1;
        }
        let _ = bytes;
    }
    if plain_start < len {
        push_span(out, &text[plain_start..], style);
    }
}

fn inner_for_display(inner: &str) -> &str {
    match inner.split_once('|') {
        Some((_, alias)) => alias.trim(),
        None => inner.trim(),
    }
}

// ---------------------------------------------------------- editor highlights

/// A visual style for a range of the *raw* Markdown source (editor only).
///
/// These ranges are deliberately byte based: `TextEdit`'s layouter builds an
/// epaint `LayoutJob`, whose sections are byte ranges into the original text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightKind {
    Plain,
    Heading,
    Bold,
    Italic,
    Code,
    WikiLink,
    Link,
    Tag,
    Task,
    Quote,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighlightSpan {
    pub kind: HighlightKind,
    pub byte_range: Range<usize>,
}

fn paint_highlight(
    kinds: &mut [HighlightKind],
    byte_to_char: &[usize],
    start: usize,
    end: usize,
    kind: HighlightKind,
) {
    if start >= end || end > byte_to_char.len() - 1 {
        return;
    }
    let from = byte_to_char[start];
    let to = byte_to_char[end];
    for slot in kinds[from..to].iter_mut() {
        *slot = kind;
    }
}

/// Length and position of the `[ ]` / `[x]` checkbox in a task list line.
fn task_checkbox(rest: &str) -> Option<(usize, usize)> {
    let indent = rest.len() - rest.trim_start().len();
    let body = rest.trim_start();
    let after_bullet = body
        .strip_prefix("- ")
        .or_else(|| body.strip_prefix("* "))?;
    let marker = after_bullet.get(..3)?;
    if !matches!(marker, "[ ]" | "[x]" | "[X]") || !after_bullet[3..].starts_with(' ') {
        return None;
    }
    Some((indent + 2, 3))
}

/// Paint inline emphasis, links, code spans and tags inside one source line.
fn scan_highlight_inline(line: &str, base: usize, kinds: &mut [HighlightKind], map: &[usize]) {
    let mut i = 0usize;
    while i < line.len() {
        let rest = &line[i..];

        // Inline code wins over everything else: no nested syntax inside it.
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                let total = end + 2;
                paint_highlight(kinds, map, base + i, base + i + total, HighlightKind::Code);
                i += total;
                continue;
            }
        }

        if let Some(after) = rest.strip_prefix("[[") {
            if let Some(end) = after.find("]]") {
                let total = end + 4;
                paint_highlight(
                    kinds,
                    map,
                    base + i,
                    base + i + total,
                    HighlightKind::WikiLink,
                );
                i += total;
                continue;
            }
        }

        let link_start = if rest.starts_with("![") { 2 } else { 1 };
        if rest.starts_with('[') {
            if let Some(close) = rest.find("](") {
                if close >= link_start {
                    if let Some(end) = rest[close + 2..].find(')') {
                        let total = close + 2 + end + 1;
                        paint_highlight(
                            kinds,
                            map,
                            base + i,
                            base + i + total,
                            HighlightKind::Link,
                        );
                        i += total;
                        continue;
                    }
                }
            }
        }

        let bold_marker = if rest.starts_with("**") {
            Some("**")
        } else if rest.starts_with("__") {
            Some("__")
        } else {
            None
        };
        if let Some(marker) = bold_marker {
            let underscore = marker == "__";
            let can_open = !underscore || at_word_start(line, i);
            let close = if underscore {
                find_underscore_close(line, i + 2).map(|rel| i + 2 + rel)
            } else {
                line[i + 2..].find(marker).map(|rel| i + 2 + rel)
            };
            if can_open {
                if let Some(close) = close {
                    if close > i + 2 {
                        let total = close + 2 - i;
                        paint_highlight(
                            kinds,
                            map,
                            base + i,
                            base + i + total,
                            HighlightKind::Bold,
                        );
                        i += total;
                        continue;
                    }
                }
            }
        }

        let italic_marker = if rest.starts_with('*') {
            Some('*')
        } else if rest.starts_with('_') {
            Some('_')
        } else {
            None
        };
        if let Some(marker) = italic_marker {
            let underscore = marker == '_';
            let can_open = !underscore || at_word_start(line, i);
            let close = if underscore {
                find_underscore_close(line, i + 1).map(|rel| i + 1 + rel)
            } else {
                line[i + 1..].find(marker).map(|rel| i + 1 + rel)
            };
            if can_open {
                if let Some(close) = close {
                    if close > i + 1 {
                        let total = close + 1 - i;
                        paint_highlight(
                            kinds,
                            map,
                            base + i,
                            base + i + total,
                            HighlightKind::Italic,
                        );
                        i += total;
                        continue;
                    }
                }
            }
        }

        if rest.starts_with('#') {
            let prev = if i == 0 {
                None
            } else {
                line[..i].chars().next_back()
            };
            let boundary = prev
                .map(|c| c.is_whitespace() || "([{".contains(c))
                .unwrap_or(true);
            if boundary {
                let mut end = i + 1;
                for (off, ch) in line[i + 1..].char_indices() {
                    if is_tag_char(ch) {
                        end = i + 1 + off + ch.len_utf8();
                    } else {
                        break;
                    }
                }
                let tag = &line[i + 1..end];
                if tag.chars().any(|c| c.is_alphabetic()) {
                    paint_highlight(kinds, map, base + i, base + end, HighlightKind::Tag);
                    i = end;
                    continue;
                }
            }
        }

        i += line[i..].chars().next().map(char::len_utf8).unwrap_or(1);
    }
}

/// Non-overlapping style ranges covering the whole raw Markdown text.
///
/// Ordering is stable and contiguous, and every range starts/ends on a UTF-8
/// boundary, so the ranges can be fed directly to a `LayoutJob` without ever
/// shifting character offsets used by the editor caret.
pub fn highlight_ranges(text: &str) -> Vec<HighlightSpan> {
    let char_count = text.chars().count();
    if char_count == 0 {
        return Vec::new();
    }

    // Map every byte offset onto the character it belongs to. This keeps the
    // scanner O(n) even with accented text (no repeated `chars().count()`).
    let mut byte_to_char = vec![0usize; text.len() + 1];
    for (char_idx, (byte_idx, ch)) in text.char_indices().enumerate() {
        for slot in byte_to_char.iter_mut().skip(byte_idx).take(ch.len_utf8()) {
            *slot = char_idx;
        }
        byte_to_char[byte_idx + ch.len_utf8()] = char_idx + 1;
    }
    byte_to_char[text.len()] = char_count;

    let mut kinds = vec![HighlightKind::Plain; char_count];
    let mut offset = 0usize;
    let mut fence: Option<String> = None;

    for raw in text.split_inclusive('\n') {
        let line_end = offset + raw.len();
        let line = raw.trim_end_matches(['\r', '\n']);
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim_start();

        if let Some(marker) = fence.clone() {
            paint_highlight(
                &mut kinds,
                &byte_to_char,
                offset,
                line_end,
                HighlightKind::Code,
            );
            if trimmed.starts_with(&marker) {
                fence = None;
            }
            offset = line_end;
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = Some(trimmed.chars().take(3).collect());
            paint_highlight(
                &mut kinds,
                &byte_to_char,
                offset,
                line_end,
                HighlightKind::Code,
            );
            offset = line_end;
            continue;
        }

        if heading_of(line).is_some() {
            // A heading marker is only meaningful at the start of the line;
            // colour the whole line and skip inline `#` tag detection on it.
            paint_highlight(
                &mut kinds,
                &byte_to_char,
                offset + indent,
                offset + line.len(),
                HighlightKind::Heading,
            );
            offset = line_end;
            continue;
        }

        let mut from = indent;
        if trimmed.starts_with('>') {
            let markers = trimmed.chars().take_while(|c| *c == '>').count();
            let mut marker_bytes = markers; // `>` is one byte
            if trimmed[markers..].starts_with(' ') {
                marker_bytes += 1;
            }
            paint_highlight(
                &mut kinds,
                &byte_to_char,
                offset + from,
                offset + from + marker_bytes,
                HighlightKind::Quote,
            );
            from += marker_bytes;
        }
        if let Some((checkbox, len)) = task_checkbox(&line[from..]) {
            paint_highlight(
                &mut kinds,
                &byte_to_char,
                offset + from + checkbox,
                offset + from + checkbox + len,
                HighlightKind::Task,
            );
            from += checkbox + len + 1; // also skip the trailing space
        }
        scan_highlight_inline(
            &line[from.min(line.len())..],
            offset + from.min(line.len()),
            &mut kinds,
            &byte_to_char,
        );
        offset = line_end;
    }

    // Coalesce adjacent characters with the same style into byte ranges.
    let mut char_bytes: Vec<usize> = text.char_indices().map(|(byte, _)| byte).collect();
    char_bytes.push(text.len());
    let mut spans = Vec::new();
    let mut start = 0usize;
    while start < char_count {
        let kind = kinds[start];
        let mut end = start + 1;
        while end < char_count && kinds[end] == kind {
            end += 1;
        }
        spans.push(HighlightSpan {
            kind,
            byte_range: char_bytes[start]..char_bytes[end],
        });
        start = end;
    }
    spans
}

// ------------------------------------------------------------------ blocks

/// A rendered Markdown block, produced by a pure parser so tests can cover it.
#[derive(Clone, Debug, PartialEq)]
pub enum MdBlock {
    Frontmatter(Vec<(String, String)>),
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(Vec<String>),
    Code {
        lang: String,
        lines: Vec<String>,
    },
    Quote {
        depth: usize,
        lines: Vec<String>,
    },
    Bullet {
        indent: usize,
        text: String,
        task: Option<bool>,
    },
    Ordered {
        indent: usize,
        marker: String,
        text: String,
    },
    Table {
        header: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Image {
        alt: String,
        target: String,
    },
    Rule,
    Blank,
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn table_cells(line: &str) -> Option<Vec<String>> {
    let trimmed = line.trim();
    if trimmed.len() < 2 || !trimmed.starts_with('|') {
        return None;
    }
    let body = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let body = body.strip_suffix('|').unwrap_or(body);
    let cells: Vec<String> = body.split('|').map(|c| c.trim().to_string()).collect();
    if cells.is_empty() {
        None
    } else {
        Some(cells)
    }
}

fn is_table_separator(cells: &[String]) -> bool {
    !cells.is_empty()
        && cells
            .iter()
            .all(|c| c.replace([':', '-'], "").trim().is_empty())
}

/// Column alignment declared by a table's separator row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableAlignment {
    #[default]
    None,
    Left,
    Center,
    Right,
}

/// Reads `:---`, `:---:`, `---:` and `---` from a separator row.
pub fn parse_table_alignment(separator_line: &str) -> Vec<TableAlignment> {
    table_cells(separator_line.trim_end_matches('\r').trim())
        .map(|cells| {
            cells
                .iter()
                .map(|cell| {
                    let cell = cell.trim();
                    match (cell.starts_with(':'), cell.ends_with(':')) {
                        (true, true) => TableAlignment::Center,
                        (true, false) => TableAlignment::Left,
                        (false, true) => TableAlignment::Right,
                        (false, false) => TableAlignment::None,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Alignment for every table block, indexed by block index (empty elsewhere).
///
/// The table separator is consumed while parsing blocks, so it is recovered
/// here from the source line immediately after each table's header.
pub fn table_alignments(content: &str, blocks: &[(usize, MdBlock)]) -> Vec<Vec<TableAlignment>> {
    let lines: Vec<&str> = content.split('\n').collect();
    blocks
        .iter()
        .map(|(line_no, block)| {
            if matches!(block, MdBlock::Table { .. }) {
                lines
                    .get(line_no + 1)
                    .map(|line| parse_table_alignment(line))
                    .unwrap_or_default()
            } else {
                Vec::new()
            }
        })
        .collect()
}

/// Joins the source lines of a paragraph for the reader.
///
/// CommonMark hard breaks (two trailing spaces or a trailing backslash) become
/// a real newline; ordinary line breaks become a single space.
pub fn join_paragraph_lines(lines: &[String]) -> String {
    let mut out = String::new();
    let mut previous_hard = false;
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            out.push(if previous_hard { '\n' } else { ' ' });
        }
        let (body, hard) = hard_break_body(line);
        out.push_str(body);
        previous_hard = hard;
    }
    out
}

fn hard_break_body(line: &str) -> (&str, bool) {
    if line.ends_with("  ") {
        return (line.trim_end(), true);
    }
    let trimmed = line.trim_end();
    // A literal `\\` is not a hard break; an odd number of backslashes is.
    let backslashes = trimmed.bytes().rev().take_while(|b| *b == b'\\').count();
    if backslashes % 2 == 1 {
        (&trimmed[..trimmed.len() - 1], true)
    } else {
        (trimmed, false)
    }
}

/// Exact source text of a code block, for the reader's "Copiar" action.
pub fn code_block_text(lines: &[String]) -> String {
    lines.join("\n")
}

/// Splits note text into renderable blocks with their source line numbers.
/// `frontmatter_end` is the byte offset where the YAML block ends (0 when none).
pub fn parse_blocks(content: &str, frontmatter_end: usize) -> Vec<(usize, MdBlock)> {
    let mut blocks: Vec<(usize, MdBlock)> = Vec::new();
    let (props, offset, body) = if frontmatter_end > 0 && content.starts_with("---") {
        let (props, _) = parse_frontmatter(content);
        // `frontmatter_end` aponta para o início da cerca de fechamento. O corpo
        // começa nessa linha e a primeira linha útil vem logo depois dela.
        let frontmatter_content = content.get(..frontmatter_end).unwrap_or("");
        let line_offset = frontmatter_content.matches('\n').count() + 1;
        let body = content.get(frontmatter_end..).unwrap_or("");
        // Skip the closing fence line itself (it starts the body slice).
        let starts_with_fence = body.starts_with("---\n")
            || body.starts_with("---\r\n")
            || body.trim_end_matches('\r').trim() == "---";
        let body = if starts_with_fence {
            &body[body.find('\n').map(|i| i + 1).unwrap_or(body.len())..]
        } else {
            body
        };
        (props, line_offset, body)
    } else {
        (Vec::new(), 0, content)
    };
    if !props.is_empty() {
        blocks.push((0, MdBlock::Frontmatter(props)));
    }
    let mut line = offset;

    let lines: Vec<&str> = body.split('\n').collect();
    let mut i = 0usize;
    while i < lines.len() {
        let raw = lines[i];
        let line_no = line;
        line += 1;
        let raw_trimmed = raw.trim_end_matches('\r');
        let trimmed = raw_trimmed.trim();

        if trimmed.is_empty() {
            blocks.push((line_no, MdBlock::Blank));
            i += 1;
            continue;
        }

        // Fenced code.
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = trimmed.chars().take(3).collect::<String>();
            let lang = trimmed[3..].trim().to_string();
            let mut code_lines = Vec::new();
            i += 1;
            while i < lines.len() {
                let inner = lines[i].trim_end_matches('\r');
                line += 1;
                if inner.trim().starts_with(&marker) {
                    i += 1;
                    break;
                }
                code_lines.push(inner.to_string());
                i += 1;
            }
            blocks.push((
                line_no,
                MdBlock::Code {
                    lang,
                    lines: code_lines,
                },
            ));
            continue;
        }

        if let Some((level, text)) = heading_of(raw_trimmed) {
            blocks.push((line_no, MdBlock::Heading { level, text }));
            i += 1;
            continue;
        }

        // Horizontal rule.
        let dashed = trimmed.chars().all(|c| matches!(c, '-' | '_' | '*' | ' '));
        if (trimmed.starts_with("---") || trimmed.starts_with("***") || trimmed.starts_with("___"))
            && dashed
        {
            blocks.push((line_no, MdBlock::Rule));
            i += 1;
            continue;
        }

        // Standalone image.
        if trimmed.starts_with("![") {
            if let Some(close) = trimmed.find("](") {
                if let Some(end) = trimmed[close + 2..].find(')') {
                    blocks.push((
                        line_no,
                        MdBlock::Image {
                            alt: trimmed[2..close].to_string(),
                            target: trimmed[close + 2..close + 2 + end].to_string(),
                        },
                    ));
                    i += 1;
                    continue;
                }
            }
        }

        // Tables.
        if let Some(cells) = table_cells(raw_trimmed) {
            if let Some(next) = lines.get(i + 1) {
                if let Some(sep) = table_cells(next.trim_end_matches('\r').trim()) {
                    if is_table_separator(&sep) {
                        let header = cells;
                        let mut rows: Vec<Vec<String>> = Vec::new();
                        i += 2;
                        line += 1;
                        while i < lines.len() {
                            let row_line = lines[i].trim_end_matches('\r');
                            match table_cells(row_line) {
                                Some(row) => {
                                    rows.push(row);
                                    i += 1;
                                    // Só a linha consumida como linha da tabela
                                    // avança `line`; a linha que encerra a tabela
                                    // fica para o próximo bloco com o número físico
                                    // correto.
                                    line += 1;
                                }
                                None => break,
                            }
                        }
                        blocks.push((line_no, MdBlock::Table { header, rows }));
                        continue;
                    }
                }
            }
        }

        // Quotes.
        if trimmed.starts_with('>') {
            let depth = trimmed.chars().take_while(|c| *c == '>').count();
            let quote_body = trimmed[depth..].trim_start_matches(' ').to_string();
            match blocks.last_mut() {
                Some((
                    _,
                    MdBlock::Quote {
                        depth: d,
                        lines: ls,
                    },
                )) if *d <= depth => {
                    ls.push(quote_body);
                }
                _ => blocks.push((
                    line_no,
                    MdBlock::Quote {
                        depth,
                        lines: vec![quote_body],
                    },
                )),
            }
            i += 1;
            continue;
        }

        // List items (tasks, bullets, ordered).
        let indent = indent_of(raw_trimmed) / 2;
        let item = trimmed;
        if let Some(rest) = item.strip_prefix("- [ ] ") {
            blocks.push((
                line_no,
                MdBlock::Bullet {
                    indent,
                    text: rest.to_string(),
                    task: Some(false),
                },
            ));
            i += 1;
            continue;
        }
        if let Some(rest) = item
            .strip_prefix("- [x] ")
            .or_else(|| item.strip_prefix("- [X] "))
            .or_else(|| item.strip_prefix("* [x] "))
            .or_else(|| item.strip_prefix("* [X] "))
        {
            blocks.push((
                line_no,
                MdBlock::Bullet {
                    indent,
                    text: rest.to_string(),
                    task: Some(true),
                },
            ));
            i += 1;
            continue;
        }
        if let Some(rest) = item.strip_prefix("* [ ] ") {
            blocks.push((
                line_no,
                MdBlock::Bullet {
                    indent,
                    text: rest.to_string(),
                    task: Some(false),
                },
            ));
            i += 1;
            continue;
        }
        if item.starts_with("- ") || item.starts_with("* ") {
            blocks.push((
                line_no,
                MdBlock::Bullet {
                    indent,
                    text: item[2..].to_string(),
                    task: None,
                },
            ));
            i += 1;
            continue;
        }
        if let Some(sep) = item.find(". ") {
            let before = &item[..sep];
            if !before.is_empty() && before.chars().all(|c| c.is_ascii_digit()) && before.len() <= 4
            {
                blocks.push((
                    line_no,
                    MdBlock::Ordered {
                        indent,
                        marker: before.to_string(),
                        text: item[sep + 2..].to_string(),
                    },
                ));
                i += 1;
                continue;
            }
        }

        // Paragraph: gather consecutive plain lines. Keep trailing spaces and
        // backslashes: they carry hard-break information for the reader.
        let mut para = vec![raw_trimmed.trim_start().to_string()];
        i += 1;
        while i < lines.len() {
            let nxt = lines[i].trim_end_matches('\r');
            let t = nxt.trim_start();
            if t.is_empty()
                || heading_of(nxt).is_some()
                || t.starts_with("```")
                || t.starts_with("~~~")
                || t.starts_with('>')
                || t.starts_with("- ")
                || t.starts_with("* ")
                || t.starts_with("- [")
                || t.starts_with("* [")
                || t.starts_with("|")
                || t.starts_with("#")
            {
                break;
            }
            para.push(t.to_string());
            i += 1;
            line += 1;
        }
        blocks.push((line_no, MdBlock::Paragraph(para)));
    }
    blocks
}

#[cfg(test)]
mod block_tests {
    use super::*;

    #[test]
    fn parses_blocks_from_a_full_note() {
        let note = "---\ntags: a\n---\n# Título\n\nParágrafo com **negrito**.\n\n```js\nlet x = 1;\n```\n\n- [ ] tarefa\n- item\n\n> citação\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n![foto](img/1.png)\n";
        let (_, fm_end) = parse_frontmatter(note);
        let blocks = parse_blocks(note, fm_end);
        assert!(matches!(blocks[0].1, MdBlock::Frontmatter(_)));
        // Blocks carry their starting line so click-to-scroll can find them.
        assert_eq!(blocks[0].0, 0);
        assert!(matches!(&blocks[1].1, MdBlock::Heading { level: 1, text } if text == "Título"));
        assert!(matches!(blocks[2].1, MdBlock::Blank));
        assert!(matches!(&blocks[3].1, MdBlock::Paragraph(p) if p[0].contains("negrito")));
        assert!(
            matches!(&blocks[5].1, MdBlock::Code { lang, lines } if lang == "js" && lines.len() == 1)
        );
        assert!(matches!(
            &blocks[7].1,
            MdBlock::Bullet {
                task: Some(false),
                ..
            }
        ));
        assert!(matches!(&blocks[8].1, MdBlock::Bullet { task: None, .. }));
        assert!(matches!(&blocks[10].1, MdBlock::Quote { .. }));
        assert!(
            matches!(&blocks[12].1, MdBlock::Table { header, rows } if header.len() == 2 && rows.len() == 1)
        );
        assert!(matches!(&blocks[14].1, MdBlock::Image { target, .. } if target == "img/1.png"));
    }

    #[test]
    fn code_blocks_keep_their_content() {
        let blocks = parse_blocks("```rust\nfn a() {}\nfn b() {}\n```", 0);
        match &blocks[0].1 {
            MdBlock::Code { lines, .. } => {
                assert_eq!(lines.len(), 2);
                assert_eq!(lines[0], "fn a() {}");
            }
            other => panic!("esperava código, veio {other:?}"),
        }
    }

    #[test]
    fn unterminated_code_fence_ends_at_file_end() {
        let blocks = parse_blocks("```\nmeia nota", 0);
        match &blocks[0].1 {
            MdBlock::Code { lines, .. } => assert_eq!(lines.len(), 1),
            other => panic!("esperava código, veio {other:?}"),
        }
    }

    #[test]
    fn frontmatter_line_numbers_match_source() {
        let note = "---\ntags: a\n---\n# Título\n\ntexto\n";
        let (_, fm_end) = parse_frontmatter(note);
        let blocks = parse_blocks(note, fm_end);
        let heading = blocks
            .iter()
            .find(|(_, b)| matches!(b, MdBlock::Heading { .. }))
            .unwrap();
        assert_eq!(note.lines().nth(heading.0), Some("# Título"));
        let paragraph = blocks
            .iter()
            .find(|(_, b)| matches!(b, MdBlock::Paragraph(_)))
            .unwrap();
        assert_eq!(note.lines().nth(paragraph.0), Some("texto"));
    }

    #[test]
    fn quotes_group_consecutive_lines() {
        let blocks = parse_blocks("> uma\n> duas\n\nfim", 0);
        assert!(matches!(&blocks[0].1, MdBlock::Quote { lines, .. } if lines.len() == 2));
    }

    #[test]
    fn paragraph_lines_keep_hard_break_markers() {
        let blocks = parse_blocks("linha um  \nlinha dois\\\nlinha tres", 0);
        assert!(matches!(
            &blocks[0].1,
            MdBlock::Paragraph(lines)
                if lines == &vec![
                    "linha um  ".to_string(),
                    "linha dois\\".to_string(),
                    "linha tres".to_string(),
                ]
        ));
        assert_eq!(
            join_paragraph_lines(match &blocks[0].1 {
                MdBlock::Paragraph(lines) => lines,
                _ => unreachable!(),
            }),
            "linha um\nlinha dois\nlinha tres"
        );
    }

    #[test]
    fn joins_paragraph_lines_without_losing_ordinary_spaces() {
        let lines = vec!["uma".to_string(), "duas".to_string()];
        assert_eq!(join_paragraph_lines(&lines), "uma duas");
        // A doubled backslash is a literal backslash, not a hard break.
        let lines = vec!["a\\\\".to_string(), "b".to_string()];
        assert_eq!(join_paragraph_lines(&lines), "a\\\\ b");
    }

    #[test]
    fn reads_table_alignment_from_separator_row() {
        let sep = parse_table_alignment("| :--- | :---: | ---: | --- |");
        assert_eq!(
            sep,
            vec![
                TableAlignment::Left,
                TableAlignment::Center,
                TableAlignment::Right,
                TableAlignment::None,
            ]
        );
        let note = "| a | b |\n| :- | -: |\n| 1 | 2 |";
        let (_, end) = parse_frontmatter(note);
        let blocks = parse_blocks(note, end);
        let alignments = table_alignments(note, &blocks);
        assert_eq!(alignments.len(), blocks.len());
        let table_idx = blocks
            .iter()
            .position(|(_, block)| matches!(block, MdBlock::Table { .. }))
            .unwrap();
        assert_eq!(
            alignments[table_idx],
            vec![TableAlignment::Left, TableAlignment::Right]
        );
        assert!(alignments
            .iter()
            .enumerate()
            .all(|(i, a)| i == table_idx || a.is_empty()));
    }

    #[test]
    fn code_block_copy_text_keeps_line_breaks() {
        let lines = vec!["fn a()".to_string(), "fn b()".to_string()];
        assert_eq!(code_block_text(&lines), "fn a()\nfn b()");
    }

    #[test]
    fn heading_after_table_keeps_physical_line() {
        let note = "# Titulo\n| a | b |\n| --- | --- |\n| 1 | 2 |\n## Depois\n\n---\n- item\n";
        let blocks = parse_blocks(note, 0);
        let lines: Vec<usize> = blocks.iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, vec![0, 1, 4, 5, 6, 7, 8]);
        assert!(matches!(
            &blocks[2].1,
            MdBlock::Heading { level: 2, text } if text == "Depois"
        ));
        assert!(matches!(blocks[4].1, MdBlock::Rule));
        assert!(matches!(blocks[5].1, MdBlock::Bullet { .. }));
    }

    #[test]
    fn blocks_after_two_tables_keep_physical_lines() {
        let note = "| a | b |\n| --- | --- |\n| 1 | 2 |\n\n| c |\n| --- |\n| 3 |\n## Fim\n\n";
        let blocks = parse_blocks(note, 0);
        let lines: Vec<usize> = blocks.iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, vec![0, 3, 4, 7, 8, 9]);
        assert!(matches!(blocks[0].1, MdBlock::Table { .. }));
        assert!(matches!(blocks[1].1, MdBlock::Blank));
        assert!(matches!(blocks[2].1, MdBlock::Table { .. }));
        assert!(matches!(&blocks[3].1, MdBlock::Heading { level: 2, text } if text == "Fim"));
        assert!(matches!(blocks[4].1, MdBlock::Blank));
    }

    #[test]
    fn heading_after_table_without_rows_keeps_physical_line() {
        let note = "| a | b |\n| --- | --- |\n## Depois\n";
        let blocks = parse_blocks(note, 0);
        let lines: Vec<usize> = blocks.iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, vec![0, 2, 3]);
        assert!(matches!(
            &blocks[1].1,
            MdBlock::Heading { level: 2, text } if text == "Depois"
        ));
        assert!(matches!(blocks[2].1, MdBlock::Blank));
    }

    #[test]
    fn table_at_end_of_file_keeps_trailing_blank_line() {
        let note = "| a |\n| --- |\n| 1 |\n";
        let blocks = parse_blocks(note, 0);
        let lines: Vec<usize> = blocks.iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, vec![0, 3]);
        assert!(matches!(blocks[0].1, MdBlock::Table { .. }));
        assert!(matches!(blocks[1].1, MdBlock::Blank));
    }
}

#[cfg(test)]
mod tests {
    use super::expand_template;
    use super::*;

    const SAMPLE: &str = "---\ntags: [projeto, estudo]\nstatus: ativo\n---\n# Título\n\nTexto com [[Outra nota|alias]] e #ideia.\n\n```\n[[não é link]] #naoétag\n```\n\n## Seção\n";

    #[test]
    fn reads_frontmatter_tags_links_and_headings() {
        let meta = parse_meta(SAMPLE);
        assert!(meta.has_frontmatter);
        assert!(meta.tags.contains(&"projeto".to_string()));
        assert!(meta.tags.contains(&"ideia".to_string()));
        assert!(!meta.tags.contains(&"naoétag".to_string()));
        assert_eq!(meta.links.len(), 1);
        assert_eq!(meta.links[0].target, "Outra nota");
        assert_eq!(meta.links[0].alias.as_deref(), Some("alias"));
        assert_eq!(meta.headings.len(), 2);
        assert_eq!(meta.headings[1].text, "Seção");
    }

    #[test]
    fn inline_styles_are_parsed() {
        let spans = parse_inline(
            "Olá **mundo** e *leve* com `código` e [[Nota]] #tag [link](https://x.test)",
        );
        assert!(spans.iter().any(|s| s.style.bold && s.text == "mundo"));
        assert!(spans.iter().any(|s| s.style.italic && s.text == "leve"));
        assert!(spans.iter().any(|s| s.style.code && s.text == "código"));
        assert!(spans.iter().any(
            |s| matches!(&s.style.link, Some(LinkTarget::Wiki { target, .. }) if target == "Nota")
        ));
        assert!(spans.iter().any(|s| s.style.tag && s.text == "tag"));
        assert!(spans
            .iter()
            .any(|s| matches!(&s.style.link, Some(LinkTarget::Url(u)) if u == "https://x.test")));
    }

    #[test]
    fn underscores_inside_words_stay_literal() {
        // CommonMark forbids `_` emphasis inside a word; otherwise every
        // snake_case identifier in a note would silently turn italic.
        for text in ["snake_case_name", "uma_variavel_qualquer no meio"] {
            let spans = parse_inline(text);
            assert!(
                spans.iter().all(|s| !s.style.italic && !s.style.bold),
                "{text} virou ênfase: {spans:?}"
            );
            let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(joined, text, "o texto preciso ser preservado");
        }
        // Emphatic `_` still works at the edges of a word.
        let spans = parse_inline("_itálico_ e __negrito__");
        assert!(spans.iter().any(|s| s.style.italic && s.text == "itálico"));
        assert!(spans.iter().any(|s| s.style.bold && s.text == "negrito"));
        // The asterisk form keeps working inside words.
        let spans = parse_inline("a*b*c");
        assert!(spans.iter().any(|s| s.style.italic && s.text == "b"));
    }

    #[test]
    fn toggles_a_task_line() {
        let content = "linha\n- [ ] fazer\n";
        let (range, new_line) = toggle_task(content, 1).unwrap();
        assert_eq!(new_line, "- [x] fazer\n");
        assert_eq!(&content[range.clone()], "- [ ] fazer\n");
        let start = range.start;
        let updated = format!("{}{}", &content[..start], new_line);
        assert_eq!(updated, "linha\n- [x] fazer\n");
        let (_, back) = toggle_task(&updated, 1).unwrap();
        assert_eq!(back, "- [ ] fazer\n");
    }

    #[test]
    fn toggle_task_preserves_crlf_and_trailing_newline_state() {
        let crlf = "a\r\n- [ ] x\r\nb\r\n";
        let (range, new_line) = toggle_task(crlf, 1).unwrap();
        assert_eq!(&crlf[range.clone()], "- [ ] x\r\n");
        assert_eq!(new_line, "- [x] x\r\n");
        let updated = format!("{}{}{}", &crlf[..range.start], new_line, &crlf[range.end..]);
        assert_eq!(updated, "a\r\n- [x] x\r\nb\r\n");

        let no_eof = "a\n- [ ] x";
        let (range, new_line) = toggle_task(no_eof, 1).unwrap();
        assert_eq!(new_line, "- [x] x");
        let updated = format!(
            "{}{}{}",
            &no_eof[..range.start],
            new_line,
            &no_eof[range.end..]
        );
        assert_eq!(updated, "a\n- [x] x");
    }

    #[test]
    fn word_count_ignores_punctuation_only_tokens() {
        assert_eq!(word_count("Olá, mundo! -- 123"), 3);
    }

    #[test]
    fn parse_task_metadata_reads_valid_priorities_case_insensitively() {
        assert_eq!(parse_task_metadata("comprar !p1").priority, Some(1));
        assert_eq!(parse_task_metadata("comprar !P2").priority, Some(2));
        assert_eq!(parse_task_metadata("comprar !p3").priority, Some(3));
    }

    #[test]
    fn parse_task_metadata_invalid_priority_stays_in_text() {
        for token in ["!p0", "!p4", "!px", "!p10"] {
            let meta = parse_task_metadata(&format!("tarefa {token}"));
            assert_eq!(meta.priority, None, "{token} is not metadata");
            assert!(meta.text.contains(token), "{token} must remain visible");
        }
    }

    #[test]
    fn parse_task_metadata_due_dates_including_leap_years() {
        assert_eq!(
            parse_task_metadata("pagar @2026-01-31").due.as_deref(),
            Some("2026-01-31")
        );
        assert_eq!(
            parse_task_metadata("pagar @2024-02-29").due.as_deref(),
            Some("2024-02-29"),
            "2024 is a leap year"
        );
        for token in ["@2025-02-29", "@2026-02-30", "@2026-13-01", "@2026-00-10"] {
            let meta = parse_task_metadata(&format!("pagar {token}"));
            assert_eq!(meta.due, None, "{token} is not a valid date");
            assert!(meta.text.contains(token), "{token} must remain visible");
        }
    }

    #[test]
    fn parse_task_metadata_project_first_wins_and_keeps_case() {
        let meta = parse_task_metadata("revisar #projeto/App #projeto/site");
        assert_eq!(meta.project.as_deref(), Some("App"));
        // Later tokens are not consumed: they stay in the display text.
        assert!(meta.text.contains("#projeto/site"));
        assert!(!meta.text.contains("App"));

        let lower = parse_task_metadata("revisar #projeto/app");
        assert_eq!(lower.project.as_deref(), Some("app"));
    }

    #[test]
    fn parse_task_metadata_tokens_anywhere_and_duplicates_first_wins() {
        let meta =
            parse_task_metadata("!p2 comprar @2026-03-01 leite !p1 #projeto/Casa @2026-01-01");
        assert_eq!(meta.priority, Some(2), "first priority token wins");
        assert_eq!(meta.due.as_deref(), Some("2026-03-01"), "first due wins");
        assert_eq!(meta.project.as_deref(), Some("Casa"));
        // Duplicates and remaining text are kept, spaces collapsed.
        assert_eq!(meta.text, "comprar leite !p1 @2026-01-01");
    }

    #[test]
    fn parse_task_metadata_clean_text_collapses_spaces_and_trims() {
        let meta = parse_task_metadata("  validar   layout  @2026-05-10  com o time  ");
        assert_eq!(meta.text, "validar layout com o time");
    }

    #[test]
    fn parse_task_metadata_plain_task_keeps_text_exactly() {
        let meta = parse_task_metadata("levar o cachorro pra passear");
        assert_eq!(meta.text, "levar o cachorro pra passear");
        assert_eq!(meta.priority, None);
        assert_eq!(meta.due, None);
        assert_eq!(meta.project, None);
    }

    #[test]
    fn toggle_task_preserves_metadata_byte_for_byte() {
        let content = "- [ ] pagar boleto !p1 @2026-01-31 #projeto/Finanças\n";
        let (range, new_line) = toggle_task(content, 0).unwrap();
        assert_eq!(
            new_line,
            "- [x] pagar boleto !p1 @2026-01-31 #projeto/Finanças\n"
        );
        assert_eq!(
            &content[range.clone()],
            "- [ ] pagar boleto !p1 @2026-01-31 #projeto/Finanças\n"
        );
        let updated = format!(
            "{}{}{}",
            &content[..range.start],
            new_line,
            &content[range.end..]
        );
        // Second toggle restores the original line exactly.
        let (_, back) = toggle_task(&updated, 0).unwrap();
        assert_eq!(back, content);
    }

    #[test]
    fn highlight_ranges_cover_text_contiguously_on_utf8_boundaries() {
        let text = "# Ávila **café** e [[Nota]]\n> citação\n";
        let spans = highlight_ranges(text);
        let mut cursor = 0usize;
        for span in &spans {
            assert_eq!(span.byte_range.start, cursor);
            assert!(text.is_char_boundary(span.byte_range.start));
            assert!(text.is_char_boundary(span.byte_range.end));
            cursor = span.byte_range.end;
        }
        assert_eq!(cursor, text.len());
    }

    fn kind_of(text: &str, needle: &str) -> HighlightKind {
        let start = text.find(needle).expect("needle not found");
        let end = start + needle.len();
        highlight_ranges(text)
            .iter()
            .find(|span| span.byte_range.start <= start && span.byte_range.end >= end)
            .unwrap_or_else(|| panic!("no span covering {needle:?}"))
            .kind
    }

    #[test]
    fn highlight_ranges_recognise_inline_markdown() {
        let text = "# Título\n**negrito** e *leve* e `código`\n[[Nota]] [site](https://x) #tag\n> citação\n- [ ] tarefa\n";
        assert_eq!(kind_of(text, "# Título"), HighlightKind::Heading);
        assert_eq!(kind_of(text, "**negrito**"), HighlightKind::Bold);
        assert_eq!(kind_of(text, "*leve*"), HighlightKind::Italic);
        assert_eq!(kind_of(text, "`código`"), HighlightKind::Code);
        assert_eq!(kind_of(text, "[[Nota]]"), HighlightKind::WikiLink);
        assert_eq!(kind_of(text, "[site](https://x)"), HighlightKind::Link);
        assert_eq!(kind_of(text, "#tag"), HighlightKind::Tag);
        assert_eq!(kind_of(text, ">"), HighlightKind::Quote);
        assert_eq!(kind_of(text, "[ ]"), HighlightKind::Task);
    }

    #[test]
    fn highlight_ranges_treat_fenced_code_as_opaque() {
        let text = "antes\n```rust\n**não é bold** #nemtag\n```\ndepois";
        assert_eq!(kind_of(text, "antes"), HighlightKind::Plain);
        assert_eq!(
            kind_of(text, "```rust\n**não é bold** #nemtag\n```"),
            HighlightKind::Code
        );
        assert_eq!(kind_of(text, "depois"), HighlightKind::Plain);
    }

    #[test]
    fn highlight_ranges_use_byte_offsets_with_accents() {
        let text = "Ávila **café**";
        let bold = highlight_ranges(text)
            .into_iter()
            .find(|span| span.kind == HighlightKind::Bold)
            .unwrap();
        assert_eq!(&text[bold.byte_range.clone()], "**café**");
        // "Ávila " is six characters but seven bytes.
        assert_eq!(bold.byte_range.start, 7);
    }

    #[test]
    fn highlight_ranges_do_not_italicise_snake_case() {
        let text = "snake_case_name";
        assert!(highlight_ranges(text)
            .iter()
            .all(|span| span.kind != HighlightKind::Italic));
    }

    #[test]
    fn frontmatter_key_and_value_validation() {
        assert!(is_valid_key("status"));
        assert!(is_valid_key("data de término"));
        assert!(!is_valid_key(""));
        assert!(!is_valid_key("   "));
        assert!(!is_valid_key("a:b"));
        assert!(!is_valid_key("a\nb"));
        assert!(!is_valid_key("a\rb"));

        assert!(is_valid_value("pode conter: dois pontos"));
        assert!(is_valid_value(""));
        assert!(!is_valid_value("uma\nsegunda"));
        assert!(!is_valid_value("uma\r\nsegunda"));
    }

    #[test]
    fn replace_frontmatter_edits_only_the_changed_line() {
        let note = "---\ntags: [a, b]\nstatus: ativo\n---\n# Título\n\ncorpo\n";
        let updated = replace_frontmatter(
            note,
            &[
                ("tags".to_string(), "a, b".to_string()),
                ("status".to_string(), "arquivado".to_string()),
            ],
        );
        assert_eq!(
            updated,
            "---\ntags: [a, b]\nstatus: arquivado\n---\n# Título\n\ncorpo\n"
        );
    }

    #[test]
    fn replace_frontmatter_keeps_list_formatting_of_untouched_properties() {
        let note = "---\ntags:\n  - a\n  - b\nstatus: ativo\n---\ncorpo\n";
        let updated = set_frontmatter_property(note, "status", "pausa").unwrap();
        assert_eq!(
            updated,
            "---\ntags:\n  - a\n  - b\nstatus: pausa\n---\ncorpo\n"
        );
    }

    #[test]
    fn replace_frontmatter_adds_and_removes_properties() {
        let note = "---\nstatus: ativo\n---\ncorpo\n";
        let added = replace_frontmatter(
            note,
            &[
                ("status".to_string(), "ativo".to_string()),
                ("prazo".to_string(), "2026-01-01".to_string()),
            ],
        );
        assert_eq!(added, "---\nstatus: ativo\nprazo: 2026-01-01\n---\ncorpo\n");
        let removed = replace_frontmatter(&added, &[("status".to_string(), "ativo".to_string())]);
        assert_eq!(removed, "---\nstatus: ativo\n---\ncorpo\n");
    }

    #[test]
    fn replace_frontmatter_creates_a_block_when_there_is_none() {
        let updated =
            replace_frontmatter("corpo\n", &[("status".to_string(), "ativo".to_string())]);
        assert_eq!(updated, "---\nstatus: ativo\n---\ncorpo\n");
        // Sem propriedades pedidas, o texto permanece igual.
        assert_eq!(replace_frontmatter("corpo\n", &[]), "corpo\n");
    }

    #[test]
    fn replace_frontmatter_clearing_properties_removes_the_block() {
        let note = "---\nstatus: ativo\n---\ncorpo\n";
        assert_eq!(replace_frontmatter(note, &[]), "corpo\n");
    }

    #[test]
    fn replace_frontmatter_preserves_crlf_documents() {
        let note = "---\r\nstatus: ativo\r\n---\r\ncorpo\r\n";
        let updated = set_frontmatter_property(note, "status", "pausa").unwrap();
        assert_eq!(updated, "---\r\nstatus: pausa\r\n---\r\ncorpo\r\n");
        let created = set_frontmatter_property("corpo\r\n", "novo", "1").unwrap();
        assert_eq!(created, "---\r\nnovo: 1\r\n---\r\ncorpo\r\n");
    }

    #[test]
    fn replace_frontmatter_handles_unterminated_frontmatter() {
        let note = "---\nstatus: ativo\n---";
        let updated = set_frontmatter_property(note, "status", "pausa").unwrap();
        assert_eq!(updated, "---\nstatus: pausa\n---");
    }

    #[test]
    fn set_frontmatter_property_replaces_in_place_and_appends() {
        let note = "---\nstatus: ativo\n---\ncorpo\n";
        let replaced = set_frontmatter_property(note, "status", "pausa").unwrap();
        assert_eq!(replaced, "---\nstatus: pausa\n---\ncorpo\n");
        let appended = set_frontmatter_property(&replaced, "prazo", "2026-01-01").unwrap();
        assert_eq!(
            appended,
            "---\nstatus: pausa\nprazo: 2026-01-01\n---\ncorpo\n"
        );
    }

    #[test]
    fn set_frontmatter_property_rejects_invalid_keys_and_values() {
        let note = "---\nstatus: ativo\n---\ncorpo\n";
        assert_eq!(set_frontmatter_property(note, "", "x"), None);
        assert_eq!(set_frontmatter_property(note, "   ", "x"), None);
        assert_eq!(set_frontmatter_property(note, "a:b", "x"), None);
        assert_eq!(set_frontmatter_property(note, "a\nb", "x"), None);
        assert_eq!(
            set_frontmatter_property(note, "chave", "uma\nsegunda"),
            None
        );
        assert_eq!(
            set_frontmatter_property(note, "chave", "uma\r\nsegunda"),
            None
        );
    }

    #[test]
    fn set_frontmatter_property_creates_frontmatter_when_missing() {
        let updated = set_frontmatter_property("corpo\n", "status", "novo").unwrap();
        assert_eq!(updated, "---\nstatus: novo\n---\ncorpo\n");
    }

    #[test]
    fn replace_frontmatter_keeps_comment_and_block_list_of_other_property() {
        // Probe do QA: comentário antes de uma propriedade em lista em bloco;
        // editar `title` preserva tudo, byte a byte.
        let note = "---\n# comentario\n tags:\n  - um\n  - dois\ntitle: X\n---\n# Corpo\n\ntexto\n";
        let updated = set_frontmatter_property(note, "title", "Y").unwrap();
        assert_eq!(
            updated,
            "---\n# comentario\n tags:\n  - um\n  - dois\ntitle: Y\n---\n# Corpo\n\ntexto\n"
        );
    }

    #[test]
    fn replace_frontmatter_keeps_blank_and_comment_lines_in_place() {
        // Linha em branco entre propriedades e comentário após a última.
        let note = "---\nstatus: ativo\n\ntitle: X\n# fim do bloco\n---\ncorpo\n";
        let updated = set_frontmatter_property(note, "title", "Y").unwrap();
        assert_eq!(
            updated,
            "---\nstatus: ativo\n\ntitle: Y\n# fim do bloco\n---\ncorpo\n"
        );
    }

    #[test]
    fn replace_frontmatter_keeps_comment_between_properties() {
        let note = "---\na: 1\n# nota sobre b\nb: 2\n---\ncorpo\n";
        let updated = set_frontmatter_property(note, "b", "3").unwrap();
        assert_eq!(updated, "---\na: 1\n# nota sobre b\nb: 3\n---\ncorpo\n");
    }

    #[test]
    fn replace_frontmatter_keeps_stray_list_item_without_owner() {
        let note = "---\n- solto\ntitle: X\n---\ncorpo\n";
        let updated = set_frontmatter_property(note, "title", "Y").unwrap();
        assert_eq!(updated, "---\n- solto\ntitle: Y\n---\ncorpo\n");
    }

    #[test]
    fn set_frontmatter_property_edits_first_duplicate_and_drops_the_rest() {
        let note = "---\ntitle: A\ntitle: B\n---\ncorpo\n";
        let updated = set_frontmatter_property(note, "title", "C").unwrap();
        assert_eq!(updated, "---\ntitle: C\n---\ncorpo\n");
    }

    #[test]
    fn set_frontmatter_property_matches_keys_case_insensitively() {
        let note = "---\nStatus: ativo\n---\ncorpo\n";
        let updated = set_frontmatter_property(note, "status", "pausa").unwrap();
        // A grafia original da chave é mantida, na posição original.
        assert_eq!(updated, "---\nStatus: pausa\n---\ncorpo\n");

        // Chave com acento também é comparada sem distinguir caixa.
        let note = "---\nTítulo: X\n---\ncorpo\n";
        let updated = set_frontmatter_property(note, "título", "Y").unwrap();
        assert_eq!(updated, "---\nTítulo: Y\n---\ncorpo\n");
    }

    #[test]
    fn set_frontmatter_property_empty_value_removes_the_property() {
        let note = "---\nstatus: ativo\noutro: x\n---\ncorpo\n";
        let updated = set_frontmatter_property(note, "status", "").unwrap();
        assert_eq!(updated, "---\noutro: x\n---\ncorpo\n");
        // Remover a última propriedade remove o bloco inteiro.
        let note = "---\nstatus: ativo\n---\ncorpo\n";
        assert_eq!(
            set_frontmatter_property(note, "status", "").unwrap(),
            "corpo\n"
        );
        // Chave que não existe: nada muda.
        assert_eq!(
            set_frontmatter_property(note, "inexistente", "").unwrap(),
            note
        );
    }

    #[test]
    fn remove_frontmatter_property_removes_all_case_insensitive_duplicates() {
        let note = "---\nStatus: ativo\nstatus: pausa\n---\ncorpo\n";
        assert_eq!(remove_frontmatter_property(note, "status"), "corpo\n");
        // Chave ausente deixa o texto igual.
        let note = "---\nstatus: ativo\n---\ncorpo\n";
        assert_eq!(remove_frontmatter_property(note, "outro"), note);
        // Vizinha em lista em bloco preservada ao remover outra.
        let note = "---\ntags:\n  - um\n  - dois\nstatus: ativo\n---\ncorpo\n";
        let removed = remove_frontmatter_property(note, "STATUS");
        assert_eq!(removed, "---\ntags:\n  - um\n  - dois\n---\ncorpo\n");
    }

    #[test]
    fn expand_template_replaces_all_placeholders_everywhere() {
        let template = "# {{title}}\n\nData: {{date}} (outra: {{date}})\n\nAgora: {{now}}\n\n- nota [[{{title}}]]\n";
        let out = expand_template(template, "Reunião", "2026-12-11", "11/12/2026 09:30");
        assert_eq!(
            out,
            "# Reunião\n\nData: 2026-12-11 (outra: 2026-12-11)\n\nAgora: 11/12/2026 09:30\n\n- nota [[Reunião]]\n"
        );
    }

    #[test]
    fn expand_template_keeps_unknown_placeholders() {
        let template = "{{foo}} {{ title }} {{title}}";
        // Desconhecido e com variação de espaço ficam intocados.
        assert_eq!(
            expand_template(template, "T", "2026-12-11", "agora"),
            "{{foo}} {{ title }} T"
        );
    }

    #[test]
    fn expand_template_without_placeholders_is_identity() {
        let template = "texto simples\nsem nada\n";
        assert_eq!(
            expand_template(template, "T", "2026-12-11", "agora"),
            template
        );
        assert_eq!(expand_template("", "T", "2026-12-11", "agora"), "");
    }
}
