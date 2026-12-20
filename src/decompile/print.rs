//! Prints the syntax tree with FFDec's layout: three spaces, braces on their
//! own lines, no spaces after commas in calls.
use super::class::{Class, Member};
use super::{is_name, Expr, Func, Stmt};

const MAX_TEXT: usize = 4 << 20;
const ASSIGN: u8 = 2;
const TERNARY: u8 = 3;
const UNARY: u8 = 14;
const PRIMARY: u8 = 16;

#[derive(Default)]
struct Printer {
    out: String,
    indent: usize,
}

fn quote(s: &str) -> String {
    let mut t = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => { t.push('\\'); t.push(c) }
            '\n' => t.push_str("\\n"),
            '\r' => t.push_str("\\r"),
            '\t' => t.push_str("\\t"),
            c => t.push(c),
        }
    }
    t.push('"');
    t
}

fn precedence(e: &Expr) -> u8 {
    match e {
        Expr::Assign(..) => ASSIGN,
        Expr::Ternary(..) => TERNARY,
        // Shown in parentheses under `*` and `/`, as `(- c) / 2`.
        Expr::Binary("-", _, a, _) if is_zero(a) => 11,
        Expr::Step(..) => 12,
        Expr::Binary(_, p, ..) => *p,
        Expr::Unary("!", inner) if inverted(inner).is_some() => inverted(inner).map_or(UNARY, |i| i.1),
        Expr::Unary(..) => UNARY,
        _ => PRIMARY,
    }
}

fn is_zero(e: &Expr) -> bool {
    matches!(e, Expr::Number(n) if n == "0")
}

/// The single operator that says "not this comparison".
fn inverted(e: &Expr) -> Option<(&'static str, u8)> {
    match e {
        Expr::Binary("==", p, ..) => Some(("!=", *p)),
        Expr::Binary("===", p, ..) => Some(("!==", *p)),
        Expr::Binary("<", p, ..) => Some((">=", *p)),
        Expr::Binary(">", p, ..) => Some(("<=", *p)),
        _ => None,
    }
}

impl Printer {
    fn line(&mut self, text: &str) {
        if self.out.len() < MAX_TEXT {
            let width = self.indent * 3;
            self.out.extend(std::iter::repeat_n(' ', width));
            self.out.push_str(text);
            self.out.push('\n');
        }
    }

    fn expr(&mut self, e: &Expr, min: u8) -> String {
        let wrapped = precedence(e) < min;
        let text = self.bare(e);
        if wrapped { format!("({text})") } else { text }
    }

    fn list(&mut self, items: &[Expr]) -> String {
        items.iter().map(|a| self.expr(a, TERNARY)).collect::<Vec<_>>().join(",")
    }

    fn bare(&mut self, e: &Expr) -> String {
        match e {
            Expr::Number(n) => n.clone(),
            Expr::Str(s) => quote(s),
            Expr::Word(w) => (*w).to_string(),
            Expr::Name(n) | Expr::Local(n) => n.clone(),
            Expr::Eval(v) => format!("eval({})", self.expr(v, ASSIGN)),
            Expr::Member(object, key) => {
                let base = self.expr(object, PRIMARY);
                match &**key {
                    Expr::Str(s) if is_name(s) => format!("{base}.{s}"),
                    key => format!("{base}[{}]", self.expr(key, ASSIGN)),
                }
            }
            Expr::Call(f, args) => {
                let f = self.expr(f, PRIMARY);
                format!("{f}({})", self.list(args))
            }
            Expr::New(f, args) => {
                let f = self.expr(f, PRIMARY);
                format!("new {f}({})", self.list(args))
            }
            Expr::Array(items) => format!("[{}]", self.list(items)),
            Expr::Object(fields) => {
                let fields: Vec<String> = fields.iter().map(|(k, v)| format!("{k}:{}", self.expr(v, TERNARY))).collect();
                format!("{{{}}}", fields.join(","))
            }
            Expr::Unary("!", inner) => match (inverted(inner), &**inner) {
                (Some((op, p)), Expr::Binary(_, _, a, b)) => format!("{} {op} {}", self.expr(a, p), self.expr(b, p + 1)),
                _ => format!("!{}", self.expr(inner, UNARY)),
            },
            Expr::Step(op, v) => format!("{} {op} 1", self.expr(v, 12)),
            Expr::Unary(op, v) => format!("{op}{}", self.expr(v, UNARY)),
            Expr::Binary("-", _, a, b) if is_zero(a) => format!("- {}", self.expr(b, UNARY)),
            Expr::Binary(op, p, a, b) => {
                // && and || group either way; the rest only to the left.
                let right = if matches!(*op, "&&" | "||") { *p } else { *p + 1 };
                format!("{} {op} {}", self.expr(a, *p), self.expr(b, right))
            }
            Expr::Ternary(c, a, b) => format!("{} ? {} : {}", self.expr(c, TERNARY + 1), self.expr(a, TERNARY + 1), self.expr(b, TERNARY)),
            Expr::Assign(to, value) => self.assignment(to, value),
            Expr::Function(f) => self.function_value(f),
            Expr::Enumerate(v) | Expr::EnumerationDone(v) => self.expr(v, ASSIGN),
            Expr::Unknown => "§§pop()".to_string(),
        }
    }

    /// `a = b`, or `a += b` when the value starts with the target.
    fn assignment(&mut self, to: &Expr, value: &Expr) -> String {
        let target = self.expr(to, PRIMARY);
        if let Expr::Binary(op @ ("+" | "-" | "*" | "/" | "%" | "&" | "|" | "^" | "<<" | ">>" | ">>>"), _, a, b) = value {
            if **a == *to {
                return format!("{target} {op}= {}", self.expr(b, ASSIGN));
            }
        }
        format!("{target} = {}", self.expr(value, ASSIGN))
    }

    /// An anonymous function inside an expression. The closing brace lines up
    /// with the statement that holds it.
    fn function_value(&mut self, f: &Func) -> String {
        let mut inner = Printer { out: String::new(), indent: self.indent };
        inner.braced(&f.body);
        format!("function({})\n{}", f.params.join(", "), inner.out.trim_end_matches('\n'))
    }

    fn braced(&mut self, body: &[Stmt]) {
        self.line("{");
        self.indent += 1;
        self.statements(body);
        self.indent -= 1;
        self.line("}");
    }

    fn statements(&mut self, body: &[Stmt]) {
        for s in body {
            self.statement(s);
        }
    }

    fn function(&mut self, head: &str, f: &Func) {
        self.line(&format!("{head}({})", f.params.join(", ")));
        self.braced(&f.body);
    }

    fn if_chain(&mut self, head: &str, condition: &Expr, then: &[Stmt], other: &[Stmt]) {
        let c = self.expr(condition, ASSIGN);
        self.line(&format!("{head}({c})"));
        self.braced(then);
        match other {
            [] => {}
            [Stmt::If(c, a, b)] => self.if_chain("else if", c, a, b),
            other => {
                self.line("else");
                self.braced(other);
            }
        }
    }

    fn statement(&mut self, s: &Stmt) {
        match s {
            Stmt::Expr(Expr::Function(f)) if !f.name.is_empty() => self.function(&format!("function {}", f.name), f),
            Stmt::Expr(e) => {
                let t = self.expr(e, ASSIGN);
                self.line(&format!("{t};"));
            }
            Stmt::Var(name, value) => {
                let n = self.expr(name, PRIMARY);
                match value {
                    Some(v) => {
                        let v = self.expr(v, ASSIGN);
                        self.line(&format!("var {n} = {v};"));
                    }
                    None => self.line(&format!("var {n};")),
                }
            }
            Stmt::Assign(to, value) => {
                let t = self.assignment(to, value);
                self.line(&format!("{t};"));
            }
            Stmt::If(c, a, b) => self.if_chain("if", c, a, b),
            Stmt::While(c, body) => {
                let c = self.expr(c, ASSIGN);
                self.line(&format!("while({c})"));
                self.braced(body);
            }
            Stmt::DoWhile(body, c) => {
                self.line("do");
                self.braced(body);
                let c = self.expr(c, ASSIGN);
                self.line(&format!("while({c});"));
            }
            Stmt::ForIn { declare, key, object, body } => {
                let (k, o) = (self.expr(key, PRIMARY), self.expr(object, ASSIGN));
                let var = if *declare { "var " } else { "" };
                self.line(&format!("for({var}{k} in {o})"));
                self.braced(body);
            }
            Stmt::With(target, body) => {
                let t = self.expr(target, ASSIGN);
                self.line(&format!("with({t})"));
                self.braced(body);
            }
            Stmt::Try(body, catch, finally) => {
                self.line("try");
                self.braced(body);
                if let Some((name, body)) = catch {
                    self.line(&format!("catch({name})"));
                    self.braced(body);
                }
                if let Some(body) = finally {
                    self.line("finally");
                    self.braced(body);
                }
            }
            Stmt::Return(v) => match v {
                Some(v) => {
                    let v = self.expr(v, ASSIGN);
                    self.line(&format!("return {v};"));
                }
                None => self.line("return;"),
            },
            Stmt::Throw(v) => {
                let v = self.expr(v, ASSIGN);
                self.line(&format!("throw {v};"));
            }
            Stmt::Break => self.line("break;"),
            Stmt::Continue => self.line("continue;"),
            Stmt::Extends(child, parent) => {
                let (c, p) = (self.expr(child, PRIMARY), self.expr(parent, PRIMARY));
                self.line(&format!("{c} extends {p};"));
            }
            Stmt::Implements(class, list) => {
                let (c, l) = (self.expr(class, PRIMARY), self.list(list));
                self.line(&format!("{c} implements {l};"));
            }
            Stmt::Line(text) => self.line(text),
        }
    }
}

pub(super) fn expression(e: &Expr) -> String {
    Printer::default().expr(e, ASSIGN)
}

pub(super) fn script(body: &[Stmt]) -> String {
    let mut p = Printer::default();
    p.statements(body);
    p.out
}

pub(super) fn class(c: &Class) -> String {
    let mut p = Printer::default();
    let mut head = format!("class {}", c.name);
    if let Some(parent) = &c.extends {
        head = format!("{head} extends {parent}");
    }
    if !c.implements.is_empty() {
        head = format!("{head} implements {}", c.implements.join(","));
    }
    p.line(&head);
    p.line("{");
    p.indent = 1;
    for name in &c.fields {
        p.line(&format!("var {name};"));
    }
    for m in &c.members {
        if let Member::Value { name, is_static, value } = m {
            let v = match value {
                Expr::Word("undefined") => String::new(),
                value => format!(" = {}", p.expr(value, ASSIGN)),
            };
            let s = if *is_static { "static " } else { "" };
            p.line(&format!("{s}var {name}{v};"));
        }
    }
    p.function(&format!("function {}", c.short_name()), &c.constructor);
    for m in &c.members {
        if let Member::Method { name, is_static, accessor, function } = m {
            let s = if *is_static { "static " } else { "" };
            p.function(&format!("{s}function {accessor}{name}"), function);
        }
    }
    for s in &c.rest {
        p.statement(s);
    }
    p.indent = 0;
    p.line("}");
    p.out
}
