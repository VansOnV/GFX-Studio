//! ActionScript 2 bytecode to readable source, laid out like FFDec.
//!
//! Bytecode is first read into a small syntax tree, then classes are rebuilt
//! from the compiler's prototype code, and the tree is printed. The output is
//! for reading, not for compiling back: anything that does not fit a known
//! shape is marked with a `// goto` or `// unknown` comment.
use crate::pcode::{block_sizes, split, Cursor, Op};
use std::collections::{BTreeSet, HashSet};

mod class;
mod print;

const MAX_NESTING: u32 = 60;
/// Expression trees are copied by duplicate instructions; this bounds them.
const MAX_WEIGHT: usize = 20_000;

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Expr {
    Number(String),
    Str(String),
    Word(&'static str),
    /// A variable, parameter, `this`, `super` and the like.
    Name(String),
    /// A local variable kept in a register.
    Local(String),
    /// `eval(x)`.
    Eval(Box<Expr>),
    Member(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    New(Box<Expr>, Vec<Expr>),
    Array(Vec<Expr>),
    Object(Vec<(String, Expr)>),
    Unary(&'static str, Box<Expr>),
    /// `x + 1` or `x - 1` from the increment and decrement instructions.
    Step(&'static str, Box<Expr>),
    Binary(&'static str, u8, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    Assign(Box<Expr>, Box<Expr>),
    Function(Box<Func>),
    /// The object a for..in walks, before and after its end test.
    Enumerate(Box<Expr>),
    EnumerationDone(Box<Expr>),
    Unknown,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Func {
    pub name: String,
    pub params: Vec<String>,
    pub body: Vec<Stmt>,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Stmt {
    Expr(Expr),
    Var(Expr, Option<Expr>),
    Assign(Expr, Expr),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    DoWhile(Vec<Stmt>, Expr),
    ForIn { declare: bool, key: Expr, object: Expr, body: Vec<Stmt> },
    With(Expr, Vec<Stmt>),
    Try(Vec<Stmt>, Option<(String, Vec<Stmt>)>, Option<Vec<Stmt>>),
    Return(Option<Expr>),
    Throw(Expr),
    Break,
    Continue,
    Extends(Expr, Expr),
    Implements(Expr, Vec<Expr>),
    /// A line written as it is.
    Line(String),
}

fn is_name(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
        && s.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

/// The variable a name expression refers to.
fn variable(v: Expr) -> Expr {
    match v {
        Expr::Str(s) if is_name(&s) => Expr::Name(s),
        v => Expr::Eval(Box::new(v)),
    }
}

fn member(object: Expr, key: Expr) -> Expr {
    Expr::Member(Box::new(object), Box::new(key))
}

fn not(v: Expr) -> Expr {
    Expr::Unary("!", Box::new(v))
}

/// The condition under which a jump is not taken.
fn negate(v: Expr) -> Expr {
    match v {
        Expr::Unary("!", inner) => *inner,
        v => not(v),
    }
}

fn weight(e: &Expr) -> usize {
    1 + match e {
        Expr::Eval(a) | Expr::Unary(_, a) | Expr::Step(_, a) | Expr::Enumerate(a) | Expr::EnumerationDone(a) => weight(a),
        Expr::Member(a, b) | Expr::Binary(_, _, a, b) | Expr::Assign(a, b) => weight(a) + weight(b),
        Expr::Ternary(a, b, c) => weight(a) + weight(b) + weight(c),
        Expr::Call(a, l) | Expr::New(a, l) => weight(a) + l.iter().map(weight).sum::<usize>(),
        Expr::Array(l) => l.iter().map(weight).sum(),
        Expr::Object(l) => l.iter().map(|f| weight(&f.1)).sum(),
        Expr::Function(f) => f.body.len() * 8,
        _ => 0,
    }
}

#[derive(Clone, Copy)]
struct Loop {
    start: usize,
    end: usize,
}

struct Function<'a> {
    ops: &'a [Op<'a>],
    pool: Vec<String>,
    registers: Vec<String>,
    /// Register 0, which compilers use as a scratch value.
    scratch: Expr,
}

type Stack = Vec<Expr>;

fn pop(stack: &mut Stack) -> Expr {
    stack.pop().unwrap_or(Expr::Unknown)
}

impl<'a> Function<'a> {
    /// Index of the first instruction at or after a byte position.
    fn index(&self, at: usize) -> usize {
        self.ops.partition_point(|o| o.at < at)
    }

    fn target(&self, o: &Op) -> usize {
        let d = o.data;
        let offset = if d.len() == 2 { i16::from_le_bytes([d[0], d[1]]) } else { 0 };
        (o.next as isize + isize::from(offset)).max(0) as usize
    }

    fn register(&self, n: u8) -> Expr {
        if n == 0 {
            return self.scratch.clone();
        }
        match self.registers.get(usize::from(n)) {
            Some(s) if !s.is_empty() => Expr::Name(s.clone()),
            _ => Expr::Local(format!("_loc{n}_")),
        }
    }

    /// `StoreRegister 0; SetMember; Push reg:0`, starting before index `i`.
    fn chains(&self, i: usize, o: &Op) -> bool {
        o.data.first() == Some(&0)
            && self.ops.get(i).is_some_and(|s| matches!(s.code, 0x1d | 0x4f))
            && self.ops.get(i + 1).is_some_and(|p| p.code == 0x96 && p.data == [4u8, 0])
    }

    fn push_values(&mut self, data: &[u8], stack: &mut Stack) -> Option<()> {
        let mut c = Cursor { data, pos: 0 };
        while !c.done() {
            let v = match c.u8()? {
                0 => Expr::Str(String::from_utf8_lossy(c.cstr()?).into_owned()),
                1 => Expr::Number(format!("{}", f32::from_le_bytes(c.take(4)?.try_into().ok()?))),
                2 => Expr::Word("null"),
                3 => Expr::Word("undefined"),
                4 => {
                    let n = c.u8()?;
                    self.register(n)
                }
                5 => Expr::Word(if c.u8()? == 0 { "false" } else { "true" }),
                6 => {
                    let b = c.take(8)?;
                    let hi = u64::from(u32::from_le_bytes(b[..4].try_into().ok()?));
                    let lo = u64::from(u32::from_le_bytes(b[4..].try_into().ok()?));
                    Expr::Number(format!("{}", f64::from_bits(hi << 32 | lo)))
                }
                7 => Expr::Number(format!("{}", i32::from_le_bytes(c.take(4)?.try_into().ok()?))),
                t @ (8 | 9) => {
                    let i = if t == 8 { usize::from(c.u8()?) } else { usize::from(c.u16()?) };
                    Expr::Str(self.pool.get(i)?.clone())
                }
                _ => return None,
            };
            stack.push(v);
        }
        Some(())
    }

    /// Reads the statements between two byte positions. Values left on the
    /// stack are returned, which is how ternaries and `&&` are read.
    fn block(&mut self, from: usize, to: usize, lp: Option<Loop>, stack: &mut Stack, out: &mut Vec<Stmt>, nesting: u32) {
        if nesting > MAX_NESTING {
            out.push(Stmt::Line("// too deeply nested to show".into()));
            return;
        }
        let ops = self.ops;
        let mut i = self.index(from);
        // Where the current statement began, for finding loop conditions.
        let mut statement = from;
        while i < ops.len() && ops[i].at < to {
            let o = &ops[i];
            if stack.is_empty() {
                statement = o.at;
                // A later backward `if` to here makes this a do..while.
                let back = ops[i..].iter().take_while(|x| x.at < to)
                    .filter(|x| x.code == 0x9d && self.target(x) == o.at && x.at > o.at)
                    .last();
                if let Some(back) = back.filter(|_| lp.is_none_or(|l| l.start != o.at)) {
                    let (end_at, after) = (back.at, back.next);
                    let (mut inner, mut body) = (Vec::new(), Vec::new());
                    self.block(o.at, end_at, Some(Loop { start: o.at, end: after }), &mut inner, &mut body, nesting + 1);
                    out.push(Stmt::DoWhile(body, pop(&mut inner)));
                    i = self.index(after);
                    continue;
                }
            }
            i += 1;
            match o.code {
                0x99 => {
                    let t = self.target(o);
                    match lp {
                        Some(l) if t == l.end => out.push(Stmt::Break),
                        Some(l) if t == l.start => out.push(Stmt::Continue),
                        _ if t == o.next => {}
                        _ => out.push(Stmt::Line(format!("// goto {t}"))),
                    }
                }
                0x9d => i = self.branch(o, i, to, lp, statement, stack, out, nesting),
                0x9b | 0x8e | 0x94 | 0x8f => i = self.nested(o, stack, out, nesting),
                0x87 if self.chains(i, o) && stack.len() >= 3 => {
                    // a = b = value: the value goes through register 0.
                    let (value, key, object) = (pop(stack), pop(stack), pop(stack));
                    let target = if ops[i].code == 0x4f { member(object, key) } else {
                        stack.push(object);
                        variable(key)
                    };
                    stack.push(Expr::Assign(Box::new(target), Box::new(value)));
                    i += 2;
                }
                0x87 => {
                    let n = o.data.first().copied().unwrap_or(0);
                    let value = pop(stack);
                    if n == 0 {
                        self.scratch = value.clone();
                        stack.push(value);
                        continue;
                    }
                    let target = self.register(n);
                    let dropped = ops.get(i).is_some_and(|next| next.code == 0x17 && next.at < to);
                    if target == value {
                        stack.push(value);
                    } else if dropped {
                        out.push(Stmt::Assign(target, value));
                        i += 1;
                    } else {
                        // The value is used as well as stored.
                        stack.push(Expr::Assign(Box::new(target), Box::new(value)));
                    }
                }
                _ => self.simple(o, stack, out),
            }
        }
    }

    #[expect(clippy::too_many_arguments, reason = "the state of one branch")]
    fn branch(&mut self, o: &Op, i: usize, to: usize, lp: Option<Loop>, statement: usize, stack: &mut Stack, out: &mut Vec<Stmt>, nesting: u32) -> usize {
        let ops = self.ops;
        let target = self.target(o);
        let popped = pop(stack);
        if target < o.next {
            // The clean-up loop a compiler adds before leaving a for..in early.
            let cleanup = i >= 3 && ops[i - 2].code == 0x12;
            if !cleanup {
                out.push(Stmt::Line(format!("// conditional goto {target}")));
            }
            return i;
        }
        // && and ||: duplicate, test, drop, evaluate the right side.
        let duplicated = i >= 2 && (ops[i - 2].code == 0x4c || (ops[i - 2].code == 0x12 && i >= 3 && ops[i - 3].code == 0x4c));
        if duplicated && ops.get(i).is_some_and(|n| n.code == 0x17) {
            let and = ops[i - 2].code == 0x12;
            let left = pop(stack);
            let mut inner = Vec::new();
            self.block(ops[i].next, target, lp, &mut inner, out, nesting + 1);
            let (op, prec) = if and { ("&&", 5) } else { ("||", 4) };
            stack.push(Expr::Binary(op, prec, Box::new(left), Box::new(pop(&mut inner))));
            return self.index(target);
        }
        let end = self.index(target);
        // The jump just before the target tells loops and else apart.
        let last = end.checked_sub(1).filter(|&j| j >= i && ops[j].code == 0x99);
        if let Some(j) = last {
            let after = self.target(&ops[j]);
            if let Expr::EnumerationDone(object) = &popped {
                if after < o.at {
                    let (key, body_at) = self.loop_variable(i).unwrap_or((Expr::Name("$key".into()), o.next));
                    let mut body = Vec::new();
                    self.block(body_at, ops[j].at, Some(Loop { start: after, end: target }), &mut Vec::new(), &mut body, nesting + 1);
                    out.push(Stmt::ForIn { declare: false, key, object: (**object).clone(), body });
                    return end;
                }
            }
            if after == statement {
                let mut body = Vec::new();
                self.block(o.next, ops[j].at, Some(Loop { start: after, end: target }), &mut Vec::new(), &mut body, nesting + 1);
                out.push(Stmt::While(negate(popped), body));
                return end;
            }
            let leaves_loop = lp.is_some_and(|l| after == l.end || after == l.start);
            if after > target && after <= to && !leaves_loop {
                let condition = negate(popped);
                let (mut then, mut other) = (Vec::new(), Vec::new());
                let (mut a, mut b) = (Vec::new(), Vec::new());
                self.block(o.next, ops[j].at, lp, &mut a, &mut then, nesting + 1);
                self.block(target, after, lp, &mut b, &mut other, nesting + 1);
                if then.is_empty() && other.is_empty() && a.len() == 1 && b.len() == 1 {
                    stack.push(Expr::Ternary(Box::new(condition), Box::new(pop(&mut a)), Box::new(pop(&mut b))));
                } else {
                    then.extend(a.into_iter().map(Stmt::Expr));
                    other.extend(b.into_iter().map(Stmt::Expr));
                    if matches!(then.last(), Some(Stmt::Return(_))) {
                        // No `else` is needed after a return.
                        out.push(Stmt::If(condition, then, Vec::new()));
                        out.append(&mut other);
                    } else {
                        out.push(Stmt::If(condition, then, other));
                    }
                }
                return self.index(after);
            }
        }
        if target > to {
            out.push(match lp {
                Some(l) if target == l.end => Stmt::If(popped, vec![Stmt::Break], Vec::new()),
                _ => Stmt::If(popped, vec![Stmt::Line(format!("// goto {target}"))], Vec::new()),
            });
            return i;
        }
        let mut body = Vec::new();
        let mut left = Vec::new();
        self.block(o.next, target, lp, &mut left, &mut body, nesting + 1);
        // A result that is only dropped after the block, as in a skipped call.
        body.extend(left.into_iter().filter(|e| matches!(e, Expr::Call(..))).map(Stmt::Expr));
        // FFDec keeps the test of an empty `if` as written, unless it is a
        // negated `&&` or `||`.
        let joined = matches!(&popped, Expr::Unary("!", e) if matches!(**e, Expr::Binary("&&" | "||", ..)));
        let condition = if target == o.next && !joined { popped } else { negate(popped) };
        out.push(Stmt::If(condition, body, Vec::new()));
        end
    }

    /// The store of the key at the top of a for..in body.
    fn loop_variable(&mut self, i: usize) -> Option<(Expr, usize)> {
        let ops = self.ops;
        let first = ops.get(i)?;
        if first.code == 0x87 {
            let n = *first.data.first()?;
            let pop = ops.get(i + 1).filter(|p| p.code == 0x17)?;
            return Some((self.register(n), pop.next));
        }
        if first.code != 0x96 {
            return None;
        }
        let mut stack = Vec::new();
        self.push_values(first.data, &mut stack)?;
        let set = ops.get(i + 1)?;
        // Push register 0; StoreRegister n; Pop: the key goes to a local register.
        if set.code == 0x87 && stack.len() == 1 {
            let n = *set.data.first()?;
            let pop = ops.get(i + 2).filter(|p| p.code == 0x17)?;
            return Some((self.register(n), pop.next));
        }
        match (set.code, stack.len()) {
            // name, key, SetVariable (the key being the scratch register).
            (0x1d | 0x3c, 2) => Some((variable(stack.swap_remove(0)), set.next)),
            _ => None,
        }
    }

    /// Functions, `with` and `try`, whose bodies follow the instruction.
    fn nested(&mut self, o: &Op, stack: &mut Stack, out: &mut Vec<Stmt>, nesting: u32) -> usize {
        let sizes = block_sizes(o).unwrap_or_default();
        let total: usize = sizes.iter().sum();
        let end = o.next + total;
        let mut c = Cursor { data: o.data, pos: 0 };
        let text = |b: Option<&[u8]>| String::from_utf8_lossy(b.unwrap_or_default()).into_owned();
        match o.code {
            0x94 => {
                let target = pop(stack);
                let mut body = Vec::new();
                self.block(o.next, end, None, &mut Vec::new(), &mut body, nesting + 1);
                out.push(Stmt::With(target, body));
            }
            0x8f => {
                let flags = c.u8().unwrap_or(0);
                c.take(6);
                let caught = if flags & 4 != 0 {
                    match self.register(c.u8().unwrap_or(0)) {
                        Expr::Name(n) | Expr::Local(n) => n,
                        _ => "error".into(),
                    }
                } else {
                    text(c.cstr())
                };
                let mut at = o.next;
                let mut parts = Vec::new();
                for size in &sizes {
                    let mut body = Vec::new();
                    self.block(at, at + size, None, &mut Vec::new(), &mut body, nesting + 1);
                    at += size;
                    parts.push(body);
                }
                parts.resize(3, Vec::new());
                let finally = parts.pop().filter(|_| flags & 2 != 0);
                let catch = parts.pop().filter(|_| flags & 1 != 0);
                out.push(Stmt::Try(parts.pop().unwrap_or_default(), catch.map(|b| (caught, b)), finally));
            }
            code => {
                let name = text(c.cstr());
                let count = c.u16().unwrap_or(0);
                let mut params = Vec::new();
                let mut registers = Vec::new();
                if code == 0x8e {
                    let n = usize::from(c.u8().unwrap_or(0));
                    let flags = c.u16().unwrap_or(0);
                    registers = vec![String::new(); n.max(1)];
                    // Preloaded values take registers from 1, in this order.
                    let mut next = 1;
                    for (bit, what) in [(1, "this"), (4, "arguments"), (0x10, "super"), (0x40, "_root"), (0x80, "_parent"), (0x100, "_global")] {
                        if flags & bit != 0 && next < registers.len() {
                            registers[next] = what.into();
                            next += 1;
                        }
                    }
                    for _ in 0..count {
                        let register = usize::from(c.u8().unwrap_or(0));
                        let param = text(c.cstr());
                        if register > 0 && register < registers.len() {
                            registers[register] = param.clone();
                        }
                        params.push(param);
                    }
                } else {
                    for _ in 0..count {
                        params.push(text(c.cstr()));
                    }
                }
                let mut inner = Function { ops: self.ops, pool: self.pool.clone(), registers, scratch: Expr::Unknown };
                let mut body = Vec::new();
                inner.block(o.next, end, None, &mut Vec::new(), &mut body, nesting + 1);
                declare_locals(&mut body);
                let function = Expr::Function(Box::new(Func { name: name.clone(), params, body }));
                if name.is_empty() {
                    stack.push(function);
                } else {
                    out.push(Stmt::Expr(function));
                }
            }
        }
        self.index(end)
    }

    fn simple(&mut self, o: &Op, stack: &mut Stack, out: &mut Vec<Stmt>) {
        macro_rules! pop {
            () => {
                pop(stack)
            };
        }
        macro_rules! binary {
            ($op:expr, $prec:expr) => {{
                let (b, a) = (pop!(), pop!());
                let e = Expr::Binary($op, $prec, Box::new(a), Box::new(b));
                stack.push(if weight(&e) > MAX_WEIGHT { Expr::Unknown } else { e });
            }};
        }
        macro_rules! args {
            () => {{
                let n = match pop!() {
                    Expr::Number(n) => n.parse::<usize>().unwrap_or(0).min(4096),
                    _ => 0,
                };
                (0..n).map(|_| pop!()).collect::<Vec<Expr>>()
            }};
        }
        match o.code {
            0x00 => {}
            0x88 => {
                let mut c = Cursor { data: o.data, pos: 0 };
                let n = c.u16().unwrap_or(0);
                self.pool = (0..n).map_while(|_| c.cstr().map(|s| String::from_utf8_lossy(s).into_owned())).collect();
            }
            0x96 => {
                if self.push_values(o.data, stack).is_none() {
                    out.push(Stmt::Line("// unknown value pushed".into()));
                }
            }
            0x17 => match pop!() {
                e @ (Expr::Call(..) | Expr::New(..) | Expr::Assign(..)) => out.push(Stmt::Expr(e)),
                e @ Expr::Word("true" | "false") => out.push(Stmt::Expr(e)),
                _ => {}
            },
            0x1c => {
                let n = pop!();
                stack.push(variable(n));
            }
            0x1d => {
                let (v, n) = (pop!(), pop!());
                out.push(Stmt::Assign(variable(n), v));
            }
            0x3c => {
                let (v, n) = (pop!(), pop!());
                out.push(Stmt::Var(variable(n), (v != Expr::Word("undefined")).then_some(v)));
            }
            0x41 => {
                let n = pop!();
                out.push(Stmt::Var(variable(n), None));
            }
            0x4e => {
                let (k, obj) = (pop!(), pop!());
                stack.push(member(obj, k));
            }
            0x4f => {
                let (v, k, obj) = (pop!(), pop!(), pop!());
                out.push(Stmt::Assign(member(obj, k), v));
            }
            0x3d => {
                let name = pop!();
                let args = args!();
                stack.push(Expr::Call(Box::new(variable(name)), args));
            }
            0x52 | 0x53 => {
                let (method, object) = (pop!(), pop!());
                let args = args!();
                let blank = matches!(&method, Expr::Word("undefined")) || matches!(&method, Expr::Str(s) if s.is_empty());
                let callee = Box::new(if blank { object } else { member(object, method) });
                stack.push(if o.code == 0x53 { Expr::New(callee, args) } else { Expr::Call(callee, args) });
            }
            0x40 => {
                let name = pop!();
                let args = args!();
                stack.push(Expr::New(Box::new(variable(name)), args));
            }
            0x42 => {
                let items = args!();
                stack.push(Expr::Array(items));
            }
            0x43 => {
                let n = match pop!() {
                    Expr::Number(n) => n.parse::<usize>().unwrap_or(0).min(4096),
                    _ => 0,
                };
                let mut fields: Vec<(String, Expr)> = (0..n).map(|_| {
                    let (v, k) = (pop!(), pop!());
                    let k = match k {
                        Expr::Str(s) if is_name(&s) => s,
                        k => print::expression(&k),
                    };
                    (k, v)
                }).collect();
                fields.reverse();
                stack.push(Expr::Object(fields));
            }
            0x3a => {
                let (k, obj) = (pop!(), pop!());
                let e = Expr::Unary("delete ", Box::new(member(obj, k)));
                // Used as a statement far more often than as a value.
                out.push(Stmt::Expr(e));
            }
            0x3b => {
                let n = pop!();
                out.push(Stmt::Expr(Expr::Unary("delete ", Box::new(variable(n)))));
            }
            0x0a | 0x47 => binary!("+", 12),
            0x21 => binary!("add", 12),
            0x0b => binary!("-", 12),
            0x0c => binary!("*", 13),
            0x0d => binary!("/", 13),
            0x3f => binary!("%", 13),
            0x0e | 0x49 => {
                let (b, a) = (pop!(), pop!());
                stack.push(match (a, b) {
                    (Expr::Enumerate(object), Expr::Word("null")) => Expr::EnumerationDone(object),
                    (a, b) => Expr::Binary("==", 9, Box::new(a), Box::new(b)),
                });
            }
            0x66 => binary!("===", 9),
            0x13 => binary!("eq", 9),
            0x0f | 0x48 => binary!("<", 10),
            0x67 => binary!(">", 10),
            0x29 => binary!("lt", 10),
            0x68 => binary!("gt", 10),
            0x54 => binary!("instanceof", 10),
            0x10 => binary!("and", 5),
            0x11 => binary!("or", 4),
            0x60 => binary!("&", 8),
            0x61 => binary!("|", 6),
            0x62 => binary!("^", 7),
            0x63 => binary!("<<", 11),
            0x64 => binary!(">>", 11),
            0x65 => binary!(">>>", 11),
            0x12 => {
                let v = pop!();
                stack.push(match v {
                    Expr::EnumerationDone(_) => v,
                    v => not(v),
                });
            }
            0x50 | 0x51 => {
                let v = pop!();
                let op = if o.code == 0x50 { "+" } else { "-" };
                stack.push(Expr::Step(op, Box::new(v)));
            }
            0x44 => {
                let v = pop!();
                stack.push(Expr::Unary("typeof ", Box::new(v)));
            }
            0x4a | 0x4b | 0x18 | 0x14 | 0x32 | 0x33 | 0x30 | 0x45 => {
                let v = pop!();
                let name = match o.code {
                    0x4a => "Number", 0x4b => "String", 0x18 => "int", 0x14 => "length",
                    0x32 => "ord", 0x33 => "chr", 0x30 => "random", _ => "targetPath",
                };
                stack.push(call(name, vec![v]));
            }
            0x34 => stack.push(call("getTimer", Vec::new())),
            0x2b => {
                let (obj, class) = (pop!(), pop!());
                stack.push(Expr::Call(Box::new(class), vec![obj]));
            }
            0x4c => {
                let v = pop!();
                if weight(&v) > MAX_WEIGHT {
                    stack.push(Expr::Unknown);
                    stack.push(Expr::Unknown);
                } else {
                    stack.push(v.clone());
                    stack.push(v);
                }
            }
            0x4d => {
                let (a, b) = (pop!(), pop!());
                stack.push(a);
                stack.push(b);
            }
            0x46 | 0x55 => {
                let v = pop!();
                let object = if o.code == 0x46 { variable(v) } else { v };
                stack.push(Expr::Enumerate(Box::new(object)));
            }
            0x3e => {
                let v = pop!();
                out.push(Stmt::Return((v != Expr::Word("undefined")).then_some(v)));
            }
            0x2a => out.push(Stmt::Throw(pop!())),
            0x26 => out.push(Stmt::Expr(call("trace", vec![pop!()]))),
            0x69 => {
                let (parent, child) = (pop!(), pop!());
                out.push(Stmt::Extends(child, parent));
            }
            0x2c => {
                let class = pop!();
                let list = args!();
                out.push(Stmt::Implements(class, list));
            }
            0x04 => out.push(command("nextFrame", Vec::new())),
            0x05 => out.push(command("prevFrame", Vec::new())),
            0x06 => {
                // GotoFrame followed by Play is gotoAndPlay.
                if let Some(Stmt::Expr(Expr::Call(f, _))) = out.last_mut() {
                    if **f == Expr::Name("gotoAndStop".into()) {
                        **f = Expr::Name("gotoAndPlay".into());
                        return;
                    }
                }
                out.push(command("play", Vec::new()));
            }
            0x07 => out.push(command("stop", Vec::new())),
            0x08 => out.push(command("toggleHighQuality", Vec::new())),
            0x09 => out.push(command("stopAllSounds", Vec::new())),
            0x28 => out.push(command("stopDrag", Vec::new())),
            0x20 => out.push(command("tellTarget", vec![pop!()])),
            0x25 => out.push(command("removeMovieClip", vec![pop!()])),
            0x24 => {
                let (depth, target, source) = (pop!(), pop!(), pop!());
                out.push(command("duplicateMovieClip", vec![source, target, depth]));
            }
            0x22 => {
                let (index, target) = (pop!(), pop!());
                stack.push(call("getProperty", vec![target, property(index)]));
            }
            0x23 => {
                let (v, index, target) = (pop!(), pop!(), pop!());
                out.push(command("setProperty", vec![target, property(index), v]));
            }
            0x81 => {
                let frame = o.data.get(..2).map_or(0, |d| u16::from_le_bytes([d[0], d[1]]));
                out.push(command("gotoAndStop", vec![Expr::Number((u32::from(frame) + 1).to_string())]));
            }
            0x8b | 0x8c => {
                let name = String::from_utf8_lossy(o.data).trim_end_matches('\0').to_string();
                let what = if o.code == 0x8b { "tellTarget" } else { "gotoAndStop" };
                out.push(command(what, vec![Expr::Str(name)]));
            }
            0x9f => {
                let frame = pop!();
                let kind = if o.data.first().is_some_and(|f| f & 1 != 0) { "gotoAndPlay" } else { "gotoAndStop" };
                out.push(command(kind, vec![frame]));
            }
            0x83 => {
                let parts = o.data.split(|&b| b == 0).take(2).map(|p| Expr::Str(String::from_utf8_lossy(p).into_owned()));
                out.push(command("getURL", parts.collect()));
            }
            0x9a => {
                let (target, url) = (pop!(), pop!());
                out.push(command("getURL", vec![url, target]));
            }
            code => out.push(Stmt::Line(format!("// unknown instruction {code:#04x}"))),
        }
    }
}

/// A built-in function. Arguments are given in source order.
fn call(name: &str, args: Vec<Expr>) -> Expr {
    Expr::Call(Box::new(Expr::Name(name.into())), args)
}

fn command(name: &str, args: Vec<Expr>) -> Stmt {
    Stmt::Expr(call(name, args))
}

fn property(index: Expr) -> Expr {
    const NAMES: [&str; 22] = ["_x", "_y", "_xscale", "_yscale", "_currentframe", "_totalframes", "_alpha", "_visible",
        "_width", "_height", "_rotation", "_target", "_framesloaded", "_name", "_droptarget", "_url", "_highquality",
        "_focusrect", "_soundbuftime", "_quality", "_xmouse", "_ymouse"];
    let n = match &index {
        Expr::Number(n) => n.parse::<f64>().ok().map(|n| n as usize),
        _ => None,
    };
    n.and_then(|n| NAMES.get(n)).map_or(index, |s| Expr::Name(s.to_string()))
}

/// Puts `var` where each register local first appears. A local first set
/// inside a block is declared before the statement holding that block.
fn declare_locals(body: &mut Vec<Stmt>) {
    let mut declared = HashSet::new();
    let mut i = 0;
    while i < body.len() {
        if let Stmt::Assign(Expr::Local(name), value) = &body[i] {
            if declared.insert(name.clone()) {
                let value = (*value != Expr::Word("undefined")).then(|| value.clone());
                body[i] = Stmt::Var(Expr::Local(name.clone()), value);
            }
        }
        let mut hoisted = BTreeSet::new();
        declare_in(&mut body[i], &mut declared, &mut hoisted);
        for name in hoisted {
            body.insert(i, Stmt::Var(Expr::Local(name), None));
            i += 1;
        }
        i += 1;
    }
}

fn declare_in(s: &mut Stmt, declared: &mut HashSet<String>, hoisted: &mut BTreeSet<String>) {
    let list = |l: &mut Vec<Stmt>, declared: &mut HashSet<String>, hoisted: &mut BTreeSet<String>| {
        for s in l {
            declare_in(s, declared, hoisted);
        }
    };
    match s {
        Stmt::Assign(Expr::Local(n), _) => {
            if declared.insert(n.clone()) {
                hoisted.insert(n.clone());
            }
        }
        Stmt::ForIn { declare, key, body, .. } => {
            if let Expr::Local(n) = key {
                *declare = declared.insert(n.clone());
            }
            list(body, declared, hoisted);
        }
        Stmt::If(_, a, b) => {
            list(a, declared, hoisted);
            list(b, declared, hoisted);
        }
        Stmt::While(_, b) | Stmt::DoWhile(b, _) | Stmt::With(_, b) => list(b, declared, hoisted),
        Stmt::Try(a, c, f) => {
            list(a, declared, hoisted);
            if let Some((_, c)) = c {
                list(c, declared, hoisted);
            }
            if let Some(f) = f {
                list(f, declared, hoisted);
            }
        }
        _ => {}
    }
}

/// Names of classes a script defines, for placing it in the script tree.
pub fn class_name(code: &[u8]) -> Option<String> {
    let body = tree(code).ok()?;
    class::find(&body).map(|c| c.name)
}

fn tree(code: &[u8]) -> Result<Vec<Stmt>, String> {
    let ops = split(code)?;
    let mut f = Function { ops: &ops, pool: Vec::new(), registers: Vec::new(), scratch: Expr::Unknown };
    let mut body = Vec::new();
    f.block(0, code.len(), None, &mut Vec::new(), &mut body, 0);
    Ok(body)
}

pub fn source(code: &[u8]) -> Result<String, String> {
    let mut body = tree(code)?;
    if let Some(class) = class::find(&body) {
        return Ok(print::class(&class));
    }
    declare_locals(&mut body);
    Ok(print::script(&body))
}
