//! Highlight de sintaxe de fences de código — portado de
//! `nexus-ui/src/ui/code_highlight.rs` (fatia 8 da F4, spec §2.5/§4 item 9).
//!
//! DECISÃO (CTO, §3.8.2): a lógica `tokenize`/`LangSpec` mora DENTRO do
//! `nexus-gpui` nesta fatia (frontend puro, sem tocar core/service e sem
//! depender do egui). Extrair para o core, se ainda fizer sentido na F5, é
//! decisão de lá. O scanner é o mesmo do egui: entende strings, comentários
//! e números; não é um parser completo — o objetivo é a divisão legível de
//! cores, não gramática perfeita. Linguagem desconhecida/vazia = tudo Plain.

use crate::theme::Theme;
use gpui::Hsla;
use nexus_core::markdown::{HighlightKind, HighlightSpan};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Plain,
    Keyword,
    String,
    Comment,
    Number,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub range: Range<usize>,
}

/// Canonical language name for a fence tag, or `None` when the tag is empty or
/// unknown (unknown languages render as plain text, never guessed).
pub fn normalize_lang(raw: &str) -> Option<&'static str> {
    let lang = raw.trim().to_ascii_lowercase();
    match lang.as_str() {
        "kotlin" | "kt" => Some("kotlin"),
        "rust" | "rs" => Some("rust"),
        "java" => Some("java"),
        "javascript" | "js" | "jsx" => Some("javascript"),
        "typescript" | "ts" | "tsx" => Some("typescript"),
        "python" | "py" => Some("python"),
        "go" => Some("go"),
        "c" => Some("c"),
        "cpp" | "c++" => Some("cpp"),
        "csharp" | "cs" => Some("csharp"),
        "bash" | "sh" | "zsh" => Some("bash"),
        "json" => Some("json"),
        "sql" => Some("sql"),
        "yaml" | "yml" => Some("yaml"),
        _ => None,
    }
}

struct LangSpec {
    keywords: &'static [&'static str],
    line_comments: &'static [&'static str],
    block_comments: bool,
    case_insensitive: bool,
}

const KOTLIN_KEYWORDS: &[&str] = &[
    "as",
    "break",
    "class",
    "continue",
    "do",
    "else",
    "false",
    "for",
    "fun",
    "if",
    "in",
    "interface",
    "is",
    "null",
    "object",
    "package",
    "return",
    "super",
    "this",
    "throw",
    "true",
    "try",
    "typealias",
    "typeof",
    "val",
    "var",
    "when",
    "while",
    "by",
    "catch",
    "constructor",
    "delegate",
    "dynamic",
    "field",
    "file",
    "finally",
    "get",
    "import",
    "init",
    "param",
    "property",
    "receiver",
    "set",
    "setparam",
    "where",
    "actual",
    "abstract",
    "annotation",
    "companion",
    "const",
    "crossinline",
    "data",
    "enum",
    "expect",
    "external",
    "final",
    "infix",
    "inline",
    "inner",
    "internal",
    "lateinit",
    "noinline",
    "open",
    "operator",
    "out",
    "override",
    "private",
    "protected",
    "public",
    "reified",
    "sealed",
    "suspend",
    "tailrec",
    "vararg",
];

const RUST_KEYWORDS: &[&str] = &[
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for",
    "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return",
    "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where",
    "while", "async", "await", "dyn", "abstract", "become", "box", "do", "final", "macro",
    "override", "priv", "try", "typeof", "unsized", "virtual", "yield",
];

const JAVA_KEYWORDS: &[&str] = &[
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "void",
    "volatile",
    "while",
    "true",
    "false",
    "null",
    "var",
    "record",
    "sealed",
    "permits",
    "yield",
];

const JAVASCRIPT_KEYWORDS: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "from",
    "function",
    "get",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "null",
    "of",
    "return",
    "set",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "with",
    "yield",
];

const TYPESCRIPT_KEYWORDS: &[&str] = &[
    "any",
    "as",
    "async",
    "await",
    "boolean",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "declare",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "from",
    "function",
    "get",
    "if",
    "implements",
    "import",
    "in",
    "infer",
    "instanceof",
    "interface",
    "is",
    "keyof",
    "let",
    "module",
    "namespace",
    "never",
    "new",
    "null",
    "number",
    "of",
    "private",
    "protected",
    "public",
    "readonly",
    "require",
    "return",
    "satisfies",
    "set",
    "static",
    "string",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "type",
    "typeof",
    "undefined",
    "unknown",
    "var",
    "void",
    "while",
    "with",
    "yield",
];

const PYTHON_KEYWORDS: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
    "else", "except", "False", "finally", "for", "from", "global", "if", "import", "in", "is",
    "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return", "True", "try", "while",
    "with", "yield", "match", "case",
];

const GO_KEYWORDS: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
    "true",
    "false",
    "nil",
    "iota",
];

const C_KEYWORDS: &[&str] = &[
    "auto", "break", "case", "char", "const", "continue", "default", "do", "double", "else",
    "enum", "extern", "float", "for", "goto", "if", "inline", "int", "long", "register",
    "restrict", "return", "short", "signed", "sizeof", "static", "struct", "switch", "typedef",
    "union", "unsigned", "void", "volatile", "while", "NULL", "true", "false",
];

const CPP_KEYWORDS: &[&str] = &[
    "auto",
    "bool",
    "break",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "const_cast",
    "constexpr",
    "continue",
    "decltype",
    "default",
    "delete",
    "do",
    "double",
    "dynamic_cast",
    "else",
    "enum",
    "explicit",
    "extern",
    "false",
    "final",
    "float",
    "for",
    "friend",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "mutable",
    "namespace",
    "new",
    "nullptr",
    "operator",
    "override",
    "private",
    "protected",
    "public",
    "register",
    "reinterpret_cast",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "static_cast",
    "struct",
    "switch",
    "template",
    "this",
    "throw",
    "true",
    "try",
    "typedef",
    "typename",
    "union",
    "unsigned",
    "using",
    "virtual",
    "void",
    "volatile",
    "while",
];

const CSHARP_KEYWORDS: &[&str] = &[
    "abstract",
    "as",
    "async",
    "await",
    "base",
    "bool",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "checked",
    "class",
    "const",
    "continue",
    "decimal",
    "default",
    "delegate",
    "do",
    "double",
    "else",
    "enum",
    "event",
    "explicit",
    "extern",
    "false",
    "finally",
    "fixed",
    "float",
    "for",
    "foreach",
    "goto",
    "if",
    "implicit",
    "in",
    "int",
    "interface",
    "internal",
    "is",
    "lock",
    "long",
    "namespace",
    "new",
    "null",
    "object",
    "operator",
    "out",
    "override",
    "params",
    "private",
    "protected",
    "public",
    "readonly",
    "record",
    "ref",
    "return",
    "sbyte",
    "sealed",
    "short",
    "sizeof",
    "stackalloc",
    "static",
    "string",
    "struct",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "uint",
    "ulong",
    "unchecked",
    "unsafe",
    "ushort",
    "using",
    "var",
    "virtual",
    "void",
    "volatile",
    "while",
];

const BASH_KEYWORDS: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac",
    "function", "in", "select", "time", "coproc", "true", "false",
];

const JSON_KEYWORDS: &[&str] = &["true", "false", "null"];

const SQL_KEYWORDS: &[&str] = &[
    "select",
    "from",
    "where",
    "insert",
    "into",
    "values",
    "update",
    "set",
    "delete",
    "create",
    "table",
    "drop",
    "alter",
    "join",
    "inner",
    "left",
    "right",
    "outer",
    "on",
    "group",
    "by",
    "order",
    "having",
    "limit",
    "offset",
    "as",
    "and",
    "or",
    "not",
    "null",
    "is",
    "in",
    "like",
    "between",
    "distinct",
    "union",
    "all",
    "case",
    "when",
    "then",
    "else",
    "end",
    "primary",
    "key",
    "foreign",
    "references",
    "default",
    "index",
    "view",
    "database",
    "exists",
    "count",
    "sum",
    "avg",
    "min",
    "max",
];

const YAML_KEYWORDS: &[&str] = &["true", "false", "null", "yes", "no", "on", "off"];

const C_LIKE_COMMENTS: &[&str] = &["//"];
const SQL_LINE_COMMENTS: &[&str] = &["--"];
const HASH_COMMENTS: &[&str] = &["#"];

fn spec_for(lang: &str) -> LangSpec {
    match lang {
        "kotlin" => LangSpec {
            keywords: KOTLIN_KEYWORDS,
            line_comments: C_LIKE_COMMENTS,
            block_comments: true,
            case_insensitive: false,
        },
        "rust" => LangSpec {
            keywords: RUST_KEYWORDS,
            line_comments: C_LIKE_COMMENTS,
            block_comments: true,
            case_insensitive: false,
        },
        "java" => LangSpec {
            keywords: JAVA_KEYWORDS,
            line_comments: C_LIKE_COMMENTS,
            block_comments: true,
            case_insensitive: false,
        },
        "javascript" => LangSpec {
            keywords: JAVASCRIPT_KEYWORDS,
            line_comments: C_LIKE_COMMENTS,
            block_comments: true,
            case_insensitive: false,
        },
        "typescript" => LangSpec {
            keywords: TYPESCRIPT_KEYWORDS,
            line_comments: C_LIKE_COMMENTS,
            block_comments: true,
            case_insensitive: false,
        },
        "python" => LangSpec {
            keywords: PYTHON_KEYWORDS,
            line_comments: HASH_COMMENTS,
            block_comments: false,
            case_insensitive: false,
        },
        "go" => LangSpec {
            keywords: GO_KEYWORDS,
            line_comments: C_LIKE_COMMENTS,
            block_comments: true,
            case_insensitive: false,
        },
        "c" => LangSpec {
            keywords: C_KEYWORDS,
            line_comments: C_LIKE_COMMENTS,
            block_comments: true,
            case_insensitive: false,
        },
        "cpp" => LangSpec {
            keywords: CPP_KEYWORDS,
            line_comments: C_LIKE_COMMENTS,
            block_comments: true,
            case_insensitive: false,
        },
        "csharp" => LangSpec {
            keywords: CSHARP_KEYWORDS,
            line_comments: C_LIKE_COMMENTS,
            block_comments: true,
            case_insensitive: false,
        },
        "bash" => LangSpec {
            keywords: BASH_KEYWORDS,
            line_comments: HASH_COMMENTS,
            block_comments: false,
            case_insensitive: false,
        },
        "json" => LangSpec {
            keywords: JSON_KEYWORDS,
            line_comments: &[],
            block_comments: false,
            case_insensitive: false,
        },
        "sql" => LangSpec {
            keywords: SQL_KEYWORDS,
            line_comments: SQL_LINE_COMMENTS,
            block_comments: true,
            case_insensitive: true,
        },
        "yaml" => LangSpec {
            keywords: YAML_KEYWORDS,
            line_comments: HASH_COMMENTS,
            block_comments: false,
            case_insensitive: false,
        },
        _ => unreachable!("normalize_lang only returns known languages"),
    }
}

fn is_ident_start(ch: char) -> bool {
    ch == '_' || ch.is_alphabetic()
}

fn is_ident_continue(ch: char) -> bool {
    ch == '_' || ch.is_alphanumeric()
}

/// Ends at the closing quote (inclusive), or `None` when the string does not
/// close on the same line. The same-line rule keeps Rust lifetimes such as
/// `'a` from swallowing the rest of the block.
fn scan_string(text: &str, start: usize) -> Option<usize> {
    let quote = text[start..].chars().next()?;
    let mut i = start + quote.len_utf8();
    while i < text.len() {
        let ch = text[i..].chars().next()?;
        if ch == '\\' {
            let mut next = i + ch.len_utf8();
            if next < text.len() {
                let escaped = text[next..].chars().next()?;
                next += escaped.len_utf8();
            }
            i = next;
            continue;
        }
        if ch == quote {
            return Some(i + ch.len_utf8());
        }
        if ch == '\n' {
            return None;
        }
        i += ch.len_utf8();
    }
    None
}

fn scan_block_comment(text: &str, start: usize) -> usize {
    let mut i = start + 2;
    while i < text.len() {
        if text[i..].starts_with("*/") {
            return i + 2;
        }
        let ch = text[i..].chars().next().expect("in bounds");
        i += ch.len_utf8();
    }
    text.len()
}

fn scan_line_comment(text: &str, start: usize) -> usize {
    match text[start..].find('\n') {
        Some(offset) => start + offset,
        None => text.len(),
    }
}

fn scan_number(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let mut i = start;
    while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
        i += 1;
    }
    if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
        i += 1;
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
            i += 1;
        }
    }
    i
}

fn push_token(
    tokens: &mut Vec<Token>,
    plain_start: &mut usize,
    kind: TokenKind,
    start: usize,
    end: usize,
) {
    if start > *plain_start {
        tokens.push(Token {
            kind: TokenKind::Plain,
            range: *plain_start..start,
        });
    }
    if end > start {
        tokens.push(Token {
            kind,
            range: start..end,
        });
    }
    *plain_start = end;
}

/// Splits `text` into contiguous tokens covering the whole string. Unknown or
/// empty languages yield a single `Plain` token.
pub fn tokenize(raw_lang: &str, text: &str) -> Vec<Token> {
    if text.is_empty() {
        return Vec::new();
    }
    let Some(lang) = normalize_lang(raw_lang) else {
        return vec![Token {
            kind: TokenKind::Plain,
            range: 0..text.len(),
        }];
    };
    let spec = spec_for(lang);
    let mut tokens = Vec::new();
    let mut plain_start = 0usize;
    let mut i = 0usize;

    while i < text.len() {
        // Comments before strings: at this point we are outside any string, so
        // a marker here really is a comment.
        let mut comment_end = None;
        for marker in spec.line_comments {
            if text[i..].starts_with(marker) {
                comment_end = Some(scan_line_comment(text, i));
                break;
            }
        }
        if comment_end.is_none() && spec.block_comments && text[i..].starts_with("/*") {
            comment_end = Some(scan_block_comment(text, i));
        }
        if let Some(end) = comment_end {
            push_token(&mut tokens, &mut plain_start, TokenKind::Comment, i, end);
            i = end;
            continue;
        }

        let ch = text[i..].chars().next().expect("in bounds");
        if ch == '"' || ch == '\'' || ch == '`' {
            if let Some(end) = scan_string(text, i) {
                push_token(&mut tokens, &mut plain_start, TokenKind::String, i, end);
                i = end;
                continue;
            }
            // Unterminated on this line: emit the quote as plain text.
            i += ch.len_utf8();
            continue;
        }
        if ch.is_ascii_digit() {
            let end = scan_number(text, i);
            push_token(&mut tokens, &mut plain_start, TokenKind::Number, i, end);
            i = end;
            continue;
        }
        if is_ident_start(ch) {
            let start = i;
            i += ch.len_utf8();
            while i < text.len() {
                let next = text[i..].chars().next().expect("in bounds");
                if !is_ident_continue(next) {
                    break;
                }
                i += next.len_utf8();
            }
            let word = &text[start..i];
            let keyword = spec.keywords.contains(&word)
                || (spec.case_insensitive
                    && spec.keywords.iter().any(|k| k.eq_ignore_ascii_case(word)));
            if keyword {
                push_token(&mut tokens, &mut plain_start, TokenKind::Keyword, start, i);
            }
            continue;
        }
        i += ch.len_utf8();
    }

    if plain_start < text.len() {
        tokens.push(Token {
            kind: TokenKind::Plain,
            range: plain_start..text.len(),
        });
    }
    tokens
}

/// Único lugar que mapeia tipos de token para os campos do tema GPUI (que
/// espelham a paleta do egui), valendo nos dois temas.
pub fn color_for(kind: TokenKind, theme: &Theme) -> Hsla {
    match kind {
        TokenKind::Plain => theme.text,
        TokenKind::Keyword => theme.accent_text,
        TokenKind::String => theme.positive,
        TokenKind::Comment => theme.muted,
        TokenKind::Number => theme.warning,
    }
}

/// Uma cerca (fence) de código que cobre a linha pedida: linguagem da linha
/// de abertura e o intervalo do CONTEÚDO (sem as linhas de abertura/fecho).
pub struct FenceBlock {
    pub lang: String,
    pub content: Range<usize>,
}

/// Detecta a cerca que cobre `[line_start, line_end)` a partir dos spans do
/// core: o span `Code` OPCACO de uma cerca cobre da linha de abertura à de
/// fecho; um span `Code` inline (`` `código` ``) não começa com ```/~~~, logo
/// não é cerca. Devolve linguagem + intervalo do conteúdo para tokenizar.
pub fn fence_block_for_range(
    text: &str,
    spans: &[HighlightSpan],
    line_start: usize,
    line_end: usize,
) -> Option<FenceBlock> {
    let span = spans.iter().find(|s| {
        s.kind == HighlightKind::Code
            && s.byte_range.start <= line_start
            && s.byte_range.end >= line_end
            && s.byte_range.end > s.byte_range.start
    })?;
    let open_end = text[span.byte_range.clone()]
        .find('\n')
        .map(|i| span.byte_range.start + i)
        .unwrap_or(span.byte_range.end);
    let opening = text[span.byte_range.start..open_end].trim_end_matches('\r');
    let trimmed = opening.trim_start();
    let marker = trimmed.chars().take(3).collect::<String>();
    if marker != "```" && marker != "~~~" {
        return None;
    }
    let lang = trimmed[3..].trim().to_string();
    let content_start = (open_end + 1).min(span.byte_range.end);
    // Conteúdo termina no início da linha de fecho (trim starts with marker),
    // ou no fim do span quando a cerca não fecha.
    let mut content_end = span.byte_range.end;
    let mut pos = content_start;
    while pos < span.byte_range.end {
        let line_end_at = text[pos..span.byte_range.end]
            .find('\n')
            .map(|i| pos + i)
            .unwrap_or(span.byte_range.end);
        let line = &text[pos..line_end_at];
        if line.trim_start().starts_with(&marker) {
            content_end = pos;
            break;
        }
        if line_end_at >= span.byte_range.end {
            break;
        }
        pos = line_end_at + 1;
    }
    if content_end < content_start {
        content_end = content_start;
    }
    Some(FenceBlock {
        lang,
        content: content_start..content_end,
    })
}

/// Tokens ABSOLUTOS (bytes do texto todo) do conteúdo de uma cerca: tokeniza
/// o bloco inteiro de uma vez — como no egui — para comentários de bloco
/// multi-linha e strings não quebrarem por linha; quem chama fatia por linha.
pub fn tokens_for_block(text: &str, block: &FenceBlock) -> Vec<Token> {
    let offset = block.content.start;
    tokenize(&block.lang, &text[block.content.clone()])
        .into_iter()
        .map(|t| Token {
            kind: t.kind,
            range: offset + t.range.start..offset + t.range.end,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind_at(lang: &str, text: &str, needle: &str) -> TokenKind {
        let start = text.find(needle).expect("needle not found");
        let end = start + needle.len();
        tokenize(lang, text)
            .into_iter()
            .find(|token| token.range.start <= start && end <= token.range.end)
            .map(|token| token.kind)
            .expect("no token covers the needle")
    }

    #[test]
    fn kotlin_keyword_string_comment_and_number() {
        let text = "val answer = 42\nval name = \"nexus\"\n// comentário\n";
        assert_eq!(kind_at("kotlin", text, "val"), TokenKind::Keyword);
        assert_eq!(kind_at("kotlin", text, "42"), TokenKind::Number);
        assert_eq!(kind_at("kotlin", text, "\"nexus\""), TokenKind::String);
        assert_eq!(kind_at("kotlin", text, "comentário"), TokenKind::Comment);
    }

    #[test]
    fn rust_keyword_string_comment_and_number() {
        let text = "fn main() {\n    let x = 7;\n    // done\n}\n";
        assert_eq!(kind_at("rust", text, "fn"), TokenKind::Keyword);
        assert_eq!(kind_at("rust", text, "let"), TokenKind::Keyword);
        assert_eq!(kind_at("rust", text, "7"), TokenKind::Number);
        assert_eq!(kind_at("rust", text, "done"), TokenKind::Comment);
    }

    #[test]
    fn comment_marker_inside_string_stays_string() {
        let text = "let url = \"http://example.com\"; // real\n";
        assert_eq!(
            kind_at("rust", text, "\"http://example.com\""),
            TokenKind::String
        );
        assert_eq!(kind_at("rust", text, "real"), TokenKind::Comment);
    }

    #[test]
    fn quote_inside_comment_stays_comment() {
        let text = "// it's fine \"still comment\"\nval x = 1\n";
        assert_eq!(kind_at("kotlin", text, "it's fine"), TokenKind::Comment);
        assert_eq!(
            kind_at("kotlin", text, "\"still comment\""),
            TokenKind::Comment
        );
    }

    #[test]
    fn multiline_block_comment_is_one_comment() {
        let text = "/* first line\nsecond line */\nlet x = 1;\n";
        assert_eq!(
            kind_at("rust", text, "first line\nsecond line"),
            TokenKind::Comment
        );
        assert_eq!(kind_at("rust", text, "let"), TokenKind::Keyword);
        // The trailing `*/` belongs to the same comment span.
        let tokens = tokenize("rust", text);
        let comment = tokens
            .iter()
            .find(|token| token.kind == TokenKind::Comment)
            .expect("comment token");
        assert!(text[comment.range.clone()].ends_with("*/"));
    }

    #[test]
    fn python_hash_comment_and_number() {
        let text = "# topo\nanswer = 42\n";
        assert_eq!(kind_at("python", text, "topo"), TokenKind::Comment);
        assert_eq!(kind_at("python", text, "42"), TokenKind::Number);
    }

    #[test]
    fn aliases_map_to_canonical_languages() {
        assert_eq!(normalize_lang("kt"), Some("kotlin"));
        assert_eq!(normalize_lang("rs"), Some("rust"));
        assert_eq!(normalize_lang("py"), Some("python"));
        assert_eq!(normalize_lang("JSX"), Some("javascript"));
        assert_eq!(normalize_lang("ts"), Some("typescript"));
        assert_eq!(normalize_lang("sh"), Some("bash"));
        assert_eq!(normalize_lang("c++"), Some("cpp"));
        assert_eq!(normalize_lang("cs"), Some("csharp"));
        assert_eq!(normalize_lang("yml"), Some("yaml"));

        assert_eq!(kind_at("kt", "val x = 1", "val"), TokenKind::Keyword);
        assert_eq!(kind_at("rs", "fn main() {}", "fn"), TokenKind::Keyword);
        assert_eq!(kind_at("py", "def run():", "def"), TokenKind::Keyword);
    }

    #[test]
    fn unknown_or_empty_language_is_all_plain() {
        let text = "let x = \"not highlighted\" // still plain";
        for lang in ["", "brainfuck", "cobol"] {
            let tokens = tokenize(lang, text);
            assert!(!tokens.is_empty());
            assert!(tokens.iter().all(|token| token.kind == TokenKind::Plain));
        }
    }

    #[test]
    fn tokens_cover_the_whole_text_contiguously() {
        let text = "val a = \"x\" // c\nval b = 2\n";
        let tokens = tokenize("kotlin", text);
        let mut cursor = 0usize;
        for token in &tokens {
            assert_eq!(token.range.start, cursor);
            cursor = token.range.end;
        }
        assert_eq!(cursor, text.len());
    }

    #[test]
    fn sql_keywords_are_case_insensitive() {
        let text = "SELECT id FROM users\n";
        assert_eq!(kind_at("sql", text, "SELECT"), TokenKind::Keyword);
        assert_eq!(kind_at("sql", text, "FROM"), TokenKind::Keyword);
    }

    #[test]
    fn fence_block_detects_lang_and_content_from_core_spans() {
        // A cerca cobre abertura→fecho num span Code só (core opaco); a
        // linguagem vem da linha de abertura e o conteúdo exclui as cercas.
        let text = "antes\n```rust\nlet x = 7;\n```\ndepois";
        let spans = nexus_core::markdown::highlight_ranges(text);
        let line_start = text.find("let x").unwrap();
        let block = fence_block_for_range(text, &spans, line_start, line_start + 10)
            .expect("linha dentro da cerca");
        assert_eq!(block.lang, "rust");
        assert_eq!(&text[block.content.clone()], "let x = 7;\n");
        // Tokens absolutos: `let` é Keyword no offset do texto todo.
        let tokens = tokens_for_block(text, &block);
        let kw = tokens
            .iter()
            .find(|t| t.kind == TokenKind::Keyword)
            .expect("keyword");
        assert_eq!(&text[kw.range.clone()], "let");
        let num = tokens
            .iter()
            .find(|t| t.kind == TokenKind::Number)
            .expect("número");
        assert_eq!(&text[num.range.clone()], "7");
    }

    #[test]
    fn fence_block_ignores_inline_code_and_plain_lines() {
        let text = "um `codigo` aqui\nlinha comum\n";
        let spans = nexus_core::markdown::highlight_ranges(text);
        assert!(fence_block_for_range(text, &spans, 0, 16).is_none());
        let plain = text.find("linha").unwrap();
        assert!(fence_block_for_range(text, &spans, plain, plain + 5).is_none());
    }

    #[test]
    fn unclosed_fence_content_runs_to_span_end() {
        let text = "```py\ndef run():\n";
        let spans = nexus_core::markdown::highlight_ranges(text);
        let line_start = text.find("def").unwrap();
        let block = fence_block_for_range(text, &spans, line_start, line_start + 3)
            .expect("cerca não fechada ainda é cerca");
        assert_eq!(block.lang, "py");
        assert_eq!(&text[block.content.clone()], "def run():\n");
    }

    #[test]
    fn color_for_maps_kinds_onto_theme_fields() {
        // Mesmo mapeamento do egui (Palette→Theme): keyword=accent_text,
        // string=positive, comment=muted, number=warning, plain=text.
        let theme = Theme::dark();
        assert_eq!(color_for(TokenKind::Plain, &theme), theme.text);
        assert_eq!(color_for(TokenKind::Keyword, &theme), theme.accent_text);
        assert_eq!(color_for(TokenKind::String, &theme), theme.positive);
        assert_eq!(color_for(TokenKind::Comment, &theme), theme.muted);
        assert_eq!(color_for(TokenKind::Number, &theme), theme.warning);
    }
}
