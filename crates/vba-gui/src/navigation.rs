//! Bounded, lexical navigation and completion helpers, not a VBA parser/compiler.
use std::{collections::BTreeMap, ops::Range};

pub const RESULTS_LIMIT: usize = 100;
pub const KEYWORDS: &[&str] = &[
    "As", "Boolean", "ByRef", "ByVal", "Call", "Case", "Const", "Dim", "Do", "Double", "Each",
    "Else", "ElseIf", "End", "Enum", "Error", "Exit", "False", "For", "Function", "Get", "GoTo",
    "If", "Integer", "Let", "Long", "Loop", "Me", "MsgBox", "New", "Next", "Nothing", "Object",
    "On", "Option", "Private", "Property", "Public", "ReDim", "Resume", "Select", "Set", "Static",
    "String", "Sub", "Then", "True", "Type", "Variant", "With",
];

#[derive(Debug, PartialEq, Eq)]
pub struct Procedure {
    pub name: String,
    pub kind: &'static str,
    pub line: usize,
    /// Character indices, not UTF-8 bytes (egui text cursor units).
    pub span: Range<usize>,
}

fn ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn words(line: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let start = at + line[at..].find(ident)?;
        let end = start
            + line[start..]
                .find(|c| !ident(c))
                .unwrap_or(line.len() - start);
        at = end;
        Some((start, &line[start..end]))
    })
}

/// Recognizes simple line-leading declarations, including Property accessors.
/// Skips comments, strings, End Sub and external Declare statements.
pub fn procedures(body: &str) -> Vec<Procedure> {
    let mut result = Vec::new();
    let mut offset = 0;
    for (line_no, line) in body.split_inclusive('\n').enumerate() {
        let trimmed = line.trim_start();
        let leading = line.len() - trimmed.len();
        if trimmed.starts_with(|c: char| c.is_alphabetic()) {
            let mut tokens = words(trimmed);
            let mut first = tokens.next();
            let mut previous = 0;
            while first.is_some_and(|(_, w)| {
                ["public", "private", "friend", "static"]
                    .iter()
                    .any(|m| w.eq_ignore_ascii_case(m))
            }) {
                let (p, w) = first.unwrap();
                if !trimmed[previous..p].chars().all(char::is_whitespace) {
                    first = None;
                    break;
                }
                previous = p + w.len();
                first = tokens.next();
            }
            if let Some((pos, token)) = first
                && trimmed[previous..pos].chars().all(char::is_whitespace)
            {
                let keyword = token.to_ascii_lowercase();
                let mut after = pos + token.len();
                let kind = match keyword.as_str() {
                    "sub" => Some("Sub"),
                    "function" => Some("Function"),
                    "property" => {
                        let accessor = tokens.next();
                        accessor.and_then(|(p, w)| {
                            if !trimmed[after..p].chars().all(char::is_whitespace) {
                                return None;
                            }
                            after = p + w.len();
                            match w.to_ascii_lowercase().as_str() {
                                "get" => Some("Property Get"),
                                "let" => Some("Property Let"),
                                "set" => Some("Property Set"),
                                _ => None,
                            }
                        })
                    }
                    _ => None,
                };
                if let Some(kind) = kind
                    && let Some((p, name)) = tokens.next()
                    && trimmed[after..p].chars().all(char::is_whitespace)
                    && name.starts_with(char::is_alphabetic)
                {
                    let start = offset + line[..leading + p].chars().count();
                    result.push(Procedure {
                        name: name.into(),
                        kind,
                        line: line_no + 1,
                        span: start..start + name.chars().count(),
                    });
                    if result.len() >= RESULTS_LIMIT {
                        break;
                    }
                }
            }
        }
        offset += line.chars().count();
    }
    result
}

#[derive(Debug, PartialEq, Eq)]
pub struct Hit {
    pub line: usize,
    pub span: Range<usize>,
    pub preview: String,
}

/// Literal, case-sensitive project search, with a global caller-provided hit budget.
pub fn hits(body: &str, query: &str, limit: usize) -> Vec<Hit> {
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut result = Vec::new();
    let mut prev = 0;
    let mut offset = 0;
    let mut line = 1;
    for (byte, _) in body.match_indices(query).take(limit) {
        let delta = &body[prev..byte];
        offset += delta.chars().count();
        line += delta.bytes().filter(|&b| b == b'\n').count();
        prev = byte;
        let start = body[..byte].rfind('\n').map_or(0, |p| p + 1);
        let preview = body[start..]
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .chars()
            .take(100)
            .collect();
        result.push(Hit {
            line,
            span: offset..offset + query.chars().count(),
            preview,
        });
    }
    result
}

/// A completion is restricted to the end of an identifier outside strings/comments.
pub fn prefix(body: &str, cursor: usize) -> Option<(Range<usize>, &str)> {
    let byte = body
        .char_indices()
        .nth(cursor)
        .map(|(i, _)| i)
        .or_else(|| (body.chars().count() == cursor).then_some(body.len()))?;
    if body[byte..].starts_with(ident) {
        return None;
    }
    let start = body[..byte]
        .rfind(|c| !ident(c))
        .map_or(0, |i| i + body[i..].chars().next().unwrap().len_utf8());
    if body[..start].ends_with('.') {
        return None;
    }
    let word = &body[start..byte];
    if word.chars().count() < 2 || !word.starts_with(char::is_alphabetic) {
        return None;
    }
    let line = body[..start].rsplit('\n').next().unwrap_or("");
    let mut quoted = false;
    let mut statement = true;
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '"' {
            if quoted && chars.peek().is_some_and(|(_, c)| *c == '"') {
                chars.next();
            } else {
                quoted = !quoted;
            }
            statement = false;
        } else if !quoted {
            if c == '\'' {
                return None;
            }
            if c == ':' {
                statement = true;
            } else if !c.is_whitespace() {
                if statement
                    && line[i..]
                        .get(..3)
                        .is_some_and(|s| s.eq_ignore_ascii_case("rem"))
                    && line[i + 3..].starts_with(char::is_whitespace)
                {
                    return None;
                }
                statement = false;
            }
        }
    }
    if quoted || (statement && word.eq_ignore_ascii_case("rem")) {
        return None;
    }
    Some((cursor - word.chars().count()..cursor, word))
}

pub fn suggestions<'a>(word: &str, names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let needle = word.to_lowercase();
    let mut unique = BTreeMap::new();
    for candidate in KEYWORDS.iter().copied().chain(names) {
        let key = candidate.to_lowercase();
        if key.starts_with(&needle) && key != needle {
            unique.entry(key).or_insert_with(|| candidate.to_owned());
        }
    }
    unique.into_values().take(12).collect()
}

pub fn complete(
    body: &str,
    span: Range<usize>,
    word: &str,
    candidate: &str,
    limit: usize,
) -> Option<String> {
    let (actual, current) = prefix(body, span.end)?;
    if actual != span
        || current != word
        || !candidate.to_lowercase().starts_with(&word.to_lowercase())
        || !candidate.chars().all(ident)
    {
        return None;
    }
    let start = body.char_indices().nth(span.start)?.0;
    let end = body
        .char_indices()
        .nth(span.end)
        .map_or(body.len(), |(i, _)| i);
    if body.len() - (end - start) + candidate.len() > limit {
        return None;
    }
    let mut next = body.to_owned();
    next.replace_range(start..end, candidate);
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outlines_properties_and_skips_non_declarations() {
        let body = "' Sub fake()\nPrivate Sub Тест()\r\nEnd Sub\nPublic Property Get Count() As Long\nPublic Property Let Count(v As Long)\nPrivate Declare Function Api Lib \"x\" ()\nRem Function Fake()\nMsgBox \"Sub Fake()\"\nStatic Function Calc()\n";
        let p = procedures(body);
        assert_eq!(
            p.iter()
                .map(|p| (p.kind, p.name.as_str(), p.line))
                .collect::<Vec<_>>(),
            [
                ("Sub", "Тест", 2),
                ("Property Get", "Count", 4),
                ("Property Let", "Count", 5),
                ("Function", "Calc", 9)
            ]
        );
        for p in p {
            assert_eq!(
                body.chars()
                    .skip(p.span.start)
                    .take(p.span.len())
                    .collect::<String>(),
                p.name
            );
        }
    }
    #[test]
    fn literal_search_is_unicode_safe_and_bounded() {
        let h = hits("тест x\r\nтест x x", "x", 2);
        assert_eq!(
            h.iter()
                .map(|h| (h.line, h.span.clone()))
                .collect::<Vec<_>>(),
            [(1, 5..6), (2, 13..14)]
        );
        assert!(hits("X", "x", 100).is_empty());
        assert!(hits("x", "", 100).is_empty());
    }
    #[test]
    fn completion_checks_context_and_stale_ranges() {
        let body = "Dim тест As Lo";
        let (span, word) = prefix(body, body.chars().count()).unwrap();
        assert_eq!(
            suggestions(word, ["LocalCalc", "localcalc"].into_iter()),
            ["LocalCalc", "Long", "Loop"]
        );
        assert_eq!(
            complete(body, span.clone(), word, "Long", 100).unwrap(),
            "Dim тест As Long"
        );
        assert!(complete(body, span, "Li", "Long", 100).is_none());
        for body in [
            "' Lo",
            "Rem Lo",
            "x: Rem Lo",
            "MsgBox \"Lo",
            "MsgBox \"a\"\"Lo",
        ] {
            assert!(prefix(body, body.chars().count()).is_none(), "{body}");
        }
        assert!(prefix("Long", 2).is_none());
        assert!(prefix("obj.Lo", 6).is_none());
        assert!(procedures("Public ' Sub Fake()\nPublic: Function Fake()").is_empty());
    }
}
