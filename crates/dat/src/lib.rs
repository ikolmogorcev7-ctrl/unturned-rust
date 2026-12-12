//! Text .dat reader derived from U3 SDK c8f74c43e229e0510f246b17c0650c050ae0d203.
//! Sources: Assets/Runtime/UnturnedDat/{DatTokenizer,DatParser,DatDictionary,DatList}.cs.
//! Copyright (c) 2026 Smartly Dressed Games Ltd.; see repository LICENSE.txt and
//! THIRDPARTYNOTICES.txt. This crate has no Unity or C# runtime dependency.
//!
//! Implements the SDK's default (non-metadata) grammar. ASCII dictionary keys
//! have ordinal case-insensitive lookup. Non-ASCII keys produce an explicit
//! unsupported-key diagnostic: full .NET Unicode OrdinalIgnoreCase is not yet
//! implemented. Unicode string values are supported. This does not read binary
//! map .dat files, Unity bundles, typed asset definitions or editable metadata.
//!
//! `parse` rejects every diagnostic. `parse_report` retains SDK-style recovery
//! (including last-value-wins duplicates and preserved invalid escapes), with
//! diagnostics. Input/depth/token/node/diagnostic limits always return Err.

use serde::Serialize;
use std::{collections::HashMap, fmt};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Document {
    pub root: Dictionary,
}

impl Document {
    /// Includes the root dictionary itself.
    pub fn node_count(&self) -> usize {
        1 + self
            .root
            .entries()
            .map(|(_, value)| value.node_count())
            .sum::<usize>()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Dictionary {
    entries: Vec<Entry>,
    #[serde(skip)]
    index: HashMap<String, usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct Entry {
    key: String,
    value: Value,
}

impl Dictionary {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.index
            .get(&key.to_ascii_lowercase())
            .map(|index| &self.entries[*index].value)
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Value::as_str)
    }

    pub fn entries(&self) -> impl ExactSizeIterator<Item = (&str, &Value)> {
        self.entries
            .iter()
            .map(|entry| (entry.key.as_str(), &entry.value))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Replacement retains the first spelling/order of the key, like SDK's
    /// Dictionary<string, IDatNode> indexer with OrdinalIgnoreCase comparer.
    fn insert(&mut self, key: String, value: Value) -> bool {
        let folded = key.to_ascii_lowercase();
        if let Some(index) = self.index.get(&folded) {
            self.entries[*index].value = value;
            true
        } else {
            self.index.insert(folded, self.entries.len());
            self.entries.push(Entry { key, value });
            false
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Value {
    /// SDK DatValue(null), distinct from an explicitly quoted empty string.
    Flag,
    String(String),
    Object(Dictionary),
    List(Vec<Value>),
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        if let Self::String(value) = self {
            Some(value)
        } else {
            None
        }
    }
    pub fn as_object(&self) -> Option<&Dictionary> {
        if let Self::Object(value) = self {
            Some(value)
        } else {
            None
        }
    }
    pub fn as_list(&self) -> Option<&[Value]> {
        if let Self::List(value) = self {
            Some(value)
        } else {
            None
        }
    }
    pub fn node_count(&self) -> usize {
        1 + match self {
            Self::Object(dictionary) => dictionary.entries().map(|(_, v)| v.node_count()).sum(),
            Self::List(list) => list.iter().map(Value::node_count).sum(),
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    InvalidInput,
    UnsupportedKey,
    InvalidEscape,
    MissingQuote,
    UnexpectedClose,
    MissingClose,
    DuplicateKey,
    LimitExceeded,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ParseError {
    pub kind: ErrorKind,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.message)
    }
}
impl std::error::Error for ParseError {}

#[derive(Clone, Debug, Serialize)]
pub struct ParseReport {
    pub document: Document,
    pub diagnostics: Vec<ParseError>,
}

#[derive(Clone, Copy, Debug)]
pub struct ParseOptions {
    pub max_input_bytes: usize,
    /// Number of nested containers below the root; hard ceiling is 128.
    pub max_depth: usize,
    pub max_tokens: usize,
    pub max_nodes: usize,
    pub max_diagnostics: usize,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            max_input_bytes: 8 * 1024 * 1024,
            max_depth: 128,
            max_tokens: 300_000,
            max_nodes: 100_000,
            max_diagnostics: 256,
        }
    }
}

pub fn parse(input: &str) -> Result<Document, ParseError> {
    parse_with_options(input, ParseOptions::default())
}

pub fn parse_with_options(input: &str, options: ParseOptions) -> Result<Document, ParseError> {
    let report = parse_report_with_options(input, options)?;
    if let Some(error) = report.diagnostics.into_iter().next() {
        Err(error)
    } else {
        Ok(report.document)
    }
}

pub fn parse_report(input: &str) -> Result<ParseReport, ParseError> {
    parse_report_with_options(input, ParseOptions::default())
}

pub fn parse_report_with_options(
    input: &str,
    options: ParseOptions,
) -> Result<ParseReport, ParseError> {
    let start = Location { line: 1, column: 1 };
    if input.len() > options.max_input_bytes {
        return Err(start.error(ErrorKind::LimitExceeded, "input byte limit exceeded"));
    }
    if options.max_depth > 128 || options.max_nodes == 0 || options.max_diagnostics == 0 {
        return Err(start.error(
            ErrorKind::LimitExceeded,
            "invalid parser limits (depth must be <=128, nodes and diagnostics nonzero)",
        ));
    }
    // Rust receives UTF-8 text. NUL is rejected to avoid presenting common
    // binary map data as a successfully parsed text resource.
    if let Some(index) = input.find('\0') {
        let mut cursor = Cursor::new(input);
        while cursor.byte_offset < index {
            cursor.advance();
        }
        return Err(cursor.location.error(
            ErrorKind::InvalidInput,
            "NUL byte is not supported in text .dat data",
        ));
    }
    let mut lexer = Lexer::new(input, options);
    lexer.tokenize()?;
    let eof = lexer.cursor.location;
    let mut parser = Parser {
        tokens: lexer.tokens,
        offset: 0,
        diagnostics: lexer.diagnostics,
        options,
        nodes: 1,
        eof,
    };
    let root = parser.dictionary(None, 0)?;
    Ok(ParseReport {
        document: Document { root },
        diagnostics: parser.diagnostics,
    })
}

#[derive(Clone, Copy, Debug)]
struct Location {
    line: usize,
    column: usize,
}

impl Location {
    fn error(self, kind: ErrorKind, message: impl Into<String>) -> ParseError {
        ParseError {
            kind,
            line: self.line,
            column: self.column,
            message: message.into(),
        }
    }
}

struct Cursor<'a> {
    remaining: std::str::Chars<'a>,
    current: Option<char>,
    location: Location,
    byte_offset: usize,
    previous_cr: bool,
}

impl<'a> Cursor<'a> {
    fn new(input: &'a str) -> Self {
        let mut remaining = input.chars();
        let current = remaining.next();
        Self {
            remaining,
            current,
            location: Location { line: 1, column: 1 },
            byte_offset: 0,
            previous_cr: false,
        }
    }
    fn advance(&mut self) {
        if let Some(ch) = self.current {
            self.byte_offset += ch.len_utf8();
            match ch {
                '\r' => {
                    self.location.line += 1;
                    self.location.column = 1;
                }
                '\n' if self.previous_cr => {}
                '\n' => {
                    self.location.line += 1;
                    self.location.column = 1;
                }
                _ => self.location.column += 1,
            }
            self.previous_cr = ch == '\r';
            self.current = self.remaining.next();
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TokenKind {
    Key,
    String,
    LineBreak,
    OpenObject,
    CloseObject,
    OpenList,
    CloseList,
}

struct Token {
    kind: TokenKind,
    text: String,
    location: Location,
}

struct Lexer<'a> {
    cursor: Cursor<'a>,
    tokens: Vec<Token>,
    /// false = dictionary, true = list; empty means root dictionary.
    contexts: Vec<bool>,
    diagnostics: Vec<ParseError>,
    options: ParseOptions,
}

impl<'a> Lexer<'a> {
    fn new(input: &'a str, options: ParseOptions) -> Self {
        let input = input
            .strip_prefix('\u{feff}')
            .or_else(|| input.strip_prefix("\u{ef}\u{bb}\u{bf}"))
            .unwrap_or(input);
        Self {
            cursor: Cursor::new(input),
            tokens: Vec::new(),
            contexts: Vec::new(),
            diagnostics: Vec::new(),
            options,
        }
    }

    fn emit(
        &mut self,
        kind: TokenKind,
        text: String,
        location: Location,
    ) -> Result<(), ParseError> {
        if self.tokens.len() >= self.options.max_tokens {
            return Err(location.error(ErrorKind::LimitExceeded, "token limit exceeded"));
        }
        self.tokens.push(Token {
            kind,
            text,
            location,
        });
        Ok(())
    }

    fn diagnose(&mut self, error: ParseError) -> Result<(), ParseError> {
        push_diagnostic(&mut self.diagnostics, error, self.options.max_diagnostics)
    }

    fn tokenize(&mut self) -> Result<(), ParseError> {
        while let Some(ch) = self.cursor.current {
            let location = self.cursor.location;
            match ch {
                '/' => {
                    // SDK skips from any slash at token boundary, not just //.
                    while self.cursor.current.is_some_and(|c| c != '\r' && c != '\n') {
                        self.cursor.advance();
                    }
                }
                '\r' | '\n' => {
                    self.cursor.advance();
                    if ch == '\r' && self.cursor.current == Some('\n') {
                        self.cursor.advance();
                    }
                    self.emit(TokenKind::LineBreak, String::new(), location)?;
                }
                '{' | '[' => {
                    if self.contexts.len() >= self.options.max_depth {
                        return Err(location
                            .error(ErrorKind::LimitExceeded, "nesting depth limit exceeded"));
                    }
                    self.contexts.push(ch == '[');
                    self.emit(
                        if ch == '[' {
                            TokenKind::OpenList
                        } else {
                            TokenKind::OpenObject
                        },
                        String::new(),
                        location,
                    )?;
                    self.cursor.advance();
                    self.skip_one_comma();
                }
                '}' | ']' => {
                    if self.contexts.last() == Some(&(ch == ']')) {
                        self.contexts.pop();
                    } else {
                        self.diagnose(location.error(
                            ErrorKind::UnexpectedClose,
                            format!("unexpected closing '{ch}'"),
                        ))?;
                    }
                    self.emit(
                        if ch == ']' {
                            TokenKind::CloseList
                        } else {
                            TokenKind::CloseObject
                        },
                        String::new(),
                        location,
                    )?;
                    self.cursor.advance();
                    self.skip_one_comma();
                }
                c if c.is_whitespace() => self.cursor.advance(),
                _ if !self.contexts.last().copied().unwrap_or(false) => {
                    self.read_key()?;
                    while matches!(self.cursor.current, Some(' ' | '\t')) {
                        self.cursor.advance();
                    }
                    if self.cursor.current.is_some_and(|c| !c.is_whitespace()) {
                        self.read_string()?;
                    }
                }
                _ => self.read_string()?,
            }
        }
        Ok(())
    }

    fn skip_one_comma(&mut self) {
        if self.cursor.current == Some(',') {
            self.cursor.advance();
        }
    }

    fn read_key(&mut self) -> Result<(), ParseError> {
        if self.cursor.current == Some('"') {
            self.read_quoted(TokenKind::Key)
        } else {
            let location = self.cursor.location;
            let mut text = String::new();
            while let Some(ch) = self.cursor.current.filter(|c| !c.is_whitespace()) {
                text.push(ch);
                self.cursor.advance();
            }
            self.emit(TokenKind::Key, text, location)
        }
    }

    fn read_quoted(&mut self, kind: TokenKind) -> Result<(), ParseError> {
        let opening = self.cursor.location;
        self.cursor.advance();
        let mut text = String::new();
        let mut closed = false;
        while let Some(ch) = self.cursor.current {
            if ch == '"' {
                self.cursor.advance();
                closed = true;
                break;
            }
            if ch == '\\' {
                self.cursor.advance();
                if let Some(escaped) = self.cursor.current {
                    self.append_escaped(&mut text, escaped, true)?;
                    self.cursor.advance();
                }
            } else {
                text.push(ch);
                self.cursor.advance();
            }
        }
        if !closed {
            self.diagnose(
                opening.error(ErrorKind::MissingQuote, "missing closing quotation mark"),
            )?;
        }
        self.emit(kind, text, opening)?;
        self.skip_one_comma();
        Ok(())
    }

    fn append_escaped(
        &mut self,
        text: &mut String,
        escaped: char,
        quoted: bool,
    ) -> Result<(), ParseError> {
        match escaped {
            'n' => text.push('\n'),
            't' => text.push('\t'),
            '\\' => text.push('\\'),
            '"' if quoted => text.push('"'),
            other => {
                text.push('\\');
                text.push(other);
                self.diagnose(self.cursor.location.error(
                    ErrorKind::InvalidEscape,
                    format!(
                        "unrecognized escape sequence \\{other}; use forward slash for file paths"
                    ),
                ))?;
            }
        }
        Ok(())
    }

    fn read_string(&mut self) -> Result<(), ParseError> {
        if self.cursor.current == Some('"') {
            return self.read_quoted(TokenKind::String);
        }
        let opening = self.cursor.location;
        let mut text = String::new();
        while let Some(ch) = self.cursor.current {
            if ch == '\r' || ch == '\n' {
                break;
            }
            if ch == '\\' {
                self.cursor.advance();
                if let Some(escaped) = self.cursor.current {
                    self.append_escaped(&mut text, escaped, false)?;
                    self.cursor.advance();
                }
                // A dangling backslash is dropped, matching SDK tokenizer.
            } else {
                text.push(ch);
                self.cursor.advance();
            }
        }
        self.emit(TokenKind::String, text, opening)
    }
}

struct Parser {
    tokens: Vec<Token>,
    offset: usize,
    diagnostics: Vec<ParseError>,
    options: ParseOptions,
    nodes: usize,
    eof: Location,
}

impl Parser {
    fn kind(&self) -> Option<TokenKind> {
        self.tokens.get(self.offset).map(|token| token.kind)
    }
    fn location(&self) -> Location {
        self.tokens
            .get(self.offset)
            .map_or(self.eof, |token| token.location)
    }
    fn diagnose(&mut self, error: ParseError) -> Result<(), ParseError> {
        push_diagnostic(&mut self.diagnostics, error, self.options.max_diagnostics)
    }
    fn node(&mut self) -> Result<(), ParseError> {
        if self.nodes >= self.options.max_nodes {
            return Err(self
                .location()
                .error(ErrorKind::LimitExceeded, "node limit exceeded"));
        }
        self.nodes += 1;
        Ok(())
    }
    fn dictionary(
        &mut self,
        opening: Option<Location>,
        depth: usize,
    ) -> Result<Dictionary, ParseError> {
        let mut dictionary = Dictionary::default();
        while let Some(kind) = self.kind() {
            match kind {
                TokenKind::CloseObject if opening.is_some() => {
                    self.offset += 1;
                    return Ok(dictionary);
                }
                TokenKind::Key => {
                    let location = self.location();
                    let key = std::mem::take(&mut self.tokens[self.offset].text);
                    if !key.is_ascii() {
                        self.diagnose(location.error(
                            ErrorKind::UnsupportedKey,
                            "non-ASCII key: full .NET Unicode OrdinalIgnoreCase is not implemented",
                        ))?;
                    }
                    self.offset += 1;
                    let value = self.dictionary_value(depth)?;
                    if dictionary.insert(key.clone(), value) {
                        self.diagnose(location.error(
                            ErrorKind::DuplicateKey,
                            format!("duplicate key \"{key}\" replaces its previous value"),
                        ))?;
                    }
                }
                _ => self.offset += 1, // SDK ignores unattached tokens here.
            }
        }
        if let Some(location) = opening {
            self.diagnose(location.error(
                ErrorKind::MissingClose,
                "missing closing '}' for dictionary",
            ))?;
        }
        Ok(dictionary)
    }

    fn dictionary_value(&mut self, depth: usize) -> Result<Value, ParseError> {
        let scalar = if self.kind() == Some(TokenKind::String) {
            let text = std::mem::take(&mut self.tokens[self.offset].text);
            self.offset += 1;
            Some(text)
        } else {
            None
        };
        // SDK only advances ONE line break before checking the container. A
        // next-line container overrides even an explicitly assigned scalar.
        if self.kind() == Some(TokenKind::LineBreak) {
            self.offset += 1;
        }
        match self.kind() {
            Some(TokenKind::OpenObject) => self.container(false, depth + 1),
            Some(TokenKind::OpenList) => self.container(true, depth + 1),
            _ => {
                self.node()?;
                Ok(scalar.map_or(Value::Flag, Value::String))
            }
        }
    }

    fn container(&mut self, list: bool, depth: usize) -> Result<Value, ParseError> {
        if depth > self.options.max_depth {
            return Err(self
                .location()
                .error(ErrorKind::LimitExceeded, "nesting depth limit exceeded"));
        }
        self.node()?;
        let opening = self.location();
        self.offset += 1;
        if !list {
            return Ok(Value::Object(self.dictionary(Some(opening), depth)?));
        }
        let mut values = Vec::new();
        while let Some(kind) = self.kind() {
            match kind {
                TokenKind::CloseList => {
                    self.offset += 1;
                    return Ok(Value::List(values));
                }
                TokenKind::OpenObject => values.push(self.container(false, depth + 1)?),
                TokenKind::OpenList => values.push(self.container(true, depth + 1)?),
                TokenKind::String => {
                    self.node()?;
                    values.push(Value::String(std::mem::take(
                        &mut self.tokens[self.offset].text,
                    )));
                    self.offset += 1;
                }
                _ => self.offset += 1,
            }
        }
        self.diagnose(opening.error(ErrorKind::MissingClose, "missing closing ']' for list"))?;
        Ok(Value::List(values))
    }
}

fn push_diagnostic(
    diagnostics: &mut Vec<ParseError>,
    error: ParseError,
    limit: usize,
) -> Result<(), ParseError> {
    if diagnostics.len() >= limit {
        return Err(Location {
            line: error.line,
            column: error.column,
        }
        .error(ErrorKind::LimitExceeded, "diagnostic limit exceeded"));
    }
    diagnostics.push(error);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_empty_strings_case_and_order_are_distinct() {
        let document = parse("Flag\nEmpty \"\"\nType Item\n").unwrap();
        assert_eq!(document.root.get("FLAG"), Some(&Value::Flag));
        assert_eq!(document.root.get_str("empty"), Some(""));
        assert_eq!(document.root.get_str("type"), Some("Item"));
        assert_eq!(
            document
                .root
                .entries()
                .map(|(key, _)| key)
                .collect::<Vec<_>>(),
            ["Flag", "Empty", "Type"]
        );
        assert_eq!(document.node_count(), 4);
    }

    #[test]
    fn sdk_rest_of_line_and_same_line_brackets_remain_strings() {
        for value in ["value  ", "value //comment", "{ }", "[]", "a,b,"] {
            let document = parse(&format!("key {value}\n")).unwrap();
            assert_eq!(document.root.get_str("key"), Some(value));
        }
    }

    #[test]
    fn next_line_container_overrides_scalar_but_blank_line_breaks_attachment() {
        let doc = parse("key ignored\n{\ninner yes\n}\n").unwrap();
        assert_eq!(
            doc.root
                .get("key")
                .unwrap()
                .as_object()
                .unwrap()
                .get_str("inner"),
            Some("yes")
        );
        let doc = parse("key ignored\n\n{\ninner yes\n}\n").unwrap();
        assert_eq!(doc.root.get_str("key"), Some("ignored"));
        assert_eq!(doc.root.get_str("inner"), Some("yes"));
    }

    #[test]
    fn quoted_values_support_comments_multiline_unicode_and_escapes() {
        let doc = parse(
            "/ skipped\nkey \"Привет\\nline\\t\\\\\\\"\" //comment\n\"multi\nkey\" \"one\r\ntwo\"\n",
        );
        // Non-ASCII values are supported. The multiline ASCII key is also valid.
        let doc = doc.unwrap();
        assert_eq!(doc.root.get_str("key"), Some("Привет\nline\t\\\""));
        assert_eq!(doc.root.get_str("multi\nkey"), Some("one\r\ntwo"));
    }

    #[test]
    fn nested_lists_and_objects_with_optional_post_quote_commas() {
        let doc = parse(
            "\"Asset\",\n{,\n\"Array\",\n[,\n{,\n\"A\" \"3\",\n},\n[\n\"four\",\n],\n],\n},\n",
        )
        .unwrap();
        let asset = doc.root.get("asset").unwrap().as_object().unwrap();
        let list = asset.get("array").unwrap().as_list().unwrap();
        assert_eq!(list[0].as_object().unwrap().get_str("a"), Some("3"));
        assert_eq!(list[1].as_list().unwrap()[0].as_str(), Some("four"));
        assert_eq!(doc.node_count(), 7);
    }

    #[test]
    fn duplicate_recovery_preserves_key_spelling_and_last_value() {
        assert!(parse("Type first\ntYPE second").is_err());
        let report = parse_report("Type first\ntYPE second").unwrap();
        assert_eq!(report.document.root.get_str("TYPE"), Some("second"));
        assert_eq!(report.document.root.entries().next().unwrap().0, "Type");
        assert_eq!(report.diagnostics[0].kind, ErrorKind::DuplicateKey);
        assert_eq!(
            (report.diagnostics[0].line, report.diagnostics[0].column),
            (2, 1)
        );
    }

    #[test]
    fn invalid_escape_recovery_keeps_backslash_and_trailing_one_is_dropped() {
        for input in ["key path\\of\\asset", "key \"path\\of\\asset\""] {
            let report = parse_report(input).unwrap();
            assert_eq!(report.document.root.get_str("key"), Some("path\\of\\asset"));
            assert_eq!(report.diagnostics.len(), 2);
            assert!(parse(input).is_err());
        }
        assert_eq!(
            parse("key value\\").unwrap().root.get_str("key"),
            Some("value")
        );
    }

    #[test]
    fn errors_report_physical_lines_for_all_line_endings() {
        for newline in ["\n", "\r", "\r\n"] {
            let error = parse(&format!("{newline}{newline}  \"unterminated")).unwrap_err();
            assert_eq!(error.kind, ErrorKind::MissingQuote);
            assert_eq!((error.line, error.column), (3, 3));
        }
        assert_eq!(
            parse("list\n[\nvalue\n").unwrap_err().kind,
            ErrorKind::MissingClose
        );
        assert_eq!(parse("}\n").unwrap_err().kind, ErrorKind::UnexpectedClose);
    }

    #[test]
    fn accepts_utf8_bom_and_sdk_mojibake_bom() {
        for bom in ["\u{feff}", "\u{ef}\u{bb}\u{bf}"] {
            assert_eq!(
                parse(&format!("{bom}Type Item"))
                    .unwrap()
                    .root
                    .get_str("Type"),
                Some("Item")
            );
        }
    }

    #[test]
    fn input_limits_and_nonascii_key_support_are_explicit() {
        let error = parse_with_options(
            "key value",
            ParseOptions {
                max_input_bytes: 2,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(error.kind, ErrorKind::LimitExceeded);
        assert_eq!(
            parse("Type Item\n\0").unwrap_err().kind,
            ErrorKind::InvalidInput
        );
        let error = parse("\"ключ\" value").unwrap_err();
        assert_eq!(error.kind, ErrorKind::UnsupportedKey);
    }

    #[test]
    fn depth_node_token_and_diagnostic_budgets_are_enforced() {
        let error = parse_with_options(
            "a\n[\n[\n]\n]\n",
            ParseOptions {
                max_depth: 1,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(error.kind, ErrorKind::LimitExceeded);
        let error = parse_with_options(
            "a\nb",
            ParseOptions {
                max_nodes: 2,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(error.kind, ErrorKind::LimitExceeded);
        let error = parse_with_options(
            "a b",
            ParseOptions {
                max_tokens: 1,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(error.kind, ErrorKind::LimitExceeded);
        let error = parse_report_with_options(
            "a \\x\\y",
            ParseOptions {
                max_diagnostics: 1,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(error.kind, ErrorKind::LimitExceeded);
    }

    #[test]
    fn maximum_supported_depth_parses_and_one_more_is_rejected() {
        let nested = |depth| format!("root\n{}{}", "[\n".repeat(depth), "]\n".repeat(depth));
        let document = parse(&nested(128)).unwrap();
        assert_eq!(document.node_count(), 129);
        assert_eq!(
            parse(&nested(129)).unwrap_err().kind,
            ErrorKind::LimitExceeded
        );
        assert_eq!(
            parse_with_options(
                "",
                ParseOptions {
                    max_depth: 129,
                    ..Default::default()
                }
            )
            .unwrap_err()
            .kind,
            ErrorKind::LimitExceeded
        );
    }

    #[test]
    fn malformed_structural_context_reports_errors_without_hanging() {
        for input in ["root\n[\n}\n", "root\n{\n]\n", "root\n[\n[\n", "]\n}\n"] {
            let report = parse_report(input).unwrap();
            assert!(!report.diagnostics.is_empty());
            assert!(parse(input).is_err());
        }
        // A recovery diagnostic flood is itself bounded, even with no values.
        let error =
            parse_report_with_options(&"]\n".repeat(300), ParseOptions::default()).unwrap_err();
        assert_eq!(error.kind, ErrorKind::LimitExceeded);
    }
}
