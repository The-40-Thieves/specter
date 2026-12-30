//! Plain JSON and RFC 8785 canonical bytes for caravanserai (spec/v1.md section 3).
//!
//! * [`parse`] reads raw bytes and refuses anything that is not plain JSON
//!   except the integer range: bad syntax, invalid UTF-8, duplicate member
//!   names, lone surrogates, nesting deeper than [`MAX_DEPTH`] and numbers
//!   that overflow to infinity.
//! * [`check_plain`] adds the integer range rule (and re-checks depth,
//!   duplicates and finiteness for values built in code).
//! * [`parse_plain`] is both, which is what a host runs on raw input.
//! * [`parse_bounded`] is [`parse`] for input with a size limit: it stops once
//!   the canonical form has to exceed the limit.
//! * [`canonicalize`] produces the RFC 8785 (JCS) serialization.
//!
//! No dependencies. Conformance is checked against the shared vectors in
//! `spec/vectors` (THE-1932).

#![forbid(unsafe_code)]

use std::cmp::Ordering;
use std::collections::HashSet;
use std::fmt::Write as _;

/// Deepest allowed nesting. The outermost object or array is depth 1.
pub const MAX_DEPTH: usize = 32;

/// 2^53 - 1. Numbers with no fractional part must lie within plus or minus this.
pub const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// A JSON value. Objects keep members in input order; canonicalization sorts them.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

/// Why input is not plain JSON. Every reason is the wire error `not_plain_json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Syntax,
    InvalidUtf8,
    DuplicateName,
    LoneSurrogate,
    TooDeep,
    NotFinite,
    IntegerOutOfRange,
}

impl Refusal {
    /// The reason string used in `spec/vectors/plain.json`.
    pub fn as_str(self) -> &'static str {
        match self {
            Refusal::Syntax => "syntax",
            Refusal::InvalidUtf8 => "invalid_utf8",
            Refusal::DuplicateName => "duplicate_name",
            Refusal::LoneSurrogate => "lone_surrogate",
            Refusal::TooDeep => "too_deep",
            Refusal::NotFinite => "not_finite",
            Refusal::IntegerOutOfRange => "integer_out_of_range",
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::error::Error for Refusal {}

/// Parse raw JSON bytes, then apply [`check_plain`].
pub fn parse_plain(bytes: &[u8]) -> Result<Value, Refusal> {
    parse_plain_within(bytes, MAX_DEPTH)
}

/// [`parse_plain`] with another nesting limit, for a container that wraps
/// plain JSON in a few levels of its own (a federation frame, section 3.1).
pub fn parse_plain_within(bytes: &[u8], max_depth: usize) -> Result<Value, Refusal> {
    let v = parse_within(bytes, max_depth)?;
    check(&v, 1, max_depth)?;
    Ok(v)
}

/// Parse raw JSON bytes (RFC 8259 grammar, UTF-8, no byte order mark).
/// Does not apply the integer range rule; see [`parse_plain`].
pub fn parse(bytes: &[u8]) -> Result<Value, Refusal> {
    parse_within(bytes, MAX_DEPTH)
}

/// Why [`parse_bounded`] gave no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bounded {
    /// Not plain JSON, found before the limit was reached.
    NotPlain(Refusal),
    /// The value's canonical form has to be longer than the limit.
    TooLarge,
}

/// [`parse`], giving up as soon as the canonical form of what was read has to
/// exceed `max_canonical` bytes. A value holds many times its text in memory,
/// so a limit checked only after parsing does not bound the memory used.
///
/// Whitespace and escapes that canonicalization drops do not count, so any
/// text whose canonical form fits is parsed. A fault before the point where
/// the limit is passed is reported as that fault, the integer range rule
/// included; [`check_plain`] still applies to a returned value.
pub fn parse_bounded(bytes: &[u8], max_canonical: usize) -> Result<Value, Bounded> {
    let text = std::str::from_utf8(bytes).map_err(|_| Bounded::NotPlain(Refusal::InvalidUtf8))?;
    let mut p = Parser::new(text, MAX_DEPTH);
    p.left = Some(max_canonical);
    p.document().map_err(|e| match (p.over, p.out_of_range) {
        (true, false) => Bounded::TooLarge,
        (true, true) => Bounded::NotPlain(Refusal::IntegerOutOfRange),
        (false, _) => Bounded::NotPlain(e),
    })
}

fn parse_within(bytes: &[u8], max: usize) -> Result<Value, Refusal> {
    let text = std::str::from_utf8(bytes).map_err(|_| Refusal::InvalidUtf8)?;
    Parser::new(text, max).document()
}

struct Parser<'a> {
    s: &'a [u8],
    text: &'a str,
    i: usize,
    /// Deepest allowed nesting.
    max: usize,
    /// Canonical bytes the rest of the value may still take, when bounded.
    left: Option<usize>,
    /// The value passed its bound: the error that ended the parse is not a
    /// fault of the input.
    over: bool,
    /// A bounded parse read an integer outside the safe range.
    out_of_range: bool,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str, max: usize) -> Self {
        Parser {
            s: text.as_bytes(),
            text,
            i: 0,
            max,
            left: None,
            over: false,
            out_of_range: false,
        }
    }

    fn document(&mut self) -> Result<Value, Refusal> {
        self.ws();
        let v = self.value(1)?;
        self.ws();
        if self.i != self.s.len() {
            return Err(Refusal::Syntax);
        }
        Ok(v)
    }

    /// Count `n` canonical bytes of what was just read. Past the bound the
    /// parse ends; `over` tells [`parse_bounded`] why.
    fn spend(&mut self, n: usize) -> Result<(), Refusal> {
        if let Some(left) = &mut self.left {
            match left.checked_sub(n) {
                Some(rest) => *left = rest,
                None => {
                    self.over = true;
                    return Err(Refusal::Syntax);
                }
            }
        }
        Ok(())
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn eat(&mut self, b: u8) -> Result<(), Refusal> {
        if self.peek() == Some(b) {
            self.i += 1;
            Ok(())
        } else {
            Err(Refusal::Syntax)
        }
    }

    fn lit(&mut self, word: &[u8], v: Value) -> Result<Value, Refusal> {
        if self.s[self.i..].starts_with(word) {
            self.i += word.len();
            self.spend(word.len())?;
            Ok(v)
        } else {
            Err(Refusal::Syntax)
        }
    }

    /// `depth` is the depth a container starting here would have.
    fn value(&mut self, depth: usize) -> Result<Value, Refusal> {
        match self.peek().ok_or(Refusal::Syntax)? {
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => Ok(Value::String(self.string()?)),
            b't' => self.lit(b"true", Value::Bool(true)),
            b'f' => self.lit(b"false", Value::Bool(false)),
            b'n' => self.lit(b"null", Value::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(Refusal::Syntax),
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value, Refusal> {
        if depth > self.max {
            return Err(Refusal::TooDeep);
        }
        self.i += 1;
        self.spend(2)?; // both brackets
        let mut items = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            return Ok(Value::Array(items));
        }
        loop {
            self.ws();
            items.push(self.value(depth + 1)?);
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                    self.spend(1)?;
                }
                Some(b']') => {
                    self.i += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(Refusal::Syntax),
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, Refusal> {
        if depth > self.max {
            return Err(Refusal::TooDeep);
        }
        self.i += 1;
        self.spend(2)?; // both braces
        let mut members = Vec::new();
        let mut names = HashSet::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Ok(Value::Object(members));
        }
        loop {
            self.ws();
            if self.peek() != Some(b'"') {
                return Err(Refusal::Syntax);
            }
            let name = self.string()?;
            if !names.insert(name.clone()) {
                return Err(Refusal::DuplicateName);
            }
            self.ws();
            self.eat(b':')?;
            self.spend(1)?;
            self.ws();
            let v = self.value(depth + 1)?;
            members.push((name, v));
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                    self.spend(1)?;
                }
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Value::Object(members));
                }
                _ => return Err(Refusal::Syntax),
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, Refusal> {
        let h = self.s.get(self.i..self.i + 4).ok_or(Refusal::Syntax)?;
        let mut n = 0u32;
        for &c in h {
            n = n * 16 + (c as char).to_digit(16).ok_or(Refusal::Syntax)?;
        }
        self.i += 4;
        Ok(n)
    }

    fn string(&mut self) -> Result<String, Refusal> {
        self.i += 1; // opening quote
        self.spend(2)?; // both quotes
        let mut out = String::new();
        loop {
            let start = self.i;
            while let Some(c) = self.peek() {
                if c == b'"' || c == b'\\' || c < 0x20 {
                    break;
                }
                self.i += 1;
            }
            self.spend(self.i - start)?;
            out.push_str(&self.text[start..self.i]);
            match self.peek().ok_or(Refusal::Syntax)? {
                b'"' => {
                    self.i += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.i += 1;
                    let e = self.peek().ok_or(Refusal::Syntax)?;
                    self.i += 1;
                    let c = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let u = self.hex4()?;
                            let c = match u {
                                0xD800..=0xDBFF => {
                                    if !self.s[self.i..].starts_with(b"\\u") {
                                        return Err(Refusal::LoneSurrogate);
                                    }
                                    self.i += 2;
                                    let lo = self.hex4()?;
                                    if !(0xDC00..=0xDFFF).contains(&lo) {
                                        return Err(Refusal::LoneSurrogate);
                                    }
                                    0x10000 + ((u - 0xD800) << 10) + (lo - 0xDC00)
                                }
                                0xDC00..=0xDFFF => return Err(Refusal::LoneSurrogate),
                                _ => u,
                            };
                            char::from_u32(c).ok_or(Refusal::LoneSurrogate)?
                        }
                        _ => return Err(Refusal::Syntax),
                    };
                    self.spend(escaped_len(c))?;
                    out.push(c);
                }
                _ => return Err(Refusal::Syntax), // raw control character
            }
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.i;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.i += 1;
        }
        self.i - start
    }

    fn number(&mut self) -> Result<Value, Refusal> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.i += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(Refusal::Syntax);
                }
            }
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return Err(Refusal::Syntax),
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            if self.digits() == 0 {
                return Err(Refusal::Syntax);
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if self.digits() == 0 {
                return Err(Refusal::Syntax);
            }
        }
        // Rust's float parsing is correctly rounded, as RFC 8785 requires of the input side.
        let x: f64 = self.text[start..self.i]
            .parse()
            .map_err(|_| Refusal::Syntax)?;
        if !x.is_finite() {
            return Err(Refusal::NotFinite);
        }
        if self.left.is_some() {
            let whole = x.fract() == 0.0;
            self.out_of_range |= whole && x.abs() > MAX_SAFE_INTEGER;
            // A safe integer is written as its digits; only others need the
            // full number form to be measured.
            let len = if whole && x.abs() <= MAX_SAFE_INTEGER {
                (x as i64).to_string().len()
            } else {
                format_number(x).map_or(1, |s| s.len())
            };
            self.spend(len)?;
        }
        Ok(Value::Number(x))
    }
}

/// The rules of spec/v1.md section 3.1 that a parsed value can still break:
/// integer range, finiteness, depth and duplicate names. Lone surrogates
/// cannot occur in a Rust `String`.
pub fn check_plain(v: &Value) -> Result<(), Refusal> {
    check(v, 1, MAX_DEPTH)
}

fn check(v: &Value, depth: usize, max: usize) -> Result<(), Refusal> {
    match v {
        Value::Number(x) => {
            if !x.is_finite() {
                Err(Refusal::NotFinite)
            } else if x.fract() == 0.0 && x.abs() > MAX_SAFE_INTEGER {
                Err(Refusal::IntegerOutOfRange)
            } else {
                Ok(())
            }
        }
        Value::Array(items) => {
            if depth > max {
                return Err(Refusal::TooDeep);
            }
            items.iter().try_for_each(|i| check(i, depth + 1, max))
        }
        Value::Object(members) => {
            if depth > max {
                return Err(Refusal::TooDeep);
            }
            let mut names = HashSet::new();
            for (k, v) in members {
                if !names.insert(k.as_str()) {
                    return Err(Refusal::DuplicateName);
                }
                check(v, depth + 1, max)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// RFC 8785 canonical serialization. Fails only on a non-finite number or a
/// duplicate member name, neither of which [`parse`] can produce.
pub fn canonicalize(v: &Value) -> Result<String, Refusal> {
    let mut out = String::new();
    write_value(v, &mut out)?;
    Ok(out)
}

fn write_value(v: &Value, out: &mut String) -> Result<(), Refusal> {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(x) => out.push_str(&format_number(*x).ok_or(Refusal::NotFinite)?),
        Value::String(s) => write_string(s, out),
        Value::Array(items) => {
            out.push('[');
            for (n, item) in items.iter().enumerate() {
                if n > 0 {
                    out.push(',');
                }
                write_value(item, out)?;
            }
            out.push(']');
        }
        Value::Object(members) => {
            let mut sorted: Vec<&(String, Value)> = members.iter().collect();
            sorted.sort_by(|a, b| utf16_cmp(&a.0, &b.0));
            if sorted.windows(2).any(|w| w[0].0 == w[1].0) {
                return Err(Refusal::DuplicateName);
            }
            out.push('{');
            for (n, (k, v)) in sorted.into_iter().enumerate() {
                if n > 0 {
                    out.push(',');
                }
                write_string(k, out);
                out.push(':');
                write_value(v, out)?;
            }
            out.push('}');
        }
    }
    Ok(())
}

/// Member name order: UTF-16 code units, as RFC 8785 section 3.2.3 requires.
pub fn utf16_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

fn write_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// The bytes `write_string` writes for `c`.
fn escaped_len(c: char) -> usize {
    match c {
        '"' | '\\' | '\u{8}' | '\t' | '\n' | '\u{c}' | '\r' => 2,
        c if (c as u32) < 0x20 => 6,
        c => c.len_utf8(),
    }
}

pub use crate::jcs_number::format_number;
