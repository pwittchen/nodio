//! Recursive-descent parser producing the formula AST.
//!
//! Precedence, loosest first: comparisons (`= <> < <= > >=`), `&`, `+ -`, `* /`, unary `-`,
//! `^` (right-associative, so `-2^2 = -4` and `2^3^2 = 512`), postfix `%`.

use std::fmt;

use crate::lexer::{Tok, Token, lex};
use crate::ops::CmpOp;
use crate::{ErrorKind, SheetError};

/// Longest accepted formula, in characters.
const MAX_LEN: usize = 10_000;
/// Deepest accepted expression tree / parenthesis nesting.
const MAX_DEPTH: u32 = 100;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ColRef {
    /// Column letters (`B`, `AA`), uppercase.
    Letters(String),
    /// Header name from `[Header]`.
    Name(String),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RefKind {
    /// `B2` (row is 1-based).
    Cell { col: String, row: usize },
    /// `B2:D5`.
    Range {
        c0: String,
        r0: usize,
        c1: String,
        r1: usize,
    },
    /// `B`, `B:B`, `[Amount]`.
    Column(ColRef),
    /// `B:D`, `[Jan]:[Mar]`.
    Columns(ColRef, ColRef),
    /// `[@Amount]`, `@B`.
    SameRow(ColRef),
    /// `[@Jan]:[@Dec]`, `@B:@D`.
    SameRowRange(ColRef, ColRef),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Ref {
    pub table: Option<String>,
    pub kind: RefKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Cmp(CmpOp),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Expr {
    Num(f64),
    Str(String),
    Bool(bool),
    Ref(Ref),
    /// An identifier that is neither a function call nor a reference (`#NAME?`).
    Name(String),
    Neg(Box<Expr>),
    Percent(Box<Expr>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    /// Function call; the name is uppercase.
    Call(String, Vec<Expr>),
}

impl Expr {
    /// Visit every reference in the expression.
    pub(crate) fn for_each_ref(&self, f: &mut dyn FnMut(&Ref)) {
        match self {
            Expr::Ref(r) => f(r),
            Expr::Neg(e) | Expr::Percent(e) => e.for_each_ref(f),
            Expr::Bin(_, a, b) => {
                a.for_each_ref(f);
                b.for_each_ref(f);
            }
            Expr::Call(_, args) => args.iter().for_each(|a| a.for_each_ref(f)),
            Expr::Num(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Name(_) => {}
        }
    }
}

impl fmt::Display for ColRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ColRef::Letters(s) => f.write_str(s),
            ColRef::Name(s) => write!(f, "[{s}]"),
        }
    }
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(t) = &self.table {
            write!(f, "{t}!")?;
        }
        let at = |c: &ColRef| match c {
            ColRef::Letters(s) => format!("@{s}"),
            ColRef::Name(s) => format!("[@{s}]"),
        };
        match &self.kind {
            RefKind::Cell { col, row } => write!(f, "{col}{row}"),
            RefKind::Range { c0, r0, c1, r1 } => write!(f, "{c0}{r0}:{c1}{r1}"),
            RefKind::Column(c) => write!(f, "{c}"),
            RefKind::Columns(a, b) => write!(f, "{a}:{b}"),
            RefKind::SameRow(c) => f.write_str(&at(c)),
            RefKind::SameRowRange(a, b) => write!(f, "{}:{}", at(a), at(b)),
        }
    }
}

/// Parse a formula (without the leading `=`). `offset` is added to reported positions
/// (1 when the caller stripped a `=`), positions are reported 1-based.
pub(crate) fn parse(src: &str, offset: usize, known_tables: &[String]) -> Result<Expr, SheetError> {
    let chars: Vec<char> = src.chars().collect();
    let err = |pos: usize, msg: &str| SheetError {
        kind: ErrorKind::Parse,
        message: format!("syntax error at position {}: {msg}", pos + offset + 1),
    };
    if chars.len() > MAX_LEN {
        return Err(err(
            0,
            &format!("formula is longer than {MAX_LEN} characters"),
        ));
    }
    if chars.iter().all(|c| c.is_whitespace()) {
        return Err(err(0, "empty formula"));
    }
    let tokens = lex(&chars, known_tables).map_err(|(pos, msg)| err(pos, &msg))?;
    let mut p = Parser {
        tokens,
        i: 0,
        nest: 0,
    };
    let result = p.compare().and_then(|(e, _)| match p.peek() {
        Tok::Eof => Ok(e),
        Tok::RParen => Err((p.pos(), "unmatched ')'".to_string())),
        other => Err((p.pos(), format!("unexpected {}", other.describe()))),
    });
    result.map_err(|(pos, msg)| err(pos, &msg))
}

type PResult = Result<(Expr, u32), (usize, String)>;

struct Parser {
    tokens: Vec<Token>,
    i: usize,
    nest: u32,
}

fn bin(op: BinOp, (a, da): (Expr, u32), (b, db): (Expr, u32)) -> (Expr, u32) {
    (Expr::Bin(op, Box::new(a), Box::new(b)), da.max(db) + 1)
}

fn split_cell(upper: &str) -> Option<(String, usize)> {
    let letters = upper.chars().take_while(char::is_ascii_alphabetic).count();
    let digits = &upper[letters..];
    if letters == 0 || digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((
        upper[..letters].to_string(),
        digits.parse().unwrap_or(usize::MAX),
    ))
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.tokens[self.i].tok
    }

    fn pos(&self) -> usize {
        self.tokens[self.i].pos
    }

    fn bump(&mut self) -> Tok {
        let t = self.tokens[self.i].tok.clone();
        if self.i + 1 < self.tokens.len() {
            self.i += 1;
        }
        t
    }

    fn check(&self, r: (Expr, u32)) -> PResult {
        if r.1 > MAX_DEPTH {
            Err((self.pos(), "formula is nested too deeply".to_string()))
        } else {
            Ok(r)
        }
    }

    fn enter(&mut self) -> Result<(), (usize, String)> {
        self.nest += 1;
        if self.nest > MAX_DEPTH {
            Err((self.pos(), "formula is nested too deeply".to_string()))
        } else {
            Ok(())
        }
    }

    fn compare(&mut self) -> PResult {
        self.enter()?;
        let mut lhs = self.concat()?;
        loop {
            let op = match self.peek() {
                Tok::Eq => CmpOp::Eq,
                Tok::Ne => CmpOp::Ne,
                Tok::Lt => CmpOp::Lt,
                Tok::Le => CmpOp::Le,
                Tok::Gt => CmpOp::Gt,
                Tok::Ge => CmpOp::Ge,
                _ => break,
            };
            self.bump();
            let rhs = self.concat()?;
            lhs = self.check(bin(BinOp::Cmp(op), lhs, rhs))?;
        }
        self.nest -= 1;
        Ok(lhs)
    }

    fn concat(&mut self) -> PResult {
        let mut lhs = self.additive()?;
        while *self.peek() == Tok::Amp {
            self.bump();
            let rhs = self.additive()?;
            lhs = self.check(bin(BinOp::Concat, lhs, rhs))?;
        }
        Ok(lhs)
    }

    fn additive(&mut self) -> PResult {
        let mut lhs = self.multiplicative()?;
        loop {
            let op = match self.peek() {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                _ => break,
            };
            self.bump();
            let rhs = self.multiplicative()?;
            lhs = self.check(bin(op, lhs, rhs))?;
        }
        Ok(lhs)
    }

    fn multiplicative(&mut self) -> PResult {
        let mut lhs = self.unary()?;
        loop {
            let op = match self.peek() {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                _ => break,
            };
            self.bump();
            let rhs = self.unary()?;
            lhs = self.check(bin(op, lhs, rhs))?;
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> PResult {
        match self.peek() {
            Tok::Minus | Tok::Plus => {
                let neg = self.bump() == Tok::Minus;
                self.enter()?;
                let (e, d) = self.unary()?;
                self.nest -= 1;
                if neg {
                    self.check((Expr::Neg(Box::new(e)), d + 1))
                } else {
                    Ok((e, d))
                }
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> PResult {
        let base = self.postfix()?;
        if *self.peek() == Tok::Caret {
            self.bump();
            self.enter()?;
            let exp = self.unary()?;
            self.nest -= 1;
            return self.check(bin(BinOp::Pow, base, exp));
        }
        Ok(base)
    }

    fn postfix(&mut self) -> PResult {
        let mut e = self.primary()?;
        while *self.peek() == Tok::Percent {
            self.bump();
            e = self.check((Expr::Percent(Box::new(e.0)), e.1 + 1))?;
        }
        Ok(e)
    }

    fn primary(&mut self) -> PResult {
        let pos = self.pos();
        match self.bump() {
            Tok::Num(n) => Ok((Expr::Num(n), 1)),
            Tok::Str(s) => Ok((Expr::Str(s), 1)),
            Tok::LParen => {
                let inner = self.compare()?;
                self.expect_rparen()?;
                Ok(inner)
            }
            Tok::Ident(name) => self.ident(name),
            Tok::Table(table) => {
                let kind = match self.bump() {
                    Tok::Ident(name) => self.letter_ref(&name.to_uppercase())?,
                    Tok::Bracket { at, name } => Some(self.bracket_ref(at, name)?),
                    Tok::At(letters) => Some(self.at_ref(letters)?),
                    _ => None,
                };
                match kind {
                    Some(kind) => Ok((
                        Expr::Ref(Ref {
                            table: Some(table),
                            kind,
                        }),
                        1,
                    )),
                    None => Err((pos, format!("expected a reference after \"{table}!\""))),
                }
            }
            Tok::Bracket { at, name } => {
                let kind = self.bracket_ref(at, name)?;
                Ok((Expr::Ref(Ref { table: None, kind }), 1))
            }
            Tok::At(letters) => {
                let kind = self.at_ref(letters)?;
                Ok((Expr::Ref(Ref { table: None, kind }), 1))
            }
            Tok::Eof => Err((pos, "unexpected end of formula".to_string())),
            other => Err((pos, format!("unexpected {}", other.describe()))),
        }
    }

    fn expect_rparen(&mut self) -> Result<(), (usize, String)> {
        if *self.peek() == Tok::RParen {
            self.bump();
            Ok(())
        } else {
            Err((
                self.pos(),
                format!("expected ')' but found {}", self.peek().describe()),
            ))
        }
    }

    fn ident(&mut self, name: String) -> PResult {
        let upper = name.to_uppercase();
        if *self.peek() == Tok::LParen {
            self.bump();
            self.enter()?;
            let mut args = Vec::new();
            let mut depth = 1;
            if *self.peek() != Tok::RParen {
                loop {
                    let (arg, d) = self.compare()?;
                    depth = depth.max(d + 1);
                    args.push(arg);
                    if *self.peek() == Tok::Comma {
                        self.bump();
                    } else {
                        break;
                    }
                }
            }
            self.expect_rparen()?;
            self.nest -= 1;
            return self.check((Expr::Call(upper, args), depth));
        }
        match upper.as_str() {
            "TRUE" => return Ok((Expr::Bool(true), 1)),
            "FALSE" => return Ok((Expr::Bool(false), 1)),
            _ => {}
        }
        match self.letter_ref(&upper)? {
            Some(kind) => Ok((Expr::Ref(Ref { table: None, kind }), 1)),
            None => Ok((Expr::Name(name), 1)),
        }
    }

    /// `B2`, `B2:D5`, `B`, `B:D` (identifier already consumed, given uppercase).
    fn letter_ref(&mut self, upper: &str) -> Result<Option<RefKind>, (usize, String)> {
        if let Some((col, row)) = split_cell(upper) {
            if *self.peek() != Tok::Colon {
                return Ok(Some(RefKind::Cell { col, row }));
            }
            self.bump();
            let pos = self.pos();
            if let Tok::Ident(end) = self.bump()
                && let Some((c1, r1)) = split_cell(&end.to_uppercase())
            {
                return Ok(Some(RefKind::Range {
                    c0: col,
                    r0: row,
                    c1,
                    r1,
                }));
            }
            return Err((pos, "expected a cell like B5 after ':'".to_string()));
        }
        if upper.is_empty() || !upper.chars().all(|c| c.is_ascii_alphabetic()) {
            return Ok(None);
        }
        let first = ColRef::Letters(upper.to_string());
        if *self.peek() != Tok::Colon {
            return Ok(Some(RefKind::Column(first)));
        }
        self.bump();
        let pos = self.pos();
        match self.bump() {
            Tok::Ident(end) if end.chars().all(|c| c.is_ascii_alphabetic()) => Ok(Some(
                RefKind::Columns(first, ColRef::Letters(end.to_uppercase())),
            )),
            _ => Err((pos, "expected a column like D after ':'".to_string())),
        }
    }

    fn bracket_ref(&mut self, at: bool, name: String) -> Result<RefKind, (usize, String)> {
        let first = ColRef::Name(name);
        if *self.peek() != Tok::Colon {
            return Ok(if at {
                RefKind::SameRow(first)
            } else {
                RefKind::Column(first)
            });
        }
        self.bump();
        let pos = self.pos();
        match self.bump() {
            Tok::Bracket { at: at2, name } if at2 == at => {
                let second = ColRef::Name(name);
                Ok(if at {
                    RefKind::SameRowRange(first, second)
                } else {
                    RefKind::Columns(first, second)
                })
            }
            _ if at => Err((pos, "expected [@Column] after ':'".to_string())),
            _ => Err((pos, "expected [Column] after ':'".to_string())),
        }
    }

    fn at_ref(&mut self, letters: String) -> Result<RefKind, (usize, String)> {
        let first = ColRef::Letters(letters);
        if *self.peek() != Tok::Colon {
            return Ok(RefKind::SameRow(first));
        }
        self.bump();
        let pos = self.pos();
        match self.bump() {
            Tok::At(second) => Ok(RefKind::SameRowRange(first, ColRef::Letters(second))),
            _ => Err((pos, "expected @Column after ':'".to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Expr {
        parse(s, 0, &[]).unwrap_or_else(|e| panic!("{s}: {}", e.message))
    }

    fn perr(s: &str) -> String {
        let e = parse(s, 1, &["my-table".to_string()]).expect_err(s);
        assert_eq!(e.kind, ErrorKind::Parse);
        e.message
    }

    #[allow(clippy::unnecessary_box_returns)]
    fn num(n: f64) -> Box<Expr> {
        Box::new(Expr::Num(n))
    }

    #[test]
    fn precedence() {
        assert_eq!(
            p("1+2*3"),
            Expr::Bin(
                BinOp::Add,
                num(1.0),
                Box::new(Expr::Bin(BinOp::Mul, num(2.0), num(3.0)))
            )
        );
        assert_eq!(
            p("(1+2)*3"),
            Expr::Bin(
                BinOp::Mul,
                Box::new(Expr::Bin(BinOp::Add, num(1.0), num(2.0))),
                num(3.0)
            )
        );
        assert_eq!(
            p("-2^2"),
            Expr::Neg(Box::new(Expr::Bin(BinOp::Pow, num(2.0), num(2.0))))
        );
        assert_eq!(
            p("2^3^2"),
            Expr::Bin(
                BinOp::Pow,
                num(2.0),
                Box::new(Expr::Bin(BinOp::Pow, num(3.0), num(2.0)))
            )
        );
        assert_eq!(
            p("50%*2"),
            Expr::Bin(BinOp::Mul, Box::new(Expr::Percent(num(50.0))), num(2.0))
        );
        assert_eq!(
            p("1-2-3"),
            Expr::Bin(
                BinOp::Sub,
                Box::new(Expr::Bin(BinOp::Sub, num(1.0), num(2.0))),
                num(3.0)
            )
        );
        assert!(matches!(
            p("1+2 = 3"),
            Expr::Bin(BinOp::Cmp(CmpOp::Eq), _, _)
        ));
        assert!(matches!(p("\"a\" & 1+2"), Expr::Bin(BinOp::Concat, _, _)));
        assert!(matches!(
            p("1 < 2 & \"x\""),
            Expr::Bin(BinOp::Cmp(CmpOp::Lt), _, _)
        ));
    }

    #[test]
    fn references() {
        let r = |s: &str| match p(s) {
            Expr::Ref(r) => r,
            other => panic!("{s}: {other:?}"),
        };
        assert_eq!(
            r("B2").kind,
            RefKind::Cell {
                col: "B".into(),
                row: 2
            }
        );
        assert_eq!(
            r("b2").kind,
            RefKind::Cell {
                col: "B".into(),
                row: 2
            }
        );
        assert_eq!(
            r("B2:D5").kind,
            RefKind::Range {
                c0: "B".into(),
                r0: 2,
                c1: "D".into(),
                r1: 5
            }
        );
        assert_eq!(r("B").kind, RefKind::Column(ColRef::Letters("B".into())));
        assert_eq!(
            r("B:B").kind,
            RefKind::Columns(ColRef::Letters("B".into()), ColRef::Letters("B".into()))
        );
        assert_eq!(
            r("[ Amount ]").kind,
            RefKind::Column(ColRef::Name("Amount".into()))
        );
        assert_eq!(
            r("[@Amount]").kind,
            RefKind::SameRow(ColRef::Name("Amount".into()))
        );
        assert_eq!(r("@B").kind, RefKind::SameRow(ColRef::Letters("B".into())));
        assert_eq!(
            r("[@Jan]:[@Dec]").kind,
            RefKind::SameRowRange(ColRef::Name("Jan".into()), ColRef::Name("Dec".into()))
        );
        let x = r("other!B2");
        assert_eq!(x.table.as_deref(), Some("other"));
        assert_eq!(r("other![Amount]").table.as_deref(), Some("other"));
        assert_eq!(r("table2!B:B").to_string(), "table2!B:B");
        let x = parse("my-table!B2", 0, &["my-table".to_string()]).unwrap();
        assert!(matches!(x, Expr::Ref(Ref { table: Some(t), .. }) if t == "my-table"));
        assert!(matches!(p("A1-B1"), Expr::Bin(BinOp::Sub, _, _)));
        assert!(matches!(p("A1-other!B1"), Expr::Bin(BinOp::Sub, _, _)));
    }

    #[test]
    fn calls_and_literals() {
        assert_eq!(
            p("sum(1, 2; 3)"),
            Expr::Call(
                "SUM".into(),
                vec![Expr::Num(1.0), Expr::Num(2.0), Expr::Num(3.0)]
            )
        );
        assert_eq!(p("TODAY()"), Expr::Call("TODAY".into(), vec![]));
        assert_eq!(p("true"), Expr::Bool(true));
        assert_eq!(p("\"a\"\"b\""), Expr::Str("a\"b".into()));
        assert_eq!(p("“Food”"), Expr::Str("Food".into()));
        assert_eq!(p("foo_bar"), Expr::Name("foo_bar".into()));
        assert_eq!(p(".5e1"), Expr::Num(5.0));
    }

    #[test]
    fn errors_with_positions() {
        assert_eq!(
            perr("1+"),
            "syntax error at position 4: unexpected end of formula"
        );
        assert_eq!(
            perr("SUM(1"),
            "syntax error at position 7: expected ')' but found end of formula"
        );
        assert_eq!(perr("1 + )"), "syntax error at position 6: unexpected ')'");
        assert_eq!(
            perr("1 2"),
            "syntax error at position 4: unexpected number 2"
        );
        assert_eq!(perr("(1))"), "syntax error at position 5: unmatched ')'");
        assert_eq!(
            perr("\"abc"),
            "syntax error at position 2: unterminated text (missing closing \")"
        );
        assert_eq!(
            perr("1 # 2"),
            "syntax error at position 4: unexpected character '#'"
        );
        assert_eq!(perr("[Amount"), "syntax error at position 2: missing ']'");
        assert_eq!(
            perr("[]"),
            "syntax error at position 2: empty column name in [ ]"
        );
        assert_eq!(
            perr("B2:"),
            "syntax error at position 5: expected a cell like B5 after ':'"
        );
        assert_eq!(
            perr("x!"),
            "syntax error at position 2: expected a reference after \"x!\""
        );
        assert_eq!(perr(""), "syntax error at position 2: empty formula");
        assert!(perr("SUM(1,)").contains("unexpected ')'"));
    }

    #[test]
    fn nesting_limits() {
        let deep = format!("{}1{}", "(".repeat(2000), ")".repeat(2000));
        assert!(perr(&deep).contains("nested too deeply"));
        let long_chain = vec!["1"; 3000].join("+");
        assert!(perr(&long_chain).contains("nested too deeply"));
        assert!(perr(&"-".repeat(5000)).contains("nested too deeply"));
        assert!(perr(&"x".repeat(20_000)).contains("longer than"));
        let ok = vec!["1"; 50].join("+");
        assert!(parse(&ok, 0, &[]).is_ok());
    }
}
