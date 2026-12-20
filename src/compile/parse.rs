//! ActionScript 2 source to a syntax tree.
use super::lex::{lex, Tok};

#[derive(Clone, Debug)]
pub enum E {
    Num(f64),
    Str(String),
    Bool(bool),
    Null,
    Undef,
    Id(String),
    /// A register, used by the class set-up code only.
    Reg(u8),
    Member(Box<E>, Box<E>),
    Call(Box<E>, Vec<E>),
    New(Box<E>, Vec<E>),
    Array(Vec<E>),
    Object(Vec<(String, E)>),
    Unary(&'static str, Box<E>),
    /// `++` or `--`, and whether it comes first.
    Step(bool, bool, Box<E>),
    Binary(&'static str, Box<E>, Box<E>),
    Ternary(Box<E>, Box<E>, Box<E>),
    /// `=` or a compound operator without its `=`.
    Assign(Option<&'static str>, Box<E>, Box<E>),
    Func(Box<Func>),
}

#[derive(Clone, Debug, Default)]
pub struct Func {
    pub name: String,
    pub params: Vec<String>,
    pub body: Vec<S>,
    pub uses_super: bool,
    pub uses_arguments: bool,
}

#[derive(Clone, Debug)]
pub enum S {
    Expr(E),
    Var(Vec<(String, Option<E>)>),
    If(E, Vec<S>, Vec<S>),
    While(E, Vec<S>),
    DoWhile(Vec<S>, E),
    For(Vec<S>, Option<E>, Vec<E>, Vec<S>),
    ForIn(String, bool, E, Vec<S>),
    Switch(E, Vec<(Option<E>, Vec<S>)>),
    Break,
    Continue,
    Return(Option<E>),
    Throw(E),
    Try(Vec<S>, Option<(String, Vec<S>)>, Option<Vec<S>>),
    With(E, Vec<S>),
    Block(Vec<S>),
    Func(Func),
    Extends(E, E),
    Implements(E, Vec<E>),
}

pub struct Class {
    pub name: String,
    pub extends: Option<String>,
    pub implements: Vec<String>,
    pub members: Vec<Member>,
}

pub enum Member {
    Var { name: String, is_static: bool, value: Option<E> },
    Method { is_static: bool, kind: &'static str, func: Func },
}

pub enum Source {
    Script(Vec<S>),
    Class(Class),
}

struct P {
    t: Vec<(Tok, usize)>,
    i: usize,
    /// Which functions have shown a use of `super` or `arguments` so far.
    uses: Vec<(bool, bool)>,
}

pub fn parse(src: &str) -> Result<Source, String> {
    let mut p = P { t: lex(src)?, i: 0, uses: vec![(false, false)] };
    p.skip_imports();
    if p.is_id("class") || p.is_id("interface") || ((p.is_id("public") || p.is_id("dynamic")) && p.peek_at(1).is_some_and(|t| matches!(t, Tok::Id(c) if c == "class"))) {
        let c = p.class()?;
        return Ok(Source::Class(c));
    }
    let mut out = Vec::new();
    while *p.peek() != Tok::End {
        out.push(p.stmt()?);
    }
    Ok(Source::Script(out))
}

type R<T> = Result<T, String>;

impl P {
    fn peek(&self) -> &Tok {
        &self.t[self.i].0
    }

    fn peek_at(&self, n: usize) -> Option<&Tok> {
        self.t.get(self.i + n).map(|t| &t.0)
    }

    fn line(&self) -> usize {
        self.t[self.i].1
    }

    fn err<T>(&self, what: &str) -> R<T> {
        let found = match self.peek() {
            Tok::End => "the end of the script".to_string(),
            Tok::Id(s) => format!("`{s}`"),
            Tok::Op(o) => format!("`{o}`"),
            Tok::Num(n) => format!("`{n}`"),
            Tok::Str(s) => format!("\"{s}\""),
        };
        Err(format!("line {}: expected {what}, found {found}", self.line()))
    }

    fn next(&mut self) -> Tok {
        let t = self.t[self.i].0.clone();
        if self.i + 1 < self.t.len() {
            self.i += 1;
        }
        t
    }

    fn is_op(&self, o: &str) -> bool {
        matches!(self.peek(), Tok::Op(x) if *x == o)
    }

    fn is_id(&self, s: &str) -> bool {
        matches!(self.peek(), Tok::Id(x) if x == s)
    }

    fn eat_op(&mut self, o: &str) -> bool {
        let yes = self.is_op(o);
        if yes {
            self.next();
        }
        yes
    }

    fn eat_id(&mut self, s: &str) -> bool {
        let yes = self.is_id(s);
        if yes {
            self.next();
        }
        yes
    }

    fn expect(&mut self, o: &str) -> R<()> {
        if self.eat_op(o) { Ok(()) } else { self.err(&format!("`{o}`")) }
    }

    fn ident(&mut self) -> R<String> {
        match self.peek().clone() {
            Tok::Id(s) => {
                self.next();
                Ok(s)
            }
            _ => self.err("a name"),
        }
    }

    fn skip_imports(&mut self) {
        while self.is_id("import") {
            while !self.is_op(";") && *self.peek() != Tok::End {
                self.next();
            }
            self.eat_op(";");
        }
    }

    /// `a.b.c`
    fn dotted(&mut self) -> R<String> {
        let mut s = self.ident()?;
        while self.eat_op(".") {
            s = format!("{s}.{}", self.ident()?);
        }
        Ok(s)
    }

    /// An optional `: Type`, which is dropped.
    fn type_note(&mut self) -> R<()> {
        if self.eat_op(":") {
            self.dotted()?;
        }
        Ok(())
    }

    fn block(&mut self) -> R<Vec<S>> {
        self.expect("{")?;
        let mut out = Vec::new();
        while !self.is_op("}") {
            if *self.peek() == Tok::End {
                return self.err("`}`");
            }
            out.push(self.stmt()?);
        }
        self.next();
        Ok(out)
    }

    /// One statement, or a braced list of them.
    fn body(&mut self) -> R<Vec<S>> {
        if self.is_op("{") { self.block() } else { Ok(vec![self.stmt()?]) }
    }

    fn function(&mut self, named: bool) -> R<Func> {
        let name = if named || matches!(self.peek(), Tok::Id(_)) { self.ident()? } else { String::new() };
        self.expect("(")?;
        let mut params = Vec::new();
        while !self.is_op(")") {
            params.push(self.ident()?);
            self.type_note()?;
            if !self.eat_op(",") {
                break;
            }
        }
        self.expect(")")?;
        self.type_note()?;
        self.uses.push((false, false));
        let body = self.block();
        let (uses_super, uses_arguments) = self.uses.pop().unwrap_or_default();
        Ok(Func { name, params, body: body?, uses_super, uses_arguments })
    }

    fn var_list(&mut self) -> R<Vec<(String, Option<E>)>> {
        let mut list = Vec::new();
        loop {
            let name = self.ident()?;
            self.type_note()?;
            let value = if self.eat_op("=") { Some(self.assign()?) } else { None };
            list.push((name, value));
            if !self.eat_op(",") {
                break;
            }
        }
        Ok(list)
    }

    fn stmt(&mut self) -> R<S> {
        let Tok::Id(word) = self.peek().clone() else {
            if self.is_op("{") {
                return Ok(S::Block(self.block()?));
            }
            if self.eat_op(";") {
                return Ok(S::Block(Vec::new()));
            }
            return self.expr_stmt();
        };
        // A keyword only starts a statement when what follows fits it.
        let next_is = |p: &P, o: &str| matches!(p.peek_at(1), Some(Tok::Op(x)) if *x == o);
        match word.as_str() {
            "var" => {
                self.next();
                let v = self.var_list()?;
                self.eat_op(";");
                Ok(S::Var(v))
            }
            "function" if matches!(self.peek_at(1), Some(Tok::Id(_))) => {
                self.next();
                Ok(S::Func(self.function(true)?))
            }
            "if" if next_is(self, "(") => {
                self.next();
                self.next();
                let c = self.expr()?;
                self.expect(")")?;
                let then = self.body()?;
                let other = if self.eat_id("else") { self.body()? } else { Vec::new() };
                Ok(S::If(c, then, other))
            }
            "while" if next_is(self, "(") => {
                self.next();
                self.next();
                let c = self.expr()?;
                self.expect(")")?;
                Ok(S::While(c, self.body()?))
            }
            "do" => {
                self.next();
                let body = self.body()?;
                if !self.eat_id("while") {
                    return self.err("`while`");
                }
                self.expect("(")?;
                let c = self.expr()?;
                self.expect(")")?;
                self.eat_op(";");
                Ok(S::DoWhile(body, c))
            }
            "for" if next_is(self, "(") => self.for_loop(),
            "switch" if next_is(self, "(") => self.switch(),
            "break" => {
                self.next();
                self.eat_op(";");
                Ok(S::Break)
            }
            "continue" => {
                self.next();
                self.eat_op(";");
                Ok(S::Continue)
            }
            "return" => {
                self.next();
                let v = if self.is_op(";") || self.is_op("}") || *self.peek() == Tok::End { None } else { Some(self.expr()?) };
                self.eat_op(";");
                Ok(S::Return(v))
            }
            "throw" => {
                self.next();
                let v = self.expr()?;
                self.eat_op(";");
                Ok(S::Throw(v))
            }
            "try" => {
                self.next();
                let body = self.block()?;
                let mut catch = None;
                if self.eat_id("catch") {
                    self.expect("(")?;
                    let name = self.ident()?;
                    self.type_note()?;
                    self.expect(")")?;
                    catch = Some((name, self.block()?));
                }
                let fin = if self.eat_id("finally") { Some(self.block()?) } else { None };
                if catch.is_none() && fin.is_none() {
                    return self.err("`catch` or `finally`");
                }
                Ok(S::Try(body, catch, fin))
            }
            "with" if next_is(self, "(") => {
                self.next();
                self.next();
                let o = self.expr()?;
                self.expect(")")?;
                Ok(S::With(o, self.block()?))
            }
            "import" => {
                self.skip_imports();
                Ok(S::Block(Vec::new()))
            }
            _ => self.expr_stmt(),
        }
    }

    fn expr_stmt(&mut self) -> R<S> {
        let e = self.expr()?;
        if !self.eat_op(";") && !self.is_op("}") && *self.peek() != Tok::End {
            // Statements may also be separated by a line break alone.
            if self.i > 0 && self.t[self.i - 1].1 == self.line() {
                return self.err("`;`");
            }
        }
        Ok(S::Expr(e))
    }

    fn for_loop(&mut self) -> R<S> {
        self.next();
        self.expect("(")?;
        // for (var x in o) and for (x in o)
        let mark = self.i;
        let has_var = self.eat_id("var");
        if let Tok::Id(name) = self.peek().clone() {
            self.next();
            self.type_note()?;
            if self.eat_id("in") {
                let o = self.expr()?;
                self.expect(")")?;
                return Ok(S::ForIn(name, has_var, o, self.body()?));
            }
        }
        self.i = mark;
        let mut init = Vec::new();
        if !self.is_op(";") {
            if self.eat_id("var") {
                init.push(S::Var(self.var_list()?));
            } else {
                loop {
                    init.push(S::Expr(self.assign()?));
                    if !self.eat_op(",") {
                        break;
                    }
                }
            }
        }
        self.expect(";")?;
        let cond = if self.is_op(";") { None } else { Some(self.expr()?) };
        self.expect(";")?;
        let mut step = Vec::new();
        while !self.is_op(")") {
            step.push(self.assign()?);
            if !self.eat_op(",") {
                break;
            }
        }
        self.expect(")")?;
        Ok(S::For(init, cond, step, self.body()?))
    }

    fn switch(&mut self) -> R<S> {
        self.next();
        self.expect("(")?;
        let d = self.expr()?;
        self.expect(")")?;
        self.expect("{")?;
        let mut cases: Vec<(Option<E>, Vec<S>)> = Vec::new();
        while !self.eat_op("}") {
            let test = if self.eat_id("case") {
                Some(self.expr()?)
            } else if self.eat_id("default") {
                None
            } else {
                return self.err("`case`, `default` or `}`");
            };
            self.expect(":")?;
            let mut body = Vec::new();
            while !self.is_op("}") && !self.is_id("case") && !self.is_id("default") {
                if *self.peek() == Tok::End {
                    return self.err("`}`");
                }
                body.push(self.stmt()?);
            }
            cases.push((test, body));
        }
        Ok(S::Switch(d, cases))
    }

    pub fn expr(&mut self) -> R<E> {
        let mut e = self.assign()?;
        // The comma operator keeps the last value.
        while self.eat_op(",") {
            let next = self.assign()?;
            e = E::Binary(",", Box::new(e), Box::new(next));
        }
        Ok(e)
    }

    fn assign(&mut self) -> R<E> {
        let left = self.ternary()?;
        let op = match self.peek() {
            Tok::Op(o) if matches!(*o, "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>=" | ">>>=") => *o,
            _ => return Ok(left),
        };
        if !matches!(left, E::Id(_) | E::Member(..) | E::Reg(_)) {
            return self.err("something that can be assigned to before `=`");
        }
        self.next();
        let right = self.assign()?;
        let compound = (op != "=").then(|| &op[..op.len() - 1]);
        let compound = compound.map(|c| ["+", "-", "*", "/", "%", "&", "|", "^", "<<", ">>", ">>>"].into_iter().find(|x| *x == c).unwrap_or("+"));
        Ok(E::Assign(compound, Box::new(left), Box::new(right)))
    }

    fn ternary(&mut self) -> R<E> {
        let c = self.binary(0)?;
        if !self.eat_op("?") {
            return Ok(c);
        }
        let a = self.assign()?;
        self.expect(":")?;
        let b = self.assign()?;
        Ok(E::Ternary(Box::new(c), Box::new(a), Box::new(b)))
    }

    /// The operator at the cursor with its binding strength, if it is a binary one.
    fn binary_op(&self) -> Option<(&'static str, u8)> {
        const TABLE: &[(&str, u8)] = &[
            ("||", 1), ("or", 1), ("&&", 2), ("and", 2), ("|", 3), ("^", 4), ("&", 5), ("==", 6), ("!=", 6), ("===", 6),
            ("!==", 6), ("eq", 6), ("ne", 6), ("<", 7), (">", 7), ("<=", 7), (">=", 7), ("lt", 7), ("gt", 7), ("le", 7),
            ("ge", 7), ("instanceof", 7), ("<<", 8), (">>", 8), (">>>", 8), ("+", 9), ("-", 9), ("add", 9), ("*", 10),
            ("/", 10), ("%", 10), ("<>", 6),
        ];
        let name = match self.peek() {
            Tok::Op(o) => *o,
            Tok::Id(s) => s.as_str(),
            _ => return None,
        };
        TABLE.iter().find(|(n, _)| *n == name).map(|&(n, p)| (n, p))
    }

    fn binary(&mut self, min: u8) -> R<E> {
        let mut left = self.unary()?;
        while let Some((op, power)) = self.binary_op() {
            if power <= min {
                break;
            }
            self.next();
            let right = self.binary(power)?;
            let op = match op {
                "or" => "||",
                "and" => "&&",
                "<>" => "!=",
                o => o,
            };
            left = E::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> R<E> {
        match self.peek().clone() {
            Tok::Op(o @ ("!" | "-" | "+" | "~")) => {
                self.next();
                let v = self.unary()?;
                Ok(match (o, v) {
                    ("-", E::Num(n)) => E::Num(-n),
                    (_, v) => E::Unary(o, Box::new(v)),
                })
            }
            Tok::Op(o @ ("++" | "--")) => {
                self.next();
                let v = self.unary()?;
                Ok(E::Step(o == "++", true, Box::new(v)))
            }
            Tok::Id(w) if matches!(w.as_str(), "typeof" | "void" | "delete") && !matches!(self.peek_at(1), Some(Tok::Op("=" | ":" | "," | ")" | ";"))) => {
                self.next();
                let v = self.unary()?;
                let name = match w.as_str() {
                    "typeof" => "typeof",
                    "void" => "void",
                    _ => "delete",
                };
                Ok(E::Unary(name, Box::new(v)))
            }
            _ => self.postfix(),
        }
    }

    fn postfix(&mut self) -> R<E> {
        let e = self.chain()?;
        if (self.is_op("++") || self.is_op("--")) && self.t[self.i].1 == self.t[self.i.saturating_sub(1)].1 {
            let up = self.is_op("++");
            self.next();
            return Ok(E::Step(up, false, Box::new(e)));
        }
        Ok(e)
    }

    fn args(&mut self) -> R<Vec<E>> {
        let mut list = Vec::new();
        while !self.is_op(")") {
            list.push(self.assign()?);
            if !self.eat_op(",") {
                break;
            }
        }
        self.expect(")")?;
        Ok(list)
    }

    fn chain(&mut self) -> R<E> {
        let mut e = if self.is_id("new") {
            self.next();
            let mut target = self.primary()?;
            loop {
                if self.eat_op(".") {
                    let k = self.ident()?;
                    target = E::Member(Box::new(target), Box::new(E::Str(k)));
                } else if self.eat_op("[") {
                    let k = self.expr()?;
                    self.expect("]")?;
                    target = E::Member(Box::new(target), Box::new(k));
                } else {
                    break;
                }
            }
            let args = if self.eat_op("(") { self.args()? } else { Vec::new() };
            E::New(Box::new(target), args)
        } else {
            self.primary()?
        };
        loop {
            if self.eat_op(".") {
                let k = self.ident()?;
                e = E::Member(Box::new(e), Box::new(E::Str(k)));
            } else if self.eat_op("[") {
                let k = self.expr()?;
                self.expect("]")?;
                e = E::Member(Box::new(e), Box::new(k));
            } else if self.eat_op("(") {
                let args = self.args()?;
                e = E::Call(Box::new(e), args);
            } else {
                return Ok(e);
            }
        }
    }

    fn primary(&mut self) -> R<E> {
        match self.next() {
            Tok::Num(n) => Ok(E::Num(n)),
            Tok::Str(s) => Ok(E::Str(s)),
            Tok::Op("(") => {
                let e = self.expr()?;
                self.expect(")")?;
                Ok(e)
            }
            Tok::Op("[") => {
                let mut list = Vec::new();
                while !self.is_op("]") {
                    list.push(self.assign()?);
                    if !self.eat_op(",") {
                        break;
                    }
                }
                self.expect("]")?;
                Ok(E::Array(list))
            }
            Tok::Op("{") => {
                let mut fields = Vec::new();
                while !self.is_op("}") {
                    let key = match self.next() {
                        Tok::Id(s) | Tok::Str(s) => s,
                        Tok::Num(n) => n.to_string(),
                        _ => {
                            self.i -= 1;
                            return self.err("a field name");
                        }
                    };
                    self.expect(":")?;
                    fields.push((key, self.assign()?));
                    if !self.eat_op(",") {
                        break;
                    }
                }
                self.expect("}")?;
                Ok(E::Object(fields))
            }
            Tok::Id(w) => match w.as_str() {
                "true" => Ok(E::Bool(true)),
                "false" => Ok(E::Bool(false)),
                "null" => Ok(E::Null),
                "undefined" => Ok(E::Undef),
                "function" => {
                    Ok(E::Func(Box::new(self.function(false)?)))
                }
                _ => {
                    if let Some(u) = self.uses.last_mut() {
                        u.0 |= w == "super";
                        u.1 |= w == "arguments";
                    }
                    Ok(E::Id(w))
                }
            },
            _ => {
                self.i = self.i.saturating_sub(1);
                self.err("a value")
            }
        }
    }

    fn class(&mut self) -> R<Class> {
        while self.is_id("public") || self.is_id("dynamic") {
            self.next();
        }
        if self.is_id("interface") {
            return Err(format!("line {}: interfaces cannot be compiled yet", self.line()));
        }
        self.next();
        let name = self.dotted()?;
        let extends = if self.eat_id("extends") { Some(self.dotted()?) } else { None };
        let mut implements = Vec::new();
        if self.eat_id("implements") {
            loop {
                implements.push(self.dotted()?);
                if !self.eat_op(",") {
                    break;
                }
            }
        }
        self.expect("{")?;
        let mut members = Vec::new();
        while !self.eat_op("}") {
            let mut is_static = false;
            while let Tok::Id(m) = self.peek().clone() {
                match m.as_str() {
                    "static" => is_static = true,
                    "public" | "private" | "dynamic" => {}
                    _ => break,
                }
                self.next();
            }
            if self.eat_id("var") {
                for (name, value) in self.var_list()? {
                    members.push(Member::Var { name, is_static, value });
                }
                self.eat_op(";");
            } else if self.eat_id("function") {
                let mut kind = "";
                for k in ["get", "set"] {
                    if self.is_id(k) && matches!(self.peek_at(1), Some(Tok::Id(_))) {
                        self.next();
                        kind = k;
                    }
                }
                let func = self.function(true)?;
                members.push(Member::Method { is_static, kind, func });
            } else {
                return self.err("`var`, `function` or `}`");
            }
        }
        Ok(Class { name, extends, implements, members })
    }
}
