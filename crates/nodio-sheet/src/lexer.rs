//! Tokenizer for formulas.

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Tok {
    Num(f64),
    Str(String),
    /// Function name, cell / column reference, `TRUE` / `FALSE` or an unknown name.
    Ident(String),
    /// `name!` table qualifier (without the `!`).
    Table(String),
    /// `[Header]` or `[@Header]`.
    Bracket {
        at: bool,
        name: String,
    },
    /// `@B` (same-row column by letter).
    At(String),
    LParen,
    RParen,
    Comma,
    Colon,
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    Amp,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Eof,
}

impl Tok {
    pub(crate) fn describe(&self) -> String {
        match self {
            Tok::Num(n) => format!("number {n}"),
            Tok::Str(_) => "text".to_string(),
            Tok::Ident(s) => format!("\"{s}\""),
            Tok::Table(s) => format!("\"{s}!\""),
            Tok::Bracket { at, name } => format!("[{}{name}]", if *at { "@" } else { "" }),
            Tok::At(s) => format!("@{s}"),
            Tok::Eof => "end of formula".to_string(),
            other => format!("'{}'", other.symbol()),
        }
    }

    fn symbol(&self) -> &'static str {
        match self {
            Tok::LParen => "(",
            Tok::RParen => ")",
            Tok::Comma => ",",
            Tok::Colon => ":",
            Tok::Plus => "+",
            Tok::Minus => "-",
            Tok::Star => "*",
            Tok::Slash => "/",
            Tok::Caret => "^",
            Tok::Percent => "%",
            Tok::Amp => "&",
            Tok::Eq => "=",
            Tok::Ne => "<>",
            Tok::Lt => "<",
            Tok::Le => "<=",
            Tok::Gt => ">",
            Tok::Ge => ">=",
            _ => "",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub tok: Tok,
    /// 0-based character index in the formula text.
    pub pos: usize,
}

/// A lexing error: 0-based character position and message.
pub(crate) type LexError = (usize, String);

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '.'
}

/// Split a formula into tokens. `known_tables` (lowercase ids) disambiguates table names that
/// contain `-` (`my-table!B2`) from subtraction (`A1-B1`).
pub(crate) fn lex(src: &[char], known_tables: &[String]) -> Result<Vec<Token>, LexError> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < src.len() {
        let c = src[i];
        let start = i;
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let tok = if c.is_ascii_digit()
            || (c == '.' && src.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            let (n, next) = lex_number(src, i)?;
            i = next;
            Tok::Num(n)
        } else if matches!(c, '"' | '“' | '”') {
            let (s, next) = lex_string(src, i)?;
            i = next;
            Tok::Str(s)
        } else if c == '[' {
            let (at, name, next) = lex_bracket(src, i)?;
            i = next;
            Tok::Bracket { at, name }
        } else if c == '@' {
            if src.get(i + 1) == Some(&'[') {
                let (_, name, next) = lex_bracket(src, i + 1)?;
                i = next;
                Tok::Bracket { at: true, name }
            } else {
                let len = src[i + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphabetic())
                    .count();
                if len == 0 {
                    return Err((i, "expected a column after '@'".to_string()));
                }
                i += 1 + len;
                Tok::At(src[start + 1..i].iter().collect::<String>().to_uppercase())
            }
        } else if c == '$' && src.get(i + 1).is_some_and(char::is_ascii_alphabetic) {
            let (tok, next) = lex_word(src, i + 1, known_tables);
            i = next;
            tok
        } else if c.is_alphabetic() || c == '_' {
            let (tok, next) = lex_word(src, i, known_tables);
            i = next;
            tok
        } else {
            let (tok, len) = lex_symbol(src, i)?;
            i += len;
            tok
        };
        out.push(Token { tok, pos: start });
    }
    out.push(Token {
        tok: Tok::Eof,
        pos: src.len(),
    });
    Ok(out)
}

fn lex_word(src: &[char], i: usize, known_tables: &[String]) -> (Tok, usize) {
    let ext = src[i..]
        .iter()
        .take_while(|&&c| is_ident_char(c) || c == '-')
        .count();
    if src.get(i + ext) == Some(&'!') {
        let name: String = src[i..i + ext].iter().collect();
        if !name.contains('-') || known_tables.contains(&name.to_lowercase()) {
            return (Tok::Table(name), i + ext + 1);
        }
    }
    // `$` marks an absolute reference (`$A$1`, `A$1`): it only matters when formulas are copied.
    let len = (i..src.len())
        .take_while(|&k| {
            is_ident_char(src[k])
                || (src[k] == '$' && src.get(k + 1).is_some_and(char::is_ascii_digit))
        })
        .count();
    let name: String = src[i..i + len].iter().filter(|c| **c != '$').collect();
    if src.get(i + len) == Some(&'!') {
        return (Tok::Table(name), i + len + 1);
    }
    (Tok::Ident(name), i + len)
}

fn lex_symbol(src: &[char], i: usize) -> Result<(Tok, usize), LexError> {
    let next = src.get(i + 1).copied();
    Ok(match (src[i], next) {
        ('<', Some('>')) | ('!', Some('=')) => (Tok::Ne, 2),
        ('<', Some('=')) => (Tok::Le, 2),
        ('>', Some('=')) => (Tok::Ge, 2),
        ('=', Some('=')) => (Tok::Eq, 2),
        ('<', _) => (Tok::Lt, 1),
        ('>', _) => (Tok::Gt, 1),
        ('=', _) => (Tok::Eq, 1),
        ('(', _) => (Tok::LParen, 1),
        (')', _) => (Tok::RParen, 1),
        (',' | ';', _) => (Tok::Comma, 1),
        (':', _) => (Tok::Colon, 1),
        ('+', _) => (Tok::Plus, 1),
        ('-' | '−', _) => (Tok::Minus, 1),
        ('*' | '×', _) => (Tok::Star, 1),
        ('/' | '÷', _) => (Tok::Slash, 1),
        ('^', _) => (Tok::Caret, 1),
        ('%', _) => (Tok::Percent, 1),
        ('&', _) => (Tok::Amp, 1),
        (c, _) => return Err((i, format!("unexpected character '{c}'"))),
    })
}

fn lex_number(src: &[char], start: usize) -> Result<(f64, usize), LexError> {
    let mut i = start;
    let digits = |i: &mut usize| {
        while src.get(*i).is_some_and(char::is_ascii_digit) {
            *i += 1;
        }
    };
    digits(&mut i);
    if src.get(i) == Some(&'.') {
        i += 1;
        digits(&mut i);
    }
    if matches!(src.get(i), Some('e' | 'E')) {
        let mut j = i + 1;
        if matches!(src.get(j), Some('+' | '-')) {
            j += 1;
        }
        if src.get(j).is_some_and(char::is_ascii_digit) {
            i = j;
            digits(&mut i);
        }
    }
    let text: String = src[start..i].iter().collect();
    match text.parse::<f64>() {
        Ok(n) if n.is_finite() => Ok((n, i)),
        _ => Err((start, format!("invalid number \"{text}\""))),
    }
}

fn lex_string(src: &[char], start: usize) -> Result<(String, usize), LexError> {
    let close = if src[start] == '"' { '"' } else { '”' };
    let mut s = String::new();
    let mut i = start + 1;
    loop {
        match src.get(i) {
            None => return Err((start, "unterminated text (missing closing \")".to_string())),
            Some('"') if close == '"' && src.get(i + 1) == Some(&'"') => {
                s.push('"');
                i += 2;
            }
            Some(&c) if c == close || (close == '”' && c == '"') => return Ok((s, i + 1)),
            Some(&c) => {
                s.push(c);
                i += 1;
            }
        }
    }
}

fn lex_bracket(src: &[char], start: usize) -> Result<(bool, String, usize), LexError> {
    let Some(len) = src[start + 1..].iter().position(|&c| c == ']') else {
        return Err((start, "missing ']'".to_string()));
    };
    let inner: String = src[start + 1..start + 1 + len].iter().collect();
    let inner = inner.trim();
    let (at, name) = match inner.strip_prefix('@') {
        Some(rest) => (true, rest.trim()),
        None => (false, inner),
    };
    if name.is_empty() {
        return Err((start, "empty column name in [ ]".to_string()));
    }
    Ok((at, name.to_string(), start + len + 2))
}
