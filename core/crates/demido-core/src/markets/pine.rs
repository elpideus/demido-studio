//! A Pine-compatible engine of Demido's own (DECISIONS M3, M4, M5, M17, M25, M26; research notes 33 and 63): a part
//! of the language, evaluated a whole series at a time. It is not TradingView's engine, and a script can behave
//! differently there; "Pine Script" is TradingView's trademark, and Demido says "compatible".
//!
//! What it reads: `indicator(…)` and `strategy(…)`, `name = …` (and `var`, `:=`), `if`/`else if`/`else` blocks,
//! `input.*`, the series of the chart, `x[n]`, arithmetic, comparisons, `and`/`or`/`not`, `?:`, `ta.*`, `math.*`,
//! `nz`, `na`, `plot`, `hline`, colours, and a strategy's orders (`strategy.entry`, `.order`, `.exit`, `.close`,
//! `.close_all`, `.cancel`, `.cancel_all`) with what it reads of its own position (`strategy.position_size` and the
//! like), which `backtest.rs` works out bar by bar. What it does not, and says so with the line and column: `for`,
//! `while`, `switch`, functions of the script's own, `request.*`, drawings, tables, and a value carried from one bar
//! to the next that is worked out from itself (`count := count + 1`). Every error is in words a model can act on, so
//! that a model can write a script, run it, read the error and mend it (M3).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use serde::Serialize;
use utoipa::ToSchema;

use super::backtest::{self, Backtest, Call, D, Kind, Properties, St};
use super::{Candle, ta};

/// What went wrong, and where: line and column from 1.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct PineError {
    pub line: usize,
    pub col: usize,
    pub message: String,
}

impl std::fmt::Display for PineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}, column {}: {}", self.line, self.col, self.message)
    }
}

/// One line a script plots, a value for each candle (`None`: nothing there).
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Plot {
    pub title: String,
    pub color: String,
    pub values: Vec<Option<f64>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Hline {
    pub price: f64,
    pub title: String,
    pub color: String,
}

/// What a script gave.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Ran {
    pub title: String,
    /// Drawn over the candles; otherwise in a pane of its own.
    pub overlay: bool,
    pub plots: Vec<Plot>,
    pub hlines: Vec<Hline>,
    /// A `strategy(…)`'s backtest: its trades, equity and figures.
    pub strategy: Option<Backtest>,
}

/// What the engine is told of the chart beyond its candles.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context {
    /// A stock: a strategy buys whole shares.
    pub whole_units: bool,
    /// The instrument's price step (`syminfo.mintick`); read from the candles when it is not known.
    pub mintick: Option<f64>,
}

// ───────── reading ─────────

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Name(String),
    Color(String),
    Op(&'static str),
    /// A statement starts here, this many steps of four spaces in.
    Indent(usize),
    Newline,
}

#[derive(Clone, Debug)]
struct Token {
    tok: Tok,
    line: usize,
    col: usize,
}

fn err<T>(line: usize, col: usize, message: impl Into<String>) -> Result<T, PineError> {
    Err(PineError { line, col, message: message.into() })
}

const OPS: &[&str] = &[":=", "==", "!=", "<=", ">=", "=>", "=", "<", ">", "+", "-", "*", "/", "%", "(", ")", "[", "]", ",", "?", ":"];

/// A line without its comment: `//` outside a text.
fn code_of(raw: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut prev = ' ';
    for (i, c) in raw.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '/' && prev == '/' => return &raw[..i - 1],
            None => {}
        }
        prev = c;
    }
    raw
}

/// Whether a line that ends with this goes on to the next.
fn goes_on(t: &Tok) -> bool {
    match t {
        Tok::Op(o) => !matches!(*o, ")" | "]"),
        Tok::Name(n) => n == "and" || n == "or" || n == "not",
        _ => false,
    }
}

fn lex(source: &str) -> Result<Vec<Token>, PineError> {
    let mut out: Vec<Token> = Vec::new();
    let mut depth = 0i32;
    let mut last_of_line: Option<Tok> = None;
    for (n, raw) in source.lines().enumerate() {
        let line = n + 1;
        let text = code_of(raw);
        let chars: Vec<char> = text.chars().collect();
        if chars.iter().all(|c| c.is_whitespace()) {
            continue;
        }
        let width: usize = chars.iter().take_while(|c| c.is_whitespace()).map(|c| if *c == '\t' { 4 } else { 1 }).sum();
        // A line goes on from the one before while a bracket is open, when it is indented by other than steps of
        // four (Pine's way of wrapping a line), or when the one before ended with an operator or a comma.
        let continues = depth > 0 || (last_of_line.is_some() && (!width.is_multiple_of(4) || last_of_line.as_ref().is_some_and(goes_on)));
        if continues {
            if matches!(out.last().map(|t| &t.tok), Some(Tok::Newline)) {
                out.pop();
            }
        } else {
            out.push(Token { tok: Tok::Indent(width / 4), line, col: width + 1 });
        }
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            let col = i + 1;
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == 'e' || ((chars[i] == '-' || chars[i] == '+') && chars[i - 1] == 'e')) {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                match s.parse::<f64>() {
                    Ok(v) => out.push(Token { tok: Tok::Num(v), line, col }),
                    Err(_) => return err(line, col, format!("\"{s}\" is not a number")),
                }
                continue;
            }
            if c == '"' || c == '\'' {
                let end = chars[i + 1..].iter().position(|d| *d == c).map(|p| i + 1 + p);
                let Some(end) = end else { return err(line, col, "a text is opened here and never closed on this line") };
                out.push(Token { tok: Tok::Str(chars[i + 1..end].iter().collect()), line, col });
                i = end + 1;
                continue;
            }
            if c == '#' {
                let hex: String = chars[i + 1..].iter().take_while(|d| d.is_ascii_hexdigit()).collect();
                if hex.len() != 6 && hex.len() != 8 {
                    return err(line, col, "a colour is written #rrggbb");
                }
                out.push(Token { tok: Tok::Color(format!("#{}", &hex[..6])), line, col });
                i += 1 + hex.len();
                continue;
            }
            if c.is_alphabetic() || c == '_' {
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '.') {
                    i += 1;
                }
                out.push(Token { tok: Tok::Name(chars[start..i].iter().collect()), line, col });
                continue;
            }
            let rest: String = chars[i..].iter().take(2).collect();
            let Some(op) = OPS.iter().find(|op| rest.starts_with(**op)) else { return err(line, col, format!("\"{c}\" is not part of the language Demido's engine reads")) };
            match *op {
                "(" | "[" => depth += 1,
                ")" | "]" => depth -= 1,
                _ => {}
            }
            out.push(Token { tok: Tok::Op(op), line, col });
            i += op.len();
        }
        last_of_line = out.last().map(|t| t.tok.clone());
        if depth <= 0 {
            depth = 0;
            out.push(Token { tok: Tok::Newline, line, col: chars.len() + 1 });
        }
    }
    out.push(Token { tok: Tok::Newline, line: source.lines().count() + 1, col: 1 });
    Ok(out)
}

#[derive(Clone, Debug)]
enum Expr {
    Num(f64),
    Str(String),
    Color(String),
    Name(String, usize, usize),
    Unary(&'static str, Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    Index(Box<Expr>, Box<Expr>, usize, usize),
    Call(String, Vec<(Option<String>, Expr)>, usize, usize),
}

impl Expr {
    /// Where it is in the script: where its first name or call is, so that an error in `a == b` has a line.
    fn at(&self) -> (usize, usize) {
        match self {
            Expr::Name(_, l, c) | Expr::Index(_, _, l, c) | Expr::Call(_, _, l, c) => (*l, *c),
            Expr::Unary(_, x) => x.at(),
            Expr::Binary(_, a, b) => Some(a.at()).filter(|p| p.0 > 0).unwrap_or_else(|| b.at()),
            Expr::Ternary(c, a, b) => [c.at(), a.at(), b.at()].into_iter().find(|p| p.0 > 0).unwrap_or((0, 0)),
            Expr::Num(_) | Expr::Str(_) | Expr::Color(_) => (0, 0),
        }
    }

    /// Whether it reads `name`; `back`: only as `name[n]`.
    fn reads(&self, name: &str, back: bool) -> bool {
        match self {
            Expr::Name(n, _, _) => !back && n == name,
            Expr::Unary(_, x) => x.reads(name, back),
            Expr::Binary(_, a, b) => a.reads(name, back) || b.reads(name, back),
            Expr::Ternary(c, a, b) => c.reads(name, back) || a.reads(name, back) || b.reads(name, back),
            Expr::Index(x, n, _, _) => (back && matches!(&**x, Expr::Name(v, _, _) if v == name)) || x.reads(name, back) || n.reads(name, back),
            Expr::Call(_, args, _, _) => args.iter().any(|(_, e)| e.reads(name, back)),
            Expr::Num(_) | Expr::Str(_) | Expr::Color(_) => false,
        }
    }
}

#[derive(Clone, Debug)]
enum Stmt {
    Let { name: String, var: bool, again: bool, value: Expr, line: usize, col: usize },
    Do(Expr),
    If { branches: Vec<(Expr, Vec<Stmt>)>, otherwise: Option<Vec<Stmt>> },
}

struct Parser {
    toks: Vec<Token>,
    at: usize,
    statements: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.toks[self.at.min(self.toks.len() - 1)]
    }
    fn next(&mut self) -> Token {
        let t = self.peek().clone();
        self.at += 1;
        t
    }
    fn is(&self, op: &str) -> bool {
        matches!(&self.peek().tok, Tok::Op(o) if *o == op)
    }
    fn expect(&mut self, op: &str) -> Result<(), PineError> {
        if self.is(op) {
            self.at += 1;
            Ok(())
        } else {
            let t = self.peek();
            err(t.line, t.col, format!("\"{op}\" was expected here"))
        }
    }
    fn word(&self, w: &str) -> bool {
        matches!(&self.peek().tok, Tok::Name(n) if n == w)
    }
    fn end_of_line(&mut self) -> Result<(), PineError> {
        match self.peek().tok {
            Tok::Newline => {
                self.at += 1;
                Ok(())
            }
            _ => {
                let t = self.peek();
                err(t.line, t.col, "something follows where the line should end")
            }
        }
    }

    /// The statements of a block whose lines are `level` steps in.
    fn block(&mut self, level: usize) -> Result<Vec<Stmt>, PineError> {
        let mut out = Vec::new();
        loop {
            while self.at < self.toks.len() && matches!(self.toks[self.at].tok, Tok::Newline) {
                self.at += 1;
            }
            if self.at >= self.toks.len() {
                return Ok(out);
            }
            let t = self.peek().clone();
            let Tok::Indent(l) = t.tok else { return err(t.line, t.col, "a new statement was expected here") };
            if l < level {
                return Ok(out);
            }
            if l > level {
                return err(t.line, t.col, "this line is indented more than the line before it, but nothing opens a block there: only an if does, and its lines are indented by 4 spaces");
            }
            self.at += 1;
            if self.word("else") {
                return err(t.line, t.col, "this else has no if before it at the same indentation");
            }
            out.push(self.statement(level)?);
        }
    }

    fn statement(&mut self, level: usize) -> Result<Stmt, PineError> {
        self.statements += 1;
        let start = self.peek().clone();
        if self.statements > 2_000 {
            return err(start.line, 1, "a script of more than 2,000 statements is not run");
        }
        if self.word("if") {
            self.at += 1;
            let mut branches = Vec::new();
            let mut otherwise = None;
            let cond = self.expr()?;
            branches.push((cond, self.under(level, start.line)?));
            // `else if …` and `else`, at the if's own indentation.
            while matches!(self.peek().tok, Tok::Indent(l) if l == level) && matches!(self.toks.get(self.at + 1).map(|t| &t.tok), Some(Tok::Name(n)) if n == "else") {
                let line = self.toks[self.at + 1].line;
                self.at += 2;
                if self.word("if") {
                    self.at += 1;
                    let cond = self.expr()?;
                    branches.push((cond, self.under(level, line)?));
                } else {
                    otherwise = Some(self.under(level, line)?);
                    break;
                }
            }
            return Ok(Stmt::If { branches, otherwise });
        }
        if matches!(&start.tok, Tok::Op("[")) {
            return err(start.line, start.col, "several names at once ([a, b] = …) are not in Demido's engine yet: give each its own line");
        }
        // `var name = …`, `name = …`, `name := …`, or a call on its own.
        let mut offset = 0;
        let var = matches!(&start.tok, Tok::Name(n) if n == "var" || n == "varip");
        if var {
            offset = 1;
        }
        let tok_at = |p: &Parser, k: usize| p.toks.get(p.at + k).map(|t| t.tok.clone());
        let is_assignment = matches!(tok_at(self, offset), Some(Tok::Name(_))) && matches!(tok_at(self, offset + 1), Some(Tok::Op("=")) | Some(Tok::Op(":=")));
        // A type before the name (`float x = …`) is read past.
        let typed = !is_assignment
            && matches!(tok_at(self, offset), Some(Tok::Name(t)) if ["int", "float", "bool", "string", "color"].contains(&t.as_str()))
            && matches!(tok_at(self, offset + 2), Some(Tok::Op("=")) | Some(Tok::Op(":=")));
        if typed {
            offset += 1;
        }
        if is_assignment || typed {
            self.at += offset;
            let name_tok = self.next();
            let Tok::Name(name) = name_tok.tok else { unreachable!() };
            let again = matches!(self.next().tok, Tok::Op(":="));
            if matches!(self.peek().tok, Tok::Op("=>")) {
                return err(start.line, start.col, "functions of the script's own (=>) are not in Demido's engine yet");
            }
            let value = self.expr()?;
            self.end_of_line()?;
            return Ok(Stmt::Let { name, var, again, value, line: name_tok.line, col: name_tok.col });
        }
        let e = self.expr()?;
        if matches!(self.peek().tok, Tok::Op("=>")) {
            return err(start.line, start.col, "functions of the script's own (=>) are not in Demido's engine yet");
        }
        self.end_of_line()?;
        Ok(Stmt::Do(e))
    }

    /// The lines under an `if` or an `else`: the line ends, and the block is one step further in.
    fn under(&mut self, level: usize, line: usize) -> Result<Vec<Stmt>, PineError> {
        if !matches!(self.peek().tok, Tok::Newline) {
            let t = self.peek();
            return err(t.line, t.col, "the condition of an if ends its line; the lines it covers go under it, indented by 4 spaces");
        }
        self.at += 1;
        let body = self.block(level + 1)?;
        if body.is_empty() {
            return err(line, 1, "an if (or else) needs at least one line under it, indented by 4 spaces more");
        }
        Ok(body)
    }

    fn expr(&mut self) -> Result<Expr, PineError> {
        let cond = self.or()?;
        if self.is("?") {
            self.at += 1;
            let a = self.expr()?;
            self.expect(":")?;
            let b = self.expr()?;
            return Ok(Expr::Ternary(Box::new(cond), Box::new(a), Box::new(b)));
        }
        Ok(cond)
    }
    fn or(&mut self) -> Result<Expr, PineError> {
        let mut left = self.and()?;
        while self.word("or") {
            self.at += 1;
            left = Expr::Binary("or", Box::new(left), Box::new(self.and()?));
        }
        Ok(left)
    }
    fn and(&mut self) -> Result<Expr, PineError> {
        let mut left = self.not()?;
        while self.word("and") {
            self.at += 1;
            left = Expr::Binary("and", Box::new(left), Box::new(self.not()?));
        }
        Ok(left)
    }
    fn not(&mut self) -> Result<Expr, PineError> {
        if self.word("not") {
            self.at += 1;
            return Ok(Expr::Unary("not", Box::new(self.not()?)));
        }
        self.compare()
    }
    fn compare(&mut self) -> Result<Expr, PineError> {
        let mut left = self.sum()?;
        loop {
            let op = match &self.peek().tok {
                Tok::Op(o) if ["==", "!=", "<", ">", "<=", ">="].contains(o) => *o,
                _ => return Ok(left),
            };
            self.at += 1;
            left = Expr::Binary(op, Box::new(left), Box::new(self.sum()?));
        }
    }
    fn sum(&mut self) -> Result<Expr, PineError> {
        let mut left = self.product()?;
        loop {
            let op = match &self.peek().tok {
                Tok::Op(o) if *o == "+" || *o == "-" => *o,
                _ => return Ok(left),
            };
            self.at += 1;
            left = Expr::Binary(op, Box::new(left), Box::new(self.product()?));
        }
    }
    fn product(&mut self) -> Result<Expr, PineError> {
        let mut left = self.unary()?;
        loop {
            let op = match &self.peek().tok {
                Tok::Op(o) if ["*", "/", "%"].contains(o) => *o,
                _ => return Ok(left),
            };
            self.at += 1;
            left = Expr::Binary(op, Box::new(left), Box::new(self.unary()?));
        }
    }
    fn unary(&mut self) -> Result<Expr, PineError> {
        if self.is("-") {
            self.at += 1;
            return Ok(Expr::Unary("-", Box::new(self.unary()?)));
        }
        if self.is("+") {
            self.at += 1;
            return self.unary();
        }
        self.postfix()
    }
    fn postfix(&mut self) -> Result<Expr, PineError> {
        let mut e = self.atom()?;
        while self.is("[") {
            let t = self.next();
            let n = self.expr()?;
            self.expect("]")?;
            e = Expr::Index(Box::new(e), Box::new(n), t.line, t.col);
        }
        Ok(e)
    }
    fn atom(&mut self) -> Result<Expr, PineError> {
        let t = self.next();
        match t.tok {
            Tok::Num(v) => Ok(Expr::Num(v)),
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::Color(c) => Ok(Expr::Color(c)),
            Tok::Op("(") => {
                let e = self.expr()?;
                self.expect(")")?;
                Ok(e)
            }
            Tok::Name(name) => {
                if name == "if" {
                    return err(t.line, t.col, "an if as a value (x = if …) is not in Demido's engine yet. Write the choice with ?: instead (condition ? a : b)");
                }
                if ["for", "while", "switch"].contains(&name.as_str()) {
                    return err(t.line, t.col, format!("\"{name}\" is not in Demido's engine yet. Write a choice with if or ?: instead, and repeated work with ta.* functions"));
                }
                if self.is("(") {
                    self.at += 1;
                    let mut args = Vec::new();
                    while !self.is(")") {
                        let named = match (&self.peek().tok, self.toks.get(self.at + 1).map(|t| &t.tok)) {
                            (Tok::Name(n), Some(Tok::Op("="))) => Some(n.clone()),
                            _ => None,
                        };
                        if named.is_some() {
                            self.at += 2;
                        }
                        args.push((named, self.expr()?));
                        if !self.is(")") {
                            self.expect(",")?;
                        }
                    }
                    self.at += 1;
                    return Ok(Expr::Call(name, args, t.line, t.col));
                }
                Ok(Expr::Name(name, t.line, t.col))
            }
            Tok::Newline | Tok::Indent(_) => err(t.line, t.col, "the line ends where a value was expected"),
            Tok::Op(o) => err(t.line, t.col, format!("\"{o}\" is where a value was expected")),
        }
    }
}

// ───────── running ─────────

#[derive(Clone, Debug)]
enum Val {
    Num(f64),
    Series(Rc<Vec<f64>>),
    /// Reads the strategy's position: worked out bar by bar by the broker.
    Bar(Rc<D>),
    Str(String),
    Color(String),
    Nothing,
}

fn color(name: &str) -> Option<&'static str> {
    Some(match name {
        "color.green" => "#4caf50",
        "color.red" => "#f23645",
        "color.blue" => "#2962ff",
        "color.orange" => "#ff9800",
        "color.purple" => "#9c27b0",
        "color.yellow" => "#ffeb3b",
        "color.gray" => "#787b86",
        "color.white" => "#ffffff",
        "color.black" => "#363a45",
        "color.teal" => "#089981",
        "color.aqua" => "#00bcd4",
        "color.lime" => "#00e676",
        "color.maroon" => "#880e4f",
        "color.navy" => "#311b92",
        "color.olive" => "#808000",
        "color.silver" => "#b2b5be",
        "color.fuchsia" => "#e040fb",
        _ => return None,
    })
}

/// The functions Demido's engine knows, for the error that names an unknown one.
const KNOWN: &str = "ta.sma, ta.ema, ta.rma, ta.wma, ta.rsi, ta.stdev, ta.highest, ta.lowest, ta.change, ta.crossover, ta.crossunder, ta.cross, ta.atr, ta.cum, ta.barssince, ta.valuewhen, math.abs, math.max, math.min, math.sqrt, math.pow, math.log, math.exp, math.round, math.floor, math.ceil, math.sign, nz, na, timestamp, input, input.int, input.float, input.bool, input.string, input.source, color.new, plot, hline, indicator, strategy, strategy.entry, strategy.order, strategy.exit, strategy.close, strategy.close_all, strategy.cancel, strategy.cancel_all";

/// What reads the position, said when it is given where a series is needed.
const READS_POSITION: &str = "reads the strategy's own position (strategy.position_size and the like), which changes as its orders fill, so Demido works it out bar by bar: it can be compared, added, chosen with ?:, used in an if and in an order's prices, but not given to";

fn lift(v: &Val) -> Option<Rc<D>> {
    match v {
        Val::Num(x) => Some(Rc::new(D::Num(*x))),
        Val::Series(s) => Some(Rc::new(D::Pre(s.clone()))),
        Val::Bar(d) => Some(d.clone()),
        _ => None,
    }
}

struct Run<'a> {
    bars: &'a [Candle],
    ctx: Context,
    /// The version of Pine the script is written in.
    version: u32,
    names: HashMap<String, Val>,
    /// Names given with `var`: kept from one bar to the next.
    vars: HashSet<String>,
    out: Ran,
    plotted: usize,
    /// Where the `if`s this line is under hold; none at the top.
    mask: Option<Val>,
    /// The conditions of those `if`s, to refuse a carried value they read.
    conditions: Vec<Expr>,
    strategy: Option<Properties>,
    calls: Vec<Call>,
    /// Plots that read the position, worked out after the backtest.
    later: Vec<(usize, Rc<D>)>,
}

impl Run<'_> {
    fn n(&self) -> usize {
        self.bars.len()
    }
    fn series(&self, v: &Val, line: usize, col: usize, what: &str) -> Result<Rc<Vec<f64>>, PineError> {
        match v {
            Val::Series(s) => Ok(s.clone()),
            Val::Num(x) => Ok(Rc::new(vec![*x; self.n()])),
            Val::Bar(_) => err(line, col, format!("this {READS_POSITION} {what}")),
            Val::Str(_) => err(line, col, "a text is where a number or a series was expected"),
            Val::Color(_) => err(line, col, "a colour is where a number or a series was expected"),
            Val::Nothing => err(line, col, "this gives no value"),
        }
    }
    fn length(&self, v: &Val, line: usize, col: usize, what: &str) -> Result<usize, PineError> {
        match v {
            Val::Num(x) if *x >= 1.0 && x.fract() == 0.0 => Ok(*x as usize),
            Val::Num(x) => err(line, col, format!("{what} must be a whole number of bars, 1 or more, not {x}")),
            _ => err(line, col, format!("{what} must be a number of bars written in the script or by input.int, not a series")),
        }
    }

    fn mintick(&self) -> f64 {
        self.ctx.mintick.unwrap_or_else(|| backtest::mintick(self.bars))
    }

    fn time_series(&self, f: fn(&jiff::ZonedDateTime) -> f64) -> Val {
        Val::Series(Rc::new(self.bars.iter().map(|c| jiff::Timestamp::from_millisecond(c.t).map(|t| f(&t.to_zoned_datetime(jiff::tz::TimeZone::UTC))).unwrap_or(f64::NAN)).collect()))
    }

    fn name(&self, name: &str, line: usize, col: usize) -> Result<Val, PineError> {
        if let Some(v) = self.names.get(name) {
            return Ok(v.clone());
        }
        let b = self.bars;
        let s = |f: fn(&Candle) -> f64| Val::Series(Rc::new(b.iter().map(f).collect()));
        if let Some(st) = St::named(name) {
            if self.strategy.is_none() {
                return err(line, col, format!("\"{name}\" belongs to a strategy: declare the script with strategy(…) in place of indicator(…)"));
            }
            return Ok(Val::Bar(Rc::new(D::State(st))));
        }
        Ok(match name {
            "open" => s(|c| c.o),
            "high" => s(|c| c.h),
            "low" => s(|c| c.l),
            "close" => s(|c| c.c),
            "volume" => s(|c| c.v),
            "time" => s(|c| c.t as f64),
            "hl2" => s(|c| (c.h + c.l) / 2.0),
            "hlc3" => s(|c| (c.h + c.l + c.c) / 3.0),
            "ohlc4" => s(|c| (c.o + c.h + c.l + c.c) / 4.0),
            "bar_index" => Val::Series(Rc::new((0..b.len()).map(|i| i as f64).collect())),
            "last_bar_index" => Val::Num(b.len().saturating_sub(1) as f64),
            "barstate.islast" => Val::Series(Rc::new((0..b.len()).map(|i| (i + 1 == b.len()) as u8 as f64).collect())),
            "barstate.isfirst" => Val::Series(Rc::new((0..b.len()).map(|i| (i == 0) as u8 as f64).collect())),
            "barstate.isconfirmed" | "barstate.ishistory" => Val::Num(1.0),
            "barstate.isrealtime" | "barstate.isnew" => Val::Num(0.0),
            "year" => self.time_series(|z| z.year() as f64),
            "month" => self.time_series(|z| z.month() as f64),
            "dayofmonth" => self.time_series(|z| z.day() as f64),
            // Pine: 1 is Sunday.
            "dayofweek" => self.time_series(|z| z.weekday().to_sunday_one_offset() as f64),
            "hour" => self.time_series(|z| z.hour() as f64),
            "minute" => self.time_series(|z| z.minute() as f64),
            "syminfo.mintick" => Val::Num(self.mintick()),
            "true" => Val::Num(1.0),
            "false" => Val::Num(0.0),
            "na" => Val::Num(f64::NAN),
            "strategy.long" => Val::Str("long".into()),
            "strategy.short" => Val::Str("short".into()),
            "strategy.fixed" => Val::Str("fixed".into()),
            "strategy.cash" => Val::Str("cash".into()),
            "strategy.percent_of_equity" => Val::Str("percent_of_equity".into()),
            "strategy.commission.percent" => Val::Str("percent".into()),
            "strategy.commission.cash_per_contract" => Val::Str("cash_per_contract".into()),
            "strategy.commission.cash_per_order" => Val::Str("cash_per_order".into()),
            "strategy.initial_capital" => match &self.strategy {
                Some(p) => Val::Num(p.initial_capital),
                None => return err(line, col, "\"strategy.initial_capital\" belongs to a strategy: declare the script with strategy(…)"),
            },
            "ta.tr" => Val::Series(Rc::new(ta::tr(&b.iter().map(|c| c.h).collect::<Vec<_>>(), &b.iter().map(|c| c.l).collect::<Vec<_>>(), &b.iter().map(|c| c.c).collect::<Vec<_>>()))),
            other => match color(other) {
                Some(c) => Val::Color(c.into()),
                None if other.starts_with("request.") => return err(line, col, format!("\"{other}\" is not in Demido's engine: a script reads only the chart it runs on")),
                None if other.starts_with("strategy.") => {
                    return err(
                        line,
                        col,
                        format!(
                            "\"{other}\" is not in Demido's engine yet. A strategy reads strategy.position_size, strategy.position_avg_price, strategy.equity, strategy.netprofit, strategy.openprofit, strategy.opentrades, strategy.closedtrades, strategy.wintrades, strategy.losstrades"
                        ),
                    );
                }
                None => return err(line, col, format!("\"{other}\" is not defined. Give it a value first (name = …), or use one of open, high, low, close, volume, hl2, hlc3, ohlc4, bar_index")),
            },
        })
    }

    fn unop(&self, op: &'static str, v: Val, line: usize, col: usize) -> Result<Val, PineError> {
        let f = |x: f64| if op == "-" { -x } else { (x == 0.0 || x.is_nan()) as u8 as f64 };
        Ok(match v {
            Val::Num(x) => Val::Num(f(x)),
            Val::Bar(d) => Val::Bar(Rc::new(D::Un(op, d))),
            v => Val::Series(Rc::new(self.series(&v, line, col, "this")?.iter().map(|x| f(*x)).collect())),
        })
    }

    fn binop(&self, op: &'static str, a: Val, b: Val, line: usize, col: usize) -> Result<Val, PineError> {
        match (&a, &b) {
            (Val::Num(x), Val::Num(y)) => Ok(Val::Num(backtest::op(op, *x, *y))),
            (Val::Bar(_), _) | (_, Val::Bar(_)) => match (lift(&a), lift(&b)) {
                (Some(x), Some(y)) => Ok(Val::Bar(Rc::new(D::Bin(op, x, y)))),
                _ => err(line, col, "a text or a colour is where a number was expected"),
            },
            _ => {
                let (x, y) = (self.series(&a, line, col, "this")?, self.series(&b, line, col, "this")?);
                Ok(Val::Series(Rc::new(x.iter().zip(y.iter()).map(|(x, y)| backtest::op(op, *x, *y)).collect())))
            }
        }
    }

    /// `c ? a : b`, for every kind of value.
    fn choose(&self, c: Val, a: Val, b: Val, line: usize, col: usize) -> Result<Val, PineError> {
        if let Val::Num(c) = c {
            return Ok(if c != 0.0 && !c.is_nan() { a } else { b });
        }
        match (&a, &b) {
            (Val::Str(_) | Val::Color(_), _) | (_, Val::Str(_) | Val::Color(_)) => return Ok(a),
            _ => {}
        }
        if matches!(c, Val::Bar(_)) || matches!(a, Val::Bar(_)) || matches!(b, Val::Bar(_)) {
            let (Some(c), Some(a), Some(b)) = (lift(&c), lift(&a), lift(&b)) else { return err(line, col, "this choice has no value on one side") };
            return Ok(Val::Bar(Rc::new(D::If(c, a, b))));
        }
        if let (Val::Num(x), Val::Num(y)) = (&a, &b)
            && x == y
        {
            return Ok(a);
        }
        let (c, a, b) = (self.series(&c, line, col, "this")?, self.series(&a, line, col, "this")?, self.series(&b, line, col, "this")?);
        Ok(Val::Series(Rc::new((0..self.n()).map(|i| if c[i] != 0.0 && !c[i].is_nan() { a[i] } else { b[i] }).collect())))
    }

    fn eval(&mut self, e: &Expr) -> Result<Val, PineError> {
        match e {
            Expr::Num(v) => Ok(Val::Num(*v)),
            Expr::Str(s) => Ok(Val::Str(s.clone())),
            Expr::Color(c) => Ok(Val::Color(c.clone())),
            Expr::Name(n, l, c) => self.name(n, *l, *c),
            Expr::Unary(op, x) => {
                let v = self.eval(x)?;
                let (line, col) = e.at();
                self.unop(op, v, line, col)
            }
            Expr::Binary(op, a, b) => {
                let (a, b) = (self.eval(a)?, self.eval(b)?);
                let (line, col) = e.at();
                self.binop(op, a, b, line, col)
            }
            Expr::Ternary(c, a, b) => {
                let (c, a, b) = (self.eval(c)?, self.eval(a)?, self.eval(b)?);
                let (line, col) = e.at();
                self.choose(c, a, b, line, col)
            }
            Expr::Index(x, n, line, col) => {
                let v = self.eval(x)?;
                let back = match self.eval(n)? {
                    Val::Num(k) if k >= 0.0 && k.fract() == 0.0 => k as usize,
                    _ => return err(*line, *col, "the number of bars back in x[n] must be a whole number"),
                };
                match v {
                    Val::Bar(d) => Ok(Val::Bar(Rc::new(D::Back(d, back)))),
                    Val::Num(x) => Ok(Val::Series(Rc::new((0..self.n()).map(|i| if i >= back { x } else { f64::NAN }).collect()))),
                    v => Ok(Val::Series(Rc::new(ta::back(&self.series(&v, *line, *col, "this")?, back)))),
                }
            }
            Expr::Call(name, args, line, col) => self.call(name, args, *line, *col),
        }
    }

    // ───── statements ─────

    fn exec(&mut self, stmts: &[Stmt]) -> Result<(), PineError> {
        for s in stmts {
            match s {
                Stmt::Do(e) => {
                    self.eval(e)?;
                }
                Stmt::Let { name, var, again, value, line, col } => self.assign(name, *var, *again, value, *line, *col)?,
                Stmt::If { branches, otherwise } => {
                    let outer = self.mask.clone();
                    let mut taken: Option<Val> = None;
                    for (cond, body) in branches {
                        let c = self.eval(cond)?;
                        let here = match &taken {
                            Some(t) => {
                                let not_taken = self.unop("not", t.clone(), 0, 0)?;
                                self.binop("and", not_taken, c.clone(), 0, 0)?
                            }
                            None => c.clone(),
                        };
                        self.conditions.push(cond.clone());
                        self.inside(&outer, here, body)?;
                        self.conditions.pop();
                        taken = Some(match taken {
                            Some(t) => self.binop("or", t, c, 0, 0)?,
                            None => c,
                        });
                    }
                    if let (Some(body), Some(t)) = (otherwise, taken) {
                        let here = self.unop("not", t, 0, 0)?;
                        for (cond, _) in branches {
                            self.conditions.push(cond.clone());
                        }
                        self.inside(&outer, here, body)?;
                        for _ in branches {
                            self.conditions.pop();
                        }
                    }
                    self.mask = outer;
                }
            }
        }
        Ok(())
    }

    /// Runs a block where `here` holds (and the `if`s around it): what it gives a new name lasts until its end.
    fn inside(&mut self, outer: &Option<Val>, here: Val, body: &[Stmt]) -> Result<(), PineError> {
        self.mask = Some(match outer {
            Some(o) => self.binop("and", o.clone(), here, 0, 0)?,
            None => here,
        });
        let before: HashSet<String> = self.names.keys().cloned().collect();
        self.exec(body)?;
        self.names.retain(|k, _| before.contains(k));
        Ok(())
    }

    fn assign(&mut self, name: &str, var: bool, again: bool, value: &Expr, line: usize, col: usize) -> Result<(), PineError> {
        let carried = self.vars.contains(name);
        if again {
            let Some(old) = self.names.get(name).cloned() else {
                return err(line, col, format!("{name} is given a new value with := before it has one: give it its first with ="));
            };
            let from_itself = value.reads(name, true) || (carried && (value.reads(name, false) || self.conditions.iter().any(|c| c.reads(name, false))));
            if from_itself {
                return err(
                    line,
                    col,
                    format!(
                        "{name} carries its value from one bar to the next and is worked out from itself here: Demido's engine works a whole series at a time and does not run that yet. Write it with ta.* functions (ta.cum for a running total, ta.barssince, ta.valuewhen)"
                    ),
                );
            }
            let v = self.eval(value)?;
            let new = match self.mask.clone() {
                None => v,
                // A `var` keeps what it was last given where the ifs do not hold; another name, its value of this bar.
                Some(mask) if carried => self.carry(mask, v, old, line, col)?,
                Some(mask) => self.choose(mask, v, old, line, col)?,
            };
            self.names.insert(name.to_string(), new);
            return Ok(());
        }
        let mut v = self.eval(value)?;
        if var {
            // A `var` takes its first value on the first bar only.
            if let Val::Series(s) = &v {
                v = Val::Num(s.first().copied().unwrap_or(f64::NAN));
            }
            self.vars.insert(name.to_string());
        } else {
            self.vars.remove(name);
        }
        self.names.insert(name.to_string(), v);
        Ok(())
    }

    /// A `var` given `v` where `mask` holds, and keeping its last value elsewhere.
    fn carry(&self, mask: Val, v: Val, old: Val, line: usize, col: usize) -> Result<Val, PineError> {
        let init = match &old {
            Val::Num(x) => *x,
            Val::Series(s) => s.first().copied().unwrap_or(f64::NAN),
            _ => f64::NAN,
        };
        if matches!(mask, Val::Bar(_)) || matches!(v, Val::Bar(_)) {
            let (Some(when), Some(value)) = (lift(&mask), lift(&v)) else { return err(line, col, "a carried value must be a number") };
            return Ok(Val::Bar(Rc::new(D::Carry { when, value, init, memo: RefCell::new(Vec::new()) })));
        }
        if let (Val::Str(_) | Val::Color(_), _) | (_, Val::Str(_) | Val::Color(_)) = (&v, &old) {
            return Ok(v);
        }
        let (m, v) = (self.series(&mask, line, col, "this")?, self.series(&v, line, col, "this")?);
        let mut last = init;
        Ok(Val::Series(Rc::new(
            (0..self.n())
                .map(|i| {
                    if m[i] != 0.0 && !m[i].is_nan() {
                        last = v[i];
                    }
                    last
                })
                .collect(),
        )))
    }

    // ───── calls ─────

    fn call(&mut self, name: &str, args: &[(Option<String>, Expr)], line: usize, col: usize) -> Result<Val, PineError> {
        let mut pos = Vec::new();
        let mut named = HashMap::new();
        for (n, e) in args {
            let v = self.eval(e)?;
            match n {
                Some(n) => {
                    named.insert(n.clone(), v);
                }
                None => pos.push(v),
            }
        }
        let arg = |i: usize, n: &str| -> Option<Val> { named.get(n).cloned().or_else(|| pos.get(i).cloned()) };
        let need = |i: usize, n: &str| -> Result<Val, PineError> { arg(i, n).ok_or_else(|| PineError { line, col, message: format!("{name} needs its \"{n}\"") }) };
        let text = |v: Option<Val>| match v {
            Some(Val::Str(s)) => Some(s),
            _ => None,
        };
        let number = |v: Option<Val>| match v {
            Some(Val::Num(x)) => Some(x),
            _ => None,
        };
        let src_len = |me: &Self, n_at: usize| -> Result<(Rc<Vec<f64>>, usize), PineError> {
            let src = me.series(&need(0, "source")?, line, col, name)?;
            let len = me.length(&need(n_at, "length")?, line, col, &format!("the length of {name}"))?;
            Ok((src, len))
        };
        let series = |v: Vec<f64>| Ok(Val::Series(Rc::new(v)));
        if name.starts_with("strategy.") && name != "strategy.risk" {
            return self.order(name, &pos, &named, line, col);
        }
        match name {
            "indicator" | "study" => {
                self.out.title = text(arg(0, "title")).unwrap_or_else(|| "Script".into());
                self.out.overlay = matches!(arg(2, "overlay"), Some(Val::Num(x)) if x != 0.0);
                Ok(Val::Nothing)
            }
            "strategy" => {
                self.out.title = text(arg(0, "title")).unwrap_or_else(|| "Strategy".into());
                self.out.overlay = matches!(arg(2, "overlay"), Some(Val::Num(x)) if x != 0.0);
                let d = Properties::default();
                let qty_type = text(arg(99, "default_qty_type")).unwrap_or(d.qty_type);
                if !["fixed", "cash", "percent_of_equity"].contains(&qty_type.as_str()) {
                    return err(line, col, "default_qty_type is strategy.fixed, strategy.cash or strategy.percent_of_equity");
                }
                let commission_type = text(arg(99, "commission_type")).unwrap_or(d.commission_type);
                if !["percent", "cash_per_contract", "cash_per_order"].contains(&commission_type.as_str()) {
                    return err(line, col, "commission_type is strategy.commission.percent, strategy.commission.cash_per_contract or strategy.commission.cash_per_order");
                }
                let initial_capital = number(arg(99, "initial_capital")).unwrap_or(d.initial_capital);
                if initial_capital <= 0.0 {
                    return err(line, col, "initial_capital must be more than 0");
                }
                self.strategy = Some(Properties {
                    initial_capital,
                    qty_type,
                    qty_value: number(arg(99, "default_qty_value")).unwrap_or(d.qty_value),
                    pyramiding: number(arg(6, "pyramiding")).map_or(1, |p| p.max(1.0) as u32),
                    commission_type,
                    commission_value: number(arg(99, "commission_value")).unwrap_or(0.0),
                    slippage_ticks: number(arg(99, "slippage")).unwrap_or(0.0),
                    mintick: self.mintick(),
                    process_orders_on_close: number(arg(99, "process_orders_on_close")).is_some_and(|x| x != 0.0),
                    risk_free_rate: number(arg(99, "risk_free_rate")).unwrap_or(d.risk_free_rate),
                    whole_units: self.ctx.whole_units,
                });
                Ok(Val::Nothing)
            }
            "input" | "input.int" | "input.float" | "input.bool" | "input.source" | "input.string" | "input.price" | "input.time" => match need(0, "defval")? {
                Val::Num(x) => Ok(Val::Num(x)),
                Val::Series(s) => Ok(Val::Series(s)),
                Val::Str(s) => Ok(Val::Str(s)),
                _ => err(line, col, format!("{name}'s first value must be its default")),
            },
            "timestamp" => {
                // timestamp(year, month, day, hour, minute), in UTC; or timestamp("2024-01-01").
                if let Some(Val::Str(s)) = arg(0, "dateString") {
                    let t = s
                        .parse::<jiff::Timestamp>()
                        .map(|t| t.as_millisecond())
                        .or_else(|_| s.parse::<jiff::civil::Date>().map_err(|_| ()).and_then(|d| d.to_zoned_datetime(jiff::tz::TimeZone::UTC).map(|z| z.timestamp().as_millisecond()).map_err(|_| ())));
                    return match t {
                        Ok(t) => Ok(Val::Num(t as f64)),
                        Err(_) => err(line, col, "timestamp's date is written \"2024-01-31\", or as timestamp(2024, 1, 31)"),
                    };
                }
                let at = |i: usize, n: &str, d: f64| match arg(i, n) {
                    Some(Val::Num(x)) => x,
                    _ => d,
                };
                let (y, m, d, h, mi) = (at(0, "year", f64::NAN), at(1, "month", 1.0), at(2, "day", 1.0), at(3, "hour", 0.0), at(4, "minute", 0.0));
                let t = jiff::civil::DateTime::new(y as i16, m as i8, d as i8, h as i8, mi as i8, 0, 0).and_then(|d| d.to_zoned_datetime(jiff::tz::TimeZone::UTC));
                match (y.is_finite() && (1..=9999).contains(&(y as i64)), t) {
                    (true, Ok(z)) => Ok(Val::Num(z.timestamp().as_millisecond() as f64)),
                    _ => err(line, col, "timestamp is written timestamp(year, month, day) or timestamp(year, month, day, hour, minute), in UTC"),
                }
            }
            "ta.sma" => src_len(self, 1).and_then(|(s, n)| series(ta::sma(&s, n))),
            "ta.ema" => src_len(self, 1).and_then(|(s, n)| series(ta::ema(&s, n))),
            "ta.rma" => src_len(self, 1).and_then(|(s, n)| series(ta::rma(&s, n))),
            "ta.wma" => src_len(self, 1).and_then(|(s, n)| series(ta::wma(&s, n))),
            "ta.rsi" => src_len(self, 1).and_then(|(s, n)| series(ta::rsi(&s, n))),
            "ta.stdev" => src_len(self, 1).and_then(|(s, n)| series(ta::stdev(&s, n))),
            "ta.cum" => series(ta::cum(&self.series(&need(0, "source")?, line, col, name)?)),
            "ta.barssince" => series(ta::barssince(&self.series(&need(0, "condition")?, line, col, name)?)),
            "ta.valuewhen" => {
                let cond = self.series(&need(0, "condition")?, line, col, name)?;
                let src = self.series(&need(1, "source")?, line, col, name)?;
                let k = match need(2, "occurrence")? {
                    Val::Num(k) if k >= 0.0 && k.fract() == 0.0 => k as usize,
                    _ => return err(line, col, "ta.valuewhen's occurrence is a whole number, 0 for the latest"),
                };
                series(ta::valuewhen(&cond, &src, k))
            }
            "ta.highest" | "ta.lowest" => {
                // ta.highest(length) is of high; ta.highest(source, length) of the source.
                let (src, len) = if pos.len() == 1 && named.is_empty() {
                    (self.series(&self.name(if name == "ta.highest" { "high" } else { "low" }, line, col)?, line, col, name)?, self.length(&pos[0], line, col, "the length")?)
                } else {
                    src_len(self, 1)?
                };
                series(if name == "ta.highest" { ta::highest(&src, len) } else { ta::lowest(&src, len) })
            }
            "ta.change" => {
                let src = self.series(&need(0, "source")?, line, col, name)?;
                let len = arg(1, "length").map(|v| self.length(&v, line, col, "the length of ta.change")).transpose()?.unwrap_or(1);
                series(ta::change(&src, len))
            }
            "ta.crossover" | "ta.crossunder" | "ta.cross" => {
                let (a, b) = (self.series(&need(0, "source1")?, line, col, name)?, self.series(&need(1, "source2")?, line, col, name)?);
                series(match name {
                    "ta.crossover" => ta::crossover(&a, &b),
                    "ta.crossunder" => ta::crossunder(&a, &b),
                    _ => ta::crossover(&a, &b).iter().zip(ta::crossunder(&a, &b)).map(|(x, y)| x.max(y)).collect(),
                })
            }
            "ta.atr" => {
                let len = self.length(&need(0, "length")?, line, col, "the length of ta.atr")?;
                let tr = self.series(&self.name("ta.tr", line, col)?, line, col, name)?;
                series(ta::rma(&tr, len))
            }
            "math.abs" | "math.sqrt" | "math.log" | "math.exp" | "math.round" | "math.floor" | "math.ceil" | "math.sign" => {
                let f: fn(f64) -> f64 = match name {
                    "math.abs" => f64::abs,
                    "math.sqrt" => f64::sqrt,
                    "math.log" => f64::ln,
                    "math.exp" => f64::exp,
                    "math.floor" => f64::floor,
                    "math.ceil" => f64::ceil,
                    "math.sign" => |x: f64| {
                        if x.is_nan() {
                            x
                        } else if x > 0.0 {
                            1.0
                        } else if x < 0.0 {
                            -1.0
                        } else {
                            0.0
                        }
                    },
                    _ => f64::round,
                };
                match need(0, "number")? {
                    Val::Num(x) => Ok(Val::Num(f(x))),
                    Val::Bar(d) => Ok(Val::Bar(Rc::new(D::F1(f, d)))),
                    v => series(self.series(&v, line, col, name)?.iter().map(|x| f(*x)).collect()),
                }
            }
            "math.max" | "math.min" | "math.pow" => {
                let (a, b) = (need(0, "number1")?, need(1, "number2")?);
                let f: fn(f64, f64) -> f64 = match name {
                    "math.max" => f64::max,
                    "math.min" => f64::min,
                    _ => f64::powf,
                };
                if let (Val::Num(x), Val::Num(y)) = (&a, &b) {
                    return Ok(Val::Num(f(*x, *y)));
                }
                if matches!(a, Val::Bar(_)) || matches!(b, Val::Bar(_)) {
                    let (Some(x), Some(y)) = (lift(&a), lift(&b)) else { return err(line, col, format!("{name} takes numbers")) };
                    return Ok(Val::Bar(Rc::new(D::F2(f, x, y))));
                }
                let (x, y) = (self.series(&a, line, col, name)?, self.series(&b, line, col, name)?);
                series(x.iter().zip(y.iter()).map(|(x, y)| f(*x, *y)).collect())
            }
            "nz" => {
                let r = match arg(1, "replacement") {
                    Some(Val::Num(r)) => r,
                    _ => 0.0,
                };
                match need(0, "source")? {
                    Val::Num(x) => Ok(Val::Num(if x.is_nan() { r } else { x })),
                    Val::Bar(d) => Ok(Val::Bar(Rc::new(D::Nz(d, r)))),
                    v => series(self.series(&v, line, col, name)?.iter().map(|x| if x.is_nan() { r } else { *x }).collect()),
                }
            }
            "na" => match need(0, "x")? {
                Val::Num(x) => Ok(Val::Num(x.is_nan() as u8 as f64)),
                Val::Bar(d) => Ok(Val::Bar(Rc::new(D::IsNa(d)))),
                v => series(self.series(&v, line, col, name)?.iter().map(|x| x.is_nan() as u8 as f64).collect()),
            },
            "color.new" => match need(0, "color")? {
                Val::Color(c) => Ok(Val::Color(c)),
                _ => err(line, col, "color.new's first value must be a colour"),
            },
            "plot" => {
                if self.mask.is_some() {
                    return err(line, col, "plot can not be inside an if: plot a value chosen with ?: at the top of the script instead (cond ? value : na)");
                }
                let v = need(0, "series")?;
                self.plotted += 1;
                let title = text(arg(1, "title")).unwrap_or_else(|| format!("Plot {}", self.plotted));
                let color = match arg(2, "color") {
                    Some(Val::Color(c)) => c,
                    _ => "#2962ff".into(),
                };
                if let Val::Bar(d) = v {
                    self.later.push((self.out.plots.len(), d));
                    self.out.plots.push(Plot { title, color, values: Vec::new() });
                    return Ok(Val::Nothing);
                }
                let values = self.series(&v, line, col, name)?;
                self.out.plots.push(Plot { title, color, values: values.iter().map(|v| (!v.is_nan() && v.is_finite()).then_some(*v)).collect() });
                Ok(Val::Nothing)
            }
            "hline" => {
                if self.mask.is_some() {
                    return err(line, col, "hline can not be inside an if");
                }
                let price = match need(0, "price")? {
                    Val::Num(p) => p,
                    _ => return err(line, col, "hline's price must be a number"),
                };
                let title = text(arg(1, "title")).unwrap_or_default();
                let color = match arg(2, "color") {
                    Some(Val::Color(c)) => c,
                    _ => "#787b86".into(),
                };
                self.out.hlines.push(Hline { price, title, color });
                Ok(Val::Nothing)
            }
            // An alert's condition does nothing on Demido's chart: alerts there are set on a price (M29).
            "alertcondition" | "alert" => Ok(Val::Nothing),
            other
                if other.starts_with("plotshape")
                    || other.starts_with("plotchar")
                    || other.starts_with("plotarrow")
                    || other.starts_with("bgcolor")
                    || other.starts_with("barcolor")
                    || other.starts_with("fill")
                    || other.starts_with("label.")
                    || other.starts_with("line.")
                    || other.starts_with("box.")
                    || other.starts_with("table.") =>
            {
                err(line, col, format!("{other} is not in Demido's engine yet: it draws only plot and hline (a strategy's trades are marked on the chart by themselves)"))
            }
            other if other.starts_with("request.") => err(line, col, format!("{other} is not in Demido's engine: a script reads only the chart it runs on")),
            other => err(line, col, format!("{other} is not known to Demido's engine. It knows: {KNOWN}")),
        }
    }

    /// A strategy's order, kept with the condition it is under, for the broker.
    fn order(&mut self, name: &str, pos: &[Val], named: &HashMap<String, Val>, line: usize, col: usize) -> Result<Val, PineError> {
        if self.strategy.is_none() {
            return err(line, col, format!("{name} belongs to a strategy: declare the script with strategy(…) in place of indicator(…)"));
        }
        let kind = match name {
            "strategy.entry" => Kind::Entry,
            "strategy.order" => Kind::Order,
            "strategy.exit" => Kind::Exit,
            "strategy.close" => Kind::Close,
            "strategy.close_all" => Kind::CloseAll,
            "strategy.cancel" => Kind::Cancel,
            "strategy.cancel_all" => Kind::CancelAll,
            other => {
                return err(
                    line,
                    col,
                    format!(
                        "{other} is not in Demido's engine yet. A strategy places orders with strategy.entry, strategy.order, strategy.exit, strategy.close, strategy.close_all, strategy.cancel and strategy.cancel_all"
                    ),
                );
            }
        };
        // Where each is, by position, as TradingView's reference has them.
        let place = |n: &str| -> usize {
            match (kind, n) {
                (_, "id") => 0,
                (Kind::Entry | Kind::Order, "direction") => 1,
                (Kind::Entry | Kind::Order, "qty") => 2,
                (Kind::Entry | Kind::Order, "limit") => 3,
                (Kind::Entry | Kind::Order, "stop") => 4,
                (Kind::Entry | Kind::Order, "comment") => 7,
                (Kind::Exit, "from_entry") => 1,
                (Kind::Exit, "qty") => 2,
                (Kind::Exit, "qty_percent") => 3,
                (Kind::Exit, "profit") => 4,
                (Kind::Exit, "limit") => 5,
                (Kind::Exit, "loss") => 6,
                (Kind::Exit, "stop") => 7,
                (Kind::Exit, "trail_price") => 8,
                (Kind::Exit, "trail_points") => 9,
                (Kind::Exit, "trail_offset") => 10,
                (Kind::Exit, "comment") => 12,
                (Kind::Close, "comment") => 1,
                (Kind::Close, "qty") => 2,
                (Kind::Close, "qty_percent") => 3,
                (Kind::CloseAll, "comment") => 0,
                _ => 99,
            }
        };
        let get = |n: &str| named.get(n).cloned().or_else(|| pos.get(place(n)).cloned());
        let numeric = |n: &str| -> Result<Option<Rc<D>>, PineError> {
            match get(n) {
                None => Ok(None),
                Some(v) => lift(&v).map(Some).ok_or_else(|| PineError { line, col, message: format!("{name}'s {n} must be a number") }),
            }
        };
        let id = match (kind, get("id")) {
            (Kind::CloseAll | Kind::CancelAll, _) => String::new(),
            (_, Some(Val::Str(s))) => s,
            (_, Some(_)) => return err(line, col, format!("{name}'s id is a text in quotes, such as \"Long\"")),
            (_, None) => return err(line, col, format!("{name} needs its id, a text in quotes such as \"Long\"")),
        };
        let long = match (kind, get("direction")) {
            (Kind::Entry | Kind::Order, Some(Val::Str(d))) if d == "long" || d == "short" => d == "long",
            (Kind::Entry | Kind::Order, _) => return err(line, col, format!("{name}'s direction is strategy.long or strategy.short")),
            _ => true,
        };
        let comment = match get("comment") {
            Some(Val::Str(s)) => Some(s),
            _ => None,
        };
        let from = match get("from_entry") {
            Some(Val::Str(s)) => Some(s),
            Some(_) => return err(line, col, "strategy.exit's from_entry is the id of an entry, a text in quotes"),
            None => None,
        };
        let (limit, stop, trail_price) = (numeric("limit")?, numeric("stop")?, numeric("trail_price")?);
        // Given as a price and in ticks, v6 goes by the one reached first; before it, the price was used while it was one.
        let in_ticks = |ticks: Option<Rc<D>>, price: &Option<Rc<D>>| match (ticks, price) {
            (Some(ticks), Some(price)) if self.version < 6 => Some(Rc::new(D::If(Rc::new(D::IsNa(price.clone())), ticks, Rc::new(D::Num(f64::NAN))))),
            (ticks, _) => ticks,
        };
        let call = Call {
            kind,
            id,
            from,
            long,
            when: Rc::new(D::Num(1.0)),
            qty: numeric("qty")?,
            qty_percent: numeric("qty_percent")?,
            profit: in_ticks(numeric("profit")?, &limit),
            loss: in_ticks(numeric("loss")?, &stop),
            trail_points: in_ticks(numeric("trail_points")?, &trail_price),
            limit,
            stop,
            trail_price,
            trail_offset: numeric("trail_offset")?,
            comment,
        };
        let trails = call.trail_offset.is_some() && (call.trail_price.is_some() || call.trail_points.is_some());
        if kind == Kind::Exit && !trails && [&call.limit, &call.stop, &call.profit, &call.loss].iter().all(|x| x.is_none()) {
            return err(line, col, "strategy.exit needs at least one of limit, stop, profit, loss, or trail_offset with trail_price or trail_points");
        }
        // Its condition: the ifs it is under, and `when` where a script still gives one (Pine before v6).
        let mut when = self.mask.clone().unwrap_or(Val::Num(1.0));
        if let Some(w) = named.get("when") {
            when = self.binop("and", when, w.clone(), line, col)?;
        }
        let Some(when) = lift(&when) else { return err(line, col, "the condition of an order must be true or false") };
        self.calls.push(Call { when, ..call });
        Ok(Val::Nothing)
    }
}

/// The version of Pine a script says it is written in (`//@version=5`); the newest when it says none.
fn version_of(source: &str) -> u32 {
    source.lines().find_map(|l| l.trim().strip_prefix("//")?.trim_start().strip_prefix("@version")?.trim_start().strip_prefix('=')?.trim().parse().ok()).unwrap_or(6)
}

/// Runs a script on a chart's candles.
pub fn run(source: &str, bars: &[Candle]) -> Result<Ran, PineError> {
    run_with(source, bars, Context::default())
}

/// Runs a script on a chart's candles, told what the chart is.
pub fn run_with(source: &str, bars: &[Candle], ctx: Context) -> Result<Ran, PineError> {
    if source.len() > 100_000 {
        return err(1, 1, "the script is longer than 100,000 characters");
    }
    let toks = lex(source)?;
    let mut p = Parser { toks, at: 0, statements: 0 };
    let stmts = p.block(0)?;
    let mut run = Run {
        bars,
        ctx,
        version: version_of(source),
        names: HashMap::new(),
        vars: HashSet::new(),
        out: Ran { title: "Script".into(), overlay: false, plots: Vec::new(), hlines: Vec::new(), strategy: None },
        plotted: 0,
        mask: None,
        conditions: Vec::new(),
        strategy: None,
        calls: Vec::new(),
        later: Vec::new(),
    };
    run.exec(&stmts)?;
    if let Some(props) = run.strategy.clone() {
        let (tested, hist) = backtest::run(bars, &run.calls, props);
        for (k, d) in std::mem::take(&mut run.later) {
            run.out.plots[k].values = (0..bars.len()).map(|i| Some(d.at(i, &hist)).filter(|v| v.is_finite())).collect();
        }
        if run.calls.is_empty() {
            return err(1, 1, "the strategy places no order: give it strategy.entry(…) under a condition (if …)");
        }
        run.out.strategy = Some(tested);
        return Ok(run.out);
    }
    if run.out.plots.is_empty() && run.out.hlines.is_empty() {
        return err(1, 1, "the script plots nothing: end it with plot(…)");
    }
    Ok(run.out)
}

#[cfg(test)]
mod tests;
