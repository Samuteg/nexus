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
            let mut value = value.trim().to_string();
            if value.starts_with('[') && value.ends_with(']') {
                value = value[1..value.len() - 1]
                    .split(',')
                    .map(|v| v.trim().trim_matches('"').trim_matches('\''))
                    .filter(|v| !v.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
            }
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

pub fn toggle_task(content: &str, line_index: usize) -> Option<(Range<usize>, String)> {
    let mut offset = 0usize;
    for (idx, raw) in content.split_inclusive('\n').enumerate() {
        let start = offset;
        let end = offset + raw.len();
        if idx == line_index {
            let line = raw.trim_end_matches(['\r', '\n']);
            let trimmed = line.trim_start();
            let indent = line.len() - trimmed.len();
            let rest = trimmed
                .strip_prefix("- [ ] ")
                .map(|r| (false, r))
                .or_else(|| trimmed.strip_prefix("- [x] ").map(|r| (true, r)))
                .or_else(|| trimmed.strip_prefix("- [X] ").map(|r| (true, r)))
                .or_else(|| trimmed.strip_prefix("* [ ] ").map(|r| (false, r)))
                .or_else(|| trimmed.strip_prefix("* [x] ").map(|r| (true, r)))?;
            let (checked, body) = rest;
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
                            line += 1;
                            match table_cells(row_line) {
                                Some(row) => {
                                    rows.push(row);
                                    i += 1;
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

        // Paragraph: gather consecutive plain lines.
        let mut para = vec![trimmed.to_string()];
        i += 1;
        while i < lines.len() {
            let nxt = lines[i].trim_end_matches('\r');
            let t = nxt.trim();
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
}

#[cfg(test)]
mod tests {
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
}
