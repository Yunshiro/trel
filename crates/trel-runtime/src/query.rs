//! A tiny, constrained query language for `expect state`.
//!
//! Grammar:
//! ```text
//! query := path ( '|' quant '(' '.' path op literal ')' | op literal )?
//! quant := any | all
//! op    := == | != | < | <= | > | >= | contains
//! ```
//! Examples: `tasks.total == 3`, `tasks.items | any(.title == "Buy milk")`,
//! `dialog.name == "TaskForm"`.

use serde_json::Value;
use trel_core::UserError;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Ident(String),
    Str(String),
    Num(f64),
    Dot,
    Pipe,
    LParen,
    RParen,
    Op(String),
}

fn syntax(message: impl Into<String>) -> UserError {
    UserError::new("expect/query", message)
}

fn tokenize(input: &str) -> Result<Vec<Token>, UserError> {
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '.' => {
                out.push(Token::Dot);
                i += 1;
            }
            '|' => {
                out.push(Token::Pipe);
                i += 1;
            }
            '(' => {
                out.push(Token::LParen);
                i += 1;
            }
            ')' => {
                out.push(Token::RParen);
                i += 1;
            }
            '"' => {
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < chars.len() {
                    let ch = chars[i];
                    if ch == '\\' && i + 1 < chars.len() {
                        let next = chars[i + 1];
                        s.push(match next {
                            'n' => '\n',
                            't' => '\t',
                            '"' => '"',
                            '\\' => '\\',
                            other => other,
                        });
                        i += 2;
                        continue;
                    }
                    if ch == '"' {
                        closed = true;
                        i += 1;
                        break;
                    }
                    s.push(ch);
                    i += 1;
                }
                if !closed {
                    return Err(syntax("unterminated string literal"));
                }
                out.push(Token::Str(s));
            }
            '=' | '!' | '<' | '>' => {
                let mut op = String::new();
                op.push(c);
                i += 1;
                if i < chars.len() && chars[i] == '=' {
                    op.push('=');
                    i += 1;
                }
                match op.as_str() {
                    "==" | "!=" | "<" | "<=" | ">" | ">=" => out.push(Token::Op(op)),
                    "=" => return Err(syntax("use `==` for equality")),
                    "!" => return Err(syntax("unexpected `!`; use `!=`")),
                    other => return Err(syntax(format!("unknown operator `{other}`"))),
                }
            }
            _ if c.is_ascii_digit()
                || (c == '-' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit()) =>
            {
                let start = i;
                i += 1;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                let text: String = chars[start..i].iter().collect();
                let n: f64 = text
                    .parse()
                    .map_err(|_| syntax(format!("invalid number `{text}`")))?;
                out.push(Token::Num(n));
            }
            _ if c.is_ascii_alphabetic() || c == '_' => {
                let start = i;
                i += 1;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                match word.as_str() {
                    "true" => out.push(Token::Ident("true".into())), // resolved as keyword literal below
                    _ => out.push(Token::Ident(word)),
                }
            }
            other => return Err(syntax(format!("unexpected character `{other}`"))),
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
enum Lit {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Contains,
}

#[derive(Clone, Debug)]
struct Compare {
    path: Vec<String>,
    op: Op,
    lit: Lit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Quant {
    Any,
    All,
}

#[derive(Clone, Debug)]
enum Expr {
    Compare(Compare),
    Quant {
        path: Vec<String>,
        quant: Quant,
        pred: Compare,
    },
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn expect(&mut self, token: Token, what: &str) -> Result<(), UserError> {
        match self.next() {
            Some(t) if t == token => Ok(()),
            Some(t) => Err(syntax(format!("expected {what}, found {t:?}"))),
            None => Err(syntax(format!("expected {what}, found end of query"))),
        }
    }

    fn parse_path(&mut self) -> Result<Vec<String>, UserError> {
        let mut parts = Vec::new();
        loop {
            match self.next() {
                Some(Token::Ident(name)) if name != "true" && name != "false" && name != "null" => {
                    parts.push(name)
                }
                Some(other) => {
                    return Err(syntax(format!("expected a field name, found {other:?}")))
                }
                None => return Err(syntax("expected a field path")),
            }
            if self.peek() == Some(&Token::Dot) {
                self.next();
            } else {
                break;
            }
        }
        Ok(parts)
    }

    fn parse_op(&mut self) -> Result<Op, UserError> {
        match self.next() {
            Some(Token::Op(op)) => Ok(match op.as_str() {
                "==" => Op::Eq,
                "!=" => Op::Ne,
                "<" => Op::Lt,
                "<=" => Op::Le,
                ">" => Op::Gt,
                ">=" => Op::Ge,
                _ => unreachable!(),
            }),
            Some(Token::Ident(word)) if word == "contains" => Ok(Op::Contains),
            Some(other) => Err(syntax(format!(
                "expected a comparison operator, found {other:?}"
            ))),
            None => Err(syntax("expected a comparison operator")),
        }
    }

    fn parse_lit(&mut self) -> Result<Lit, UserError> {
        match self.next() {
            Some(Token::Str(s)) => Ok(Lit::Str(s)),
            Some(Token::Num(n)) => Ok(Lit::Num(n)),
            Some(Token::Ident(word)) => match word.as_str() {
                "true" => Ok(Lit::Bool(true)),
                "false" => Ok(Lit::Bool(false)),
                "null" => Ok(Lit::Null),
                other => Err(syntax(format!(
                    "expected a literal (string, number, true, false, null), found `{other}`"
                ))),
            },
            Some(other) => Err(syntax(format!("expected a literal, found {other:?}"))),
            None => Err(syntax("expected a literal")),
        }
    }

    fn parse_expr(&mut self) -> Result<Expr, UserError> {
        let path = self.parse_path()?;
        if self.peek() == Some(&Token::Pipe) {
            self.next();
            let quant = match self.next() {
                Some(Token::Ident(w)) if w == "any" => Quant::Any,
                Some(Token::Ident(w)) if w == "all" => Quant::All,
                Some(other) => {
                    return Err(syntax(format!("expected `any` or `all`, found {other:?}")))
                }
                None => return Err(syntax("expected `any` or `all`")),
            };
            self.expect(Token::LParen, "`(`")?;
            self.expect(Token::Dot, "`.` before the predicate path")?;
            let pred_path = self.parse_path()?;
            let op = self.parse_op()?;
            let lit = self.parse_lit()?;
            self.expect(Token::RParen, "`)`")?;
            Ok(Expr::Quant {
                path,
                quant,
                pred: Compare {
                    path: pred_path,
                    op,
                    lit,
                },
            })
        } else {
            let op = self.parse_op()?;
            let lit = self.parse_lit()?;
            Ok(Expr::Compare(Compare { path, op, lit }))
        }
    }
}

fn resolve<'a>(root: &'a Value, path: &[String]) -> Result<&'a Value, UserError> {
    let mut cur = root;
    for part in path {
        cur = cur
            .get(part.as_str())
            .ok_or_else(|| syntax(format!("path `{}` does not exist", path.join("."))))?;
    }
    Ok(cur)
}

fn values_equal(value: &Value, lit: &Lit) -> bool {
    match (value, lit) {
        (Value::Null, Lit::Null) => true,
        (Value::Bool(a), Lit::Bool(b)) => a == b,
        (Value::Number(a), Lit::Num(b)) => a.as_f64().map(|x| x == *b).unwrap_or(false),
        (Value::String(a), Lit::Str(b)) => a == b,
        _ => false,
    }
}

fn compare(value: &Value, op: Op, lit: &Lit) -> Result<bool, UserError> {
    match op {
        Op::Eq => Ok(values_equal(value, lit)),
        Op::Ne => Ok(!values_equal(value, lit)),
        Op::Lt | Op::Le | Op::Gt | Op::Ge => {
            let ord: std::cmp::Ordering = match (value, lit) {
                (Value::Number(a), Lit::Num(b)) => a
                    .as_f64()
                    .and_then(|x| x.partial_cmp(b))
                    .ok_or_else(|| syntax("non-finite number"))?,
                (Value::String(a), Lit::Str(b)) => a.cmp(b),
                _ => {
                    return Err(syntax(format!(
                        "cannot order {value} against {}",
                        match lit {
                            Lit::Null => "null".to_string(),
                            Lit::Bool(b) => b.to_string(),
                            Lit::Num(n) => n.to_string(),
                            Lit::Str(s) => format!("\"{s}\""),
                        }
                    )))
                }
            };
            Ok(match op {
                Op::Lt => ord.is_lt(),
                Op::Le => ord.is_le(),
                Op::Gt => ord.is_gt(),
                Op::Ge => ord.is_ge(),
                _ => unreachable!(),
            })
        }
        Op::Contains => match (value, lit) {
            (Value::String(haystack), Lit::Str(needle)) => Ok(haystack.contains(needle)),
            (Value::Array(items), lit) => Ok(items.iter().any(|item| values_equal(item, lit))),
            _ => Err(syntax(
                "`contains` expects a string or array on the left and a literal on the right",
            )),
        },
    }
}

fn eval_compare(root: &Value, cmp: &Compare) -> Result<bool, UserError> {
    let value = resolve(root, &cmp.path)?;
    compare(value, cmp.op, &cmp.lit)
}

/// Evaluates a state query. Returns `Ok(false)` when the assertion simply does not hold and
/// `Err` when the query itself is malformed or references a missing path.
pub fn evaluate(state: &Value, query: &str) -> Result<bool, UserError> {
    let tokens = tokenize(query)?;
    if tokens.is_empty() {
        return Err(syntax("empty query"));
    }
    let mut parser = Parser { tokens, pos: 0 };
    let expr = parser.parse_expr()?;
    if parser.peek().is_some() {
        return Err(syntax("unexpected trailing tokens in query"));
    }
    match expr {
        Expr::Compare(cmp) => eval_compare(state, &cmp),
        Expr::Quant { path, quant, pred } => {
            let value = resolve(state, &path)?;
            let items = value
                .as_array()
                .ok_or_else(|| syntax(format!("`{}` is not an array", path.join("."))))?;
            match quant {
                Quant::Any => {
                    for item in items {
                        if eval_compare(item, &pred)? {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                }
                Quant::All => {
                    for item in items {
                        if !eval_compare(item, &pred)? {
                            return Ok(false);
                        }
                    }
                    Ok(true)
                }
            }
        }
    }
}
