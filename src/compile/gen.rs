//! Syntax tree to p-code text, which `pcode::assemble` turns into bytes.
use super::parse::{Class, Func, Member, E, S};
use std::fmt::Write;

type R<T> = Result<T, String>;

/// What a function body can use: its registers.
struct Frame {
    top: bool,
    this: Option<u8>,
    sup: Option<u8>,
    free: Vec<u8>,
    next: u16,
    limit: u16,
    /// Highest register number in use, plus one.
    regs: u16,
}

impl Frame {
    fn temps(&mut self) -> R<u8> {
        if let Some(r) = self.free.pop() {
            return Ok(r);
        }
        if self.next >= self.limit {
            return Err("the expression is too complicated: it needs more than 4 temporary values at the top level".into());
        }
        let r = self.next as u8;
        self.next += 1;
        self.regs = self.regs.max(self.next);
        Ok(r)
    }
}

struct Loop {
    brk: String,
    cont: Option<String>,
}

pub struct Gen {
    out: String,
    labels: u32,
    loops: Vec<Loop>,
    f: Frame,
}

pub fn q(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                o.push('\\');
                o.push(c);
            }
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 32 || c as u32 == 127 => {
                let _ = write!(o, "\\x{:02x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 2e9 && !(n == 0.0 && n.is_sign_negative()) {
        format!("{}", n as i32)
    } else {
        format!("{n:?}")
    }
}

const PROPERTIES: [&str; 22] = ["_x", "_y", "_xscale", "_yscale", "_currentframe", "_totalframes", "_alpha", "_visible",
    "_width", "_height", "_rotation", "_target", "_framesloaded", "_name", "_droptarget", "_url", "_highquality",
    "_focusrect", "_soundbuftime", "_quality", "_xmouse", "_ymouse"];

/// The single instruction behind a built-in function, with how many values it takes.
fn value_op(name: &str) -> Option<(&'static str, usize)> {
    Some(match name {
        "getTimer" => ("GetTime", 0),
        "random" => ("RandomNumber", 1),
        "int" => ("ToInteger", 1),
        "Number" => ("ToNumber", 1),
        "String" => ("ToString", 1),
        "ord" => ("CharToAscii", 1),
        "chr" => ("AsciiToChar", 1),
        "mbord" => ("MBCharToAscii", 1),
        "mbchr" => ("MBAsciiToChar", 1),
        "length" => ("StringLength", 1),
        "mblength" => ("MBStringLength", 1),
        "targetPath" => ("TargetPath", 1),
        "eval" => ("GetVariable", 1),
        "substring" => ("StringExtract", 3),
        "mbsubstring" => ("MBStringExtract", 3),
        _ => return None,
    })
}

/// Built-in functions that do something and give nothing back.
fn command_op(name: &str) -> Option<(&'static str, usize)> {
    Some(match name {
        "stop" => ("Stop", 0),
        "play" => ("Play", 0),
        "nextFrame" => ("NextFrame", 0),
        "prevFrame" => ("PreviousFrame", 0),
        "stopAllSounds" => ("StopSounds", 0),
        "toggleHighQuality" => ("ToggleQuality", 0),
        "stopDrag" => ("EndDrag", 0),
        "trace" => ("Trace", 1),
        "removeMovieClip" => ("RemoveSprite", 1),
        "call" => ("Call", 1),
        "duplicateMovieClip" => ("CloneSprite", 3),
        _ => return None,
    })
}

/// Whether a `break` in these statements leaves the loop they belong to.
fn has_break(body: &[S]) -> bool {
    body.iter().any(|s| match s {
        S::Break => true,
        S::If(_, a, b) => has_break(a) || has_break(b),
        S::Block(b) | S::With(_, b) => has_break(b),
        S::Try(a, c, f) => has_break(a) || c.as_ref().is_some_and(|c| has_break(&c.1)) || f.as_deref().is_some_and(has_break),
        _ => false,
    })
}

fn is_simple(e: &E) -> bool {
    match e {
        E::Id(_) | E::Reg(_) | E::Num(_) | E::Str(_) => true,
        E::Member(o, k) => is_simple(o) && matches!(**k, E::Str(_) | E::Num(_)),
        _ => false,
    }
}

impl Gen {
    fn line(&mut self, s: &str) {
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn label(&mut self) -> String {
        self.labels += 1;
        format!("loc_{}", self.labels)
    }

    fn place(&mut self, l: &str) {
        let _ = writeln!(self.out, "{l}:");
    }

    fn push_str(&mut self, s: &str) {
        self.line(&format!("Push {}", q(s)));
    }

    fn this(&mut self) {
        match self.f.this {
            Some(r) => self.line(&format!("Push reg:{r}")),
            None => {
                self.push_str("this");
                self.line("GetVariable");
            }
        }
    }

    fn expr(&mut self, e: &E) -> R<()> {
        match e {
            E::Num(n) => self.line(&format!("Push {}", num(*n))),
            E::Str(s) => self.push_str(s),
            E::Bool(b) => self.line(&format!("Push {b}")),
            E::Null => self.line("Push null"),
            E::Undef => self.line("Push undefined"),
            E::Reg(r) => self.line(&format!("Push reg:{r}")),
            E::Id(n) if n == "this" => self.this(),
            E::Id(n) if n == "super" => match self.f.sup {
                Some(r) => self.line(&format!("Push reg:{r}")),
                None => return Err("`super` can only be used inside a method or constructor of a class".into()),
            },
            E::Id(n) => {
                self.push_str(n);
                self.line("GetVariable");
            }
            E::Member(o, k) => {
                self.expr(o)?;
                self.expr(k)?;
                self.line("GetMember");
            }
            E::Call(callee, args) => self.call(callee, args, true)?,
            E::New(callee, args) => {
                self.args(args)?;
                match &**callee {
                    E::Id(n) => {
                        self.push_str(n);
                        self.line("NewObject");
                    }
                    E::Member(o, k) => {
                        self.expr(o)?;
                        self.expr(k)?;
                        self.line("NewMethod");
                    }
                    _ => return Err("`new` needs a class name".into()),
                }
            }
            E::Array(items) => {
                for item in items.iter().rev() {
                    self.expr(item)?;
                }
                self.line(&format!("Push {}", items.len()));
                self.line("InitArray");
            }
            E::Object(fields) => {
                for (k, v) in fields {
                    self.push_str(k);
                    self.expr(v)?;
                }
                self.line(&format!("Push {}", fields.len()));
                self.line("InitObject");
            }
            E::Unary(op, v) => self.unary(op, v)?,
            E::Step(up, prefix, target) => {
                if *prefix {
                    self.assign_value(None, target, &E::Num(0.0), Some(*up))?;
                } else {
                    // The old value stays, the variable moves on.
                    self.expr(target)?;
                    self.line("ToNumber");
                    self.step_stmt(target, *up)?;
                }
            }
            E::Binary(op, a, b) => self.binary(op, a, b)?,
            E::Ternary(c, a, b) => {
                let (other, end) = (self.label(), self.label());
                self.expr(c)?;
                self.line("Not");
                self.line(&format!("If {other}"));
                self.expr(a)?;
                self.line(&format!("Jump {end}"));
                self.place(&other);
                self.expr(b)?;
                self.place(&end);
            }
            E::Assign(op, target, value) => self.assign_value(*op, target, value, None)?,
            E::Func(f) => self.function(f, true)?,
        }
        Ok(())
    }

    fn args(&mut self, args: &[E]) -> R<()> {
        for a in args.iter().rev() {
            self.expr(a)?;
        }
        self.line(&format!("Push {}", args.len()));
        Ok(())
    }

    fn unary(&mut self, op: &str, v: &E) -> R<()> {
        match op {
            "!" => {
                self.expr(v)?;
                self.line("Not");
            }
            "-" => {
                self.line("Push 0");
                self.expr(v)?;
                self.line("Subtract");
            }
            "+" => {
                self.expr(v)?;
                self.line("ToNumber");
            }
            "~" => {
                self.line("Push 4294967295");
                self.expr(v)?;
                self.line("BitXor");
            }
            "typeof" => {
                self.expr(v)?;
                self.line("TypeOf");
            }
            "void" => {
                self.expr(v)?;
                self.line("Pop");
                self.line("Push undefined");
            }
            _ => match v {
                E::Member(o, k) => {
                    self.expr(o)?;
                    self.expr(k)?;
                    self.line("Delete");
                }
                E::Id(n) => {
                    self.push_str(n);
                    self.line("Delete2");
                }
                _ => return Err("`delete` needs a variable or a property".into()),
            },
        }
        Ok(())
    }

    fn binary(&mut self, op: &str, a: &E, b: &E) -> R<()> {
        match op {
            "&&" | "||" => {
                let end = self.label();
                self.expr(a)?;
                self.line("PushDuplicate");
                if op == "&&" {
                    self.line("Not");
                }
                self.line(&format!("If {end}"));
                self.line("Pop");
                self.expr(b)?;
                self.place(&end);
                return Ok(());
            }
            "," => {
                self.expr(a)?;
                self.line("Pop");
                return self.expr(b);
            }
            _ => {}
        }
        self.expr(a)?;
        self.expr(b)?;
        self.operator(op)
    }

    /// The instruction for an operator whose two values are on the stack.
    fn operator(&mut self, op: &str) -> R<()> {
        let (code, not) = match op {
            "+" => ("Add2", false),
            "-" => ("Subtract", false),
            "*" => ("Multiply", false),
            "/" => ("Divide", false),
            "%" => ("Modulo", false),
            "&" => ("BitAnd", false),
            "|" => ("BitOr", false),
            "^" => ("BitXor", false),
            "<<" => ("BitLShift", false),
            ">>" => ("BitRShift", false),
            ">>>" => ("BitURShift", false),
            "==" => ("Equals2", false),
            "!=" => ("Equals2", true),
            "===" => ("StrictEquals", false),
            "!==" => ("StrictEquals", true),
            "<" => ("Less2", false),
            ">" => ("Greater", false),
            "<=" => ("Greater", true),
            ">=" => ("Less2", true),
            "eq" => ("StringEquals", false),
            "ne" => ("StringEquals", true),
            "lt" => ("StringLess", false),
            "gt" => ("StringGreater", false),
            "le" => ("StringGreater", true),
            "ge" => ("StringLess", true),
            "add" => ("StringAdd", false),
            "instanceof" => ("InstanceOf", false),
            _ => return Err(format!("the operator {op} is not supported")),
        };
        self.line(code);
        if not {
            self.line("Not");
        }
        Ok(())
    }

    /// A value that can be read twice without changing anything. Also returns the
    /// registers taken for it, to give back afterwards.
    fn twice(&mut self, target: &E) -> R<(E, Vec<u8>)> {
        if is_simple(target) {
            return Ok((target.clone(), Vec::new()));
        }
        match target {
            E::Member(o, k) => {
                let (a, b) = (self.f.temps()?, self.f.temps()?);
                self.expr(o)?;
                self.line(&format!("StoreRegister {a}"));
                self.expr(k)?;
                self.line(&format!("StoreRegister {b}"));
                Ok((E::Member(Box::new(E::Reg(a)), Box::new(E::Reg(b))), vec![a, b]))
            }
            _ => Err("this cannot be assigned to".into()),
        }
    }

    /// Puts the target (a name, or an object and a key) on the stack, ready for a store.
    fn target(&mut self, t: &E) -> R<bool> {
        match t {
            E::Id(n) if n != "this" => {
                self.push_str(n);
                Ok(false)
            }
            E::Reg(_) => Ok(false),
            E::Member(o, k) => {
                self.expr(o)?;
                self.expr(k)?;
                Ok(true)
            }
            _ => Err("this cannot be assigned to".into()),
        }
    }

    fn store(&mut self, t: &E, member: bool, declare: bool) {
        match t {
            E::Reg(r) => self.line(&format!("StoreRegister {r}")),
            _ if member => self.line("SetMember"),
            _ if declare => self.line("DefineLocal"),
            _ => self.line("SetVariable"),
        }
    }

    /// `target op= value`, `target = value`, or with `step` a `++` or `--` (`value` unused).
    /// Leaves the new value on the stack.
    fn assign_value(&mut self, op: Option<&str>, target: &E, value: &E, step: Option<bool>) -> R<()> {
        if let E::Reg(r) = target {
            self.expr(value)?;
            self.line(&format!("StoreRegister {r}"));
            return Ok(());
        }
        let (read, taken) = if op.is_some() || step.is_some() { self.twice(target)? } else { (target.clone(), Vec::new()) };
        let member = self.target(&read)?;
        if op.is_some() || step.is_some() {
            self.expr(&read)?;
        }
        match step {
            Some(up) => self.line(if up { "Increment" } else { "Decrement" }),
            None => {
                self.expr(value)?;
                if let Some(op) = op {
                    self.operator(op)?;
                }
            }
        }
        // Register 0 only holds the value for the next two instructions.
        self.line("StoreRegister 0");
        self.store(&read, member, false);
        self.line("Push reg:0");
        self.f.free.extend(taken);
        Ok(())
    }

    /// An assignment whose value is not needed.
    fn assign_stmt(&mut self, op: Option<&str>, target: &E, value: &E, step: Option<bool>) -> R<()> {
        if let E::Reg(r) = target {
            self.expr(value)?;
            self.line(&format!("StoreRegister {r}"));
            self.line("Pop");
            return Ok(());
        }
        let (read, taken) = if op.is_some() || step.is_some() { self.twice(target)? } else { (target.clone(), Vec::new()) };
        let member = self.target(&read)?;
        if op.is_some() || step.is_some() {
            self.expr(&read)?;
        }
        match step {
            Some(up) => self.line(if up { "Increment" } else { "Decrement" }),
            None => {
                self.expr(value)?;
                if let Some(op) = op {
                    self.operator(op)?;
                }
            }
        }
        self.store(&read, member, false);
        self.f.free.extend(taken);
        Ok(())
    }

    fn step_stmt(&mut self, target: &E, up: bool) -> R<()> {
        self.assign_stmt(None, target, &E::Num(0.0), Some(up))
    }

    fn call(&mut self, callee: &E, args: &[E], want: bool) -> R<()> {
        if let E::Id(name) = callee {
            if name == "super" {
                let Some(r) = self.f.sup else { return Err("`super` can only be used inside a method or constructor of a class".into()) };
                self.args(args)?;
                self.line(&format!("Push reg:{r}"));
                self.line("Push undefined");
                self.line("CallMethod");
                if !want {
                    self.line("Pop");
                }
                return Ok(());
            }
            if let Some(done) = self.builtin(name, args, want)? {
                return Ok(done);
            }
            self.args(args)?;
            self.push_str(name);
            self.line("CallFunction");
        } else if let E::Member(o, k) = callee {
            self.args(args)?;
            self.expr(o)?;
            self.expr(k)?;
            self.line("CallMethod");
        } else {
            self.args(args)?;
            self.expr(callee)?;
            self.line("Push undefined");
            self.line("CallMethod");
        }
        if !want {
            self.line("Pop");
        }
        Ok(())
    }

    /// Functions that are instructions of their own. `None` means an ordinary call.
    fn builtin(&mut self, name: &str, args: &[E], want: bool) -> R<Option<()>> {
        if let Some((op, _n)) = value_op(name).filter(|(_, n)| args.len() == *n) {
            let first_is_name = name == "eval";
            let _ = first_is_name;
            for a in args {
                self.expr(a)?;
            }
            self.line(op);
            if !want {
                self.line("Pop");
            }
            return Ok(Some(()));
        }
        let command = match name {
            "gotoAndPlay" | "gotoAndStop" if args.len() == 1 => {
                let play = name == "gotoAndPlay";
                match &args[0] {
                    E::Num(n) if *n >= 1.0 && n.fract() == 0.0 => {
                        self.line(&format!("GotoFrame {}", *n as i64 - 1));
                        if play {
                            self.line("Play");
                        }
                    }
                    E::Str(s) => {
                        self.line(&format!("GotoLabel {}", q(s)));
                        if play {
                            self.line("Play");
                        }
                    }
                    other => {
                        self.expr(other)?;
                        self.line(&format!("GotoFrame2 {}", u8::from(play)));
                    }
                }
                true
            }
            "tellTarget" if args.len() == 1 => {
                match &args[0] {
                    E::Str(s) => self.line(&format!("SetTarget {}", q(s))),
                    other => {
                        self.expr(other)?;
                        self.line("SetTarget2");
                    }
                }
                true
            }
            "setProperty" if args.len() == 3 => {
                self.expr(&args[0])?;
                self.property(&args[1])?;
                self.expr(&args[2])?;
                self.line("SetProperty");
                true
            }
            "getProperty" if args.len() == 2 => {
                self.expr(&args[0])?;
                self.property(&args[1])?;
                self.line("GetProperty");
                if !want {
                    self.line("Pop");
                }
                return Ok(Some(()));
            }
            "getURL" if (1..=3).contains(&args.len()) => {
                match (&args[0], args.get(1), args.get(2)) {
                    (E::Str(u), Some(E::Str(t)), None) => self.line(&format!("GetURL {}, {}", q(u), q(t))),
                    (E::Str(u), None, None) => self.line(&format!("GetURL {}, \"\"", q(u))),
                    _ => {
                        self.expr(&args[0])?;
                        match args.get(1) {
                            Some(t) => self.expr(t)?,
                            None => self.push_str(""),
                        }
                        let method = match args.get(2) {
                            Some(E::Str(m)) if m.eq_ignore_ascii_case("get") => 1,
                            Some(E::Str(m)) if m.eq_ignore_ascii_case("post") => 2,
                            _ => 0,
                        };
                        self.line(&format!("GetURL2 {}", method << 6));
                    }
                }
                true
            }
            _ => {
                let Some((op, n)) = command_op(name).filter(|(_, n)| args.len() == *n) else { return Ok(None) };
                let _ = n;
                for a in args {
                    self.expr(a)?;
                }
                self.line(op);
                true
            }
        };
        if command && want {
            self.line("Push undefined");
        }
        Ok(Some(()))
    }

    fn property(&mut self, e: &E) -> R<()> {
        if let E::Id(n) = e {
            if let Some(i) = PROPERTIES.iter().position(|p| p == n) {
                self.line(&format!("Push {i}"));
                return Ok(());
            }
        }
        self.expr(e)
    }

    fn expr_stmt(&mut self, e: &E) -> R<()> {
        match e {
            E::Assign(op, t, v) => self.assign_stmt(*op, t, v, None),
            E::Step(up, _, t) => self.step_stmt(t, *up),
            E::Call(c, a) => self.call(c, a, false),
            E::Binary(",", a, b) => {
                self.expr_stmt(a)?;
                self.expr_stmt(b)
            }
            other => {
                self.expr(other)?;
                self.line("Pop");
                Ok(())
            }
        }
    }

    fn block(&mut self, body: &[S]) -> R<()> {
        body.iter().try_for_each(|s| self.stmt(s))
    }

    fn function(&mut self, f: &Func, as_value: bool) -> R<()> {
        let sup = f.uses_super;
        let mut frame = Frame { top: false, this: Some(1), sup: sup.then_some(2), free: Vec::new(), next: if sup { 3 } else { 2 }, limit: 255, regs: 0 };
        frame.regs = frame.next;
        let flags = 1 | if sup { 0x10 } else { 0x20 } | if f.uses_arguments { 0 } else { 8 };
        let saved = (std::mem::replace(&mut self.f, frame), std::mem::take(&mut self.loops), std::mem::take(&mut self.out));
        let body = self.block(&f.body);
        let regs = self.f.regs;
        let text = std::mem::replace(&mut self.out, saved.2);
        self.f = saved.0;
        self.loops = saved.1;
        body.map_err(|e| format!("in function {}: {e}", if f.name.is_empty() { "(unnamed)" } else { &f.name }))?;
        let mut head = format!("DefineFunction2 {}, {regs}, {flags}", q(if as_value { "" } else { &f.name }));
        for p in &f.params {
            let _ = write!(head, ", 0:{}", q(p));
        }
        self.line(&format!("{head} {{"));
        self.out.push_str(&text);
        self.line("}");
        Ok(())
    }

    fn body(&mut self, body: &[S]) -> R<()> {
        self.block(body)
    }

    fn stmt(&mut self, s: &S) -> R<()> {
        match s {
            S::Expr(e) => self.expr_stmt(e)?,
            S::Var(list) => {
                for (name, value) in list {
                    self.push_str(name);
                    match value {
                        Some(v) => {
                            self.expr(v)?;
                            self.line("DefineLocal");
                        }
                        None => self.line("DefineLocal2"),
                    }
                }
            }
            S::If(c, a, b) => {
                let (other, end) = (self.label(), self.label());
                match c {
                    E::Unary("!", inner) => self.expr(inner)?,
                    _ => {
                        self.expr(c)?;
                        self.line("Not");
                    }
                }
                self.line(&format!("If {other}"));
                self.body(a)?;
                if !b.is_empty() {
                    self.line(&format!("Jump {end}"));
                }
                self.place(&other);
                if !b.is_empty() {
                    self.body(b)?;
                    self.place(&end);
                }
            }
            S::While(c, body) => {
                let (top, end) = (self.label(), self.label());
                self.place(&top);
                self.expr(c)?;
                self.line("Not");
                self.line(&format!("If {end}"));
                self.loops.push(Loop { brk: end.clone(), cont: Some(top.clone()) });
                let r = self.body(body);
                self.loops.pop();
                r?;
                self.line(&format!("Jump {top}"));
                self.place(&end);
            }
            S::DoWhile(body, c) => {
                let (top, test, end) = (self.label(), self.label(), self.label());
                self.place(&top);
                self.loops.push(Loop { brk: end.clone(), cont: Some(test.clone()) });
                let r = self.body(body);
                self.loops.pop();
                r?;
                self.place(&test);
                self.expr(c)?;
                self.line(&format!("If {top}"));
                self.place(&end);
            }
            S::For(init, cond, step, body) => {
                let (top, next, end) = (self.label(), self.label(), self.label());
                self.block(init)?;
                self.place(&top);
                if let Some(c) = cond {
                    self.expr(c)?;
                    self.line("Not");
                    self.line(&format!("If {end}"));
                }
                self.loops.push(Loop { brk: end.clone(), cont: Some(next.clone()) });
                let r = self.body(body);
                self.loops.pop();
                r?;
                self.place(&next);
                for e in step {
                    self.expr_stmt(e)?;
                }
                self.line(&format!("Jump {top}"));
                self.place(&end);
            }
            S::ForIn(name, declare, obj, body) => {
                let (top, pop, end) = (self.label(), self.label(), self.label());
                // Register 0 is free to clobber: the key is copied out as soon as it is read.
                let t = 0;
                self.expr(obj)?;
                self.line("Enumerate2");
                self.place(&top);
                self.line(&format!("StoreRegister {t}"));
                self.line("Push null");
                self.line("Equals2");
                self.line(&format!("If {end}"));
                self.push_str(name);
                self.line(&format!("Push reg:{t}"));
                self.line(if *declare { "DefineLocal" } else { "SetVariable" });
                // A break leaves keys on the stack; the pop loop at `pop` clears them.
                self.loops.push(Loop { brk: pop.clone(), cont: Some(top.clone()) });
                let r = self.body(body);
                self.loops.pop();
                r?;
                self.line(&format!("Jump {top}"));
                if has_break(body) {
                    self.place(&pop);
                    self.line(&format!("StoreRegister {t}"));
                    self.line("Push null");
                    self.line("Equals2");
                    self.line("Not");
                    self.line(&format!("If {pop}"));
                }
                self.place(&end);
            }
            S::Switch(d, cases) => {
                let (end, t) = (self.label(), self.f.temps()?);
                self.expr(d)?;
                self.line(&format!("StoreRegister {t}"));
                self.line("Pop");
                let labels: Vec<String> = cases.iter().map(|_| self.label()).collect();
                for ((test, _), l) in cases.iter().zip(&labels) {
                    if let Some(test) = test {
                        self.line(&format!("Push reg:{t}"));
                        self.expr(test)?;
                        self.line("StrictEquals");
                        self.line(&format!("If {l}"));
                    }
                }
                let default = cases.iter().position(|c| c.0.is_none()).map_or(end.clone(), |i| labels[i].clone());
                self.line(&format!("Jump {default}"));
                self.loops.push(Loop { brk: end.clone(), cont: None });
                for ((_, body), l) in cases.iter().zip(&labels) {
                    self.place(l);
                    if let Err(e) = self.block(body) {
                        self.loops.pop();
                        return Err(e);
                    }
                }
                self.loops.pop();
                self.place(&end);
                self.f.free.push(t);
            }
            S::Break => {
                let l = self.loops.last().ok_or("`break` is outside a loop or switch")?.brk.clone();
                self.line(&format!("Jump {l}"));
            }
            S::Continue => {
                let l = self.loops.iter().rev().find_map(|l| l.cont.clone()).ok_or("`continue` is outside a loop")?;
                self.line(&format!("Jump {l}"));
            }
            S::Return(v) => {
                match v {
                    Some(v) => self.expr(v)?,
                    None => self.line("Push undefined"),
                }
                self.line("Return");
            }
            S::Throw(v) => {
                self.expr(v)?;
                self.line("Throw");
            }
            S::Try(body, catch, fin) => {
                let flags = u8::from(catch.is_some()) | u8::from(fin.is_some()) << 1;
                let name = catch.as_ref().map_or("", |c| c.0.as_str());
                self.line(&format!("Try {flags}, {} {{", q(name)));
                self.block(body)?;
                self.line("} {");
                if let Some((_, c)) = catch {
                    self.block(c)?;
                }
                self.line("} {");
                if let Some(f) = fin {
                    self.block(f)?;
                }
                self.line("}");
            }
            S::With(o, body) => {
                self.expr(o)?;
                self.line("With {");
                self.block(body)?;
                self.line("}");
            }
            S::Block(b) => self.block(b)?,
            S::Func(f) => self.function(f, false)?,
            S::Extends(child, parent) => {
                self.expr(child)?;
                self.expr(parent)?;
                self.line("Extends");
            }
            S::Implements(class, list) => {
                for i in list.iter().rev() {
                    self.expr(i)?;
                }
                self.line(&format!("Push {}", list.len()));
                self.expr(class)?;
                self.line("ImplementsOp");
            }
        }
        Ok(())
    }
}

fn top() -> Gen {
    Gen { out: String::new(), labels: 0, loops: Vec::new(), f: Frame { top: true, this: None, sup: None, free: vec![0, 1, 2, 3], next: 4, limit: 4, regs: 4 } }
}

/// Moves every string pushed by `Push "..."` into a ConstantPool at the top.
fn pooled(text: String) -> String {
    let mut count: Vec<(String, usize)> = Vec::new();
    let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for line in text.lines() {
        if let Some(s) = line.strip_prefix("Push \"") {
            let k = index.entry(s.to_string()).or_insert_with(|| {
                count.push((s.to_string(), 0));
                count.len() - 1
            });
            count[*k].1 += 1;
        }
    }
    count.sort_by(|a, b| b.1.cmp(&a.1));
    let mut out = String::new();
    if !count.is_empty() {
        let list: Vec<String> = count.iter().map(|(s, _)| format!("\"{s}")).collect();
        let _ = writeln!(out, "ConstantPool {}", list.join(", "));
    }
    for line in text.lines() {
        match line.strip_prefix("Push \"") {
            Some(s) => {
                let _ = writeln!(out, "Push $\"{s}");
            }
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

pub fn script(body: &[S]) -> R<String> {
    let mut g = top();
    g.block(body)?;
    g.line("End");
    Ok(pooled(g.out))
}

/// `a.b.c` as a chain of property reads starting at `_global`.
fn global_path(parts: &[&str]) -> E {
    parts.iter().fold(E::Id("_global".into()), |o, p| E::Member(Box::new(o), Box::new(E::Str((*p).into()))))
}

/// A dotted name as written in source: the first part is a variable.
fn dotted(name: &str) -> E {
    let mut parts = name.split('.');
    let first = E::Id(parts.next().unwrap_or("").into());
    parts.fold(first, |o, p| E::Member(Box::new(o), Box::new(E::Str(p.into()))))
}

fn calls_super(body: &[S]) -> bool {
    body.iter().any(|s| matches!(s, S::Expr(E::Call(c, _)) if matches!(&**c, E::Id(n) if n == "super")))
}

/// Builds what the Flash compiler builds for a class: package objects, the constructor,
/// the superclass link, methods on the prototype, and statics on the class.
pub fn class(c: &Class) -> R<String> {
    let parts: Vec<&str> = c.name.split('.').collect();
    let short = parts[parts.len() - 1];
    let (class_reg, proto_reg) = (E::Reg(1), E::Reg(2));
    let mut set: Vec<S> = Vec::new();
    let ctor_at = c.members.iter().position(|m| matches!(m, Member::Method { func, is_static: false, kind: "" } if func.name == short));
    let mut ctor = match ctor_at {
        Some(i) => match &c.members[i] {
            Member::Method { func, .. } => func.clone(),
            Member::Var { .. } => Func::default(),
        },
        None => Func::default(),
    };
    ctor.name = String::new();
    ctor.uses_super |= calls_super(&ctor.body);
    let full = global_path(&parts);
    set.push(S::Expr(E::Assign(None, Box::new(full.clone()), Box::new(E::Assign(None, Box::new(class_reg.clone()), Box::new(E::Func(Box::new(ctor))))))));
    if let Some(parent) = &c.extends {
        set.push(S::Extends(full.clone(), dotted(parent)));
    }
    if !c.implements.is_empty() {
        set.push(S::Implements(full.clone(), c.implements.iter().map(|i| dotted(i)).collect()));
    }
    set.push(S::Expr(E::Assign(None, Box::new(proto_reg.clone()), Box::new(E::Member(Box::new(class_reg.clone()), Box::new(E::Str("prototype".into())))))));
    for (i, m) in c.members.iter().enumerate() {
        match m {
            Member::Method { is_static, kind, func } if Some(i) != ctor_at => {
                let on = if *is_static { class_reg.clone() } else { proto_reg.clone() };
                let key = |n: String| Box::new(E::Member(Box::new(on.clone()), Box::new(E::Str(n))));
                let mut f = func.clone();
                f.name = String::new();
                match *kind {
                    "" => set.push(S::Expr(E::Assign(None, key(func.name.clone()), Box::new(E::Func(Box::new(f)))))),
                    k => {
                        let (stored, other) = if k == "get" { ("__get__", "__set__") } else { ("__set__", "__get__") };
                        set.push(S::Expr(E::Assign(None, key(format!("{stored}{}", func.name)), Box::new(E::Func(Box::new(f))))));
                        // The property is registered once, when its second half is known or the last half is reached.
                        let twin_later = c.members[i + 1..].iter().any(|m| matches!(m, Member::Method { kind: k2, func: f2, is_static: s2 } if *k2 == other.trim_matches('_') && f2.name == func.name && s2 == is_static));
                        if !twin_later {
                            let has_twin = c.members[..i].iter().any(|m| matches!(m, Member::Method { kind: k2, func: f2, is_static: s2 } if *k2 == other.trim_matches('_') && f2.name == func.name && s2 == is_static));
                            let read = |p: &str| E::Member(Box::new(on.clone()), Box::new(E::Str(format!("{p}{}", func.name))));
                            let (getter, setter) = match (k, has_twin) {
                                ("get", false) => (read("__get__"), E::Null),
                                ("set", false) => (E::Null, read("__set__")),
                                _ => (read("__get__"), read("__set__")),
                            };
                            set.push(S::Expr(E::Call(
                                Box::new(E::Member(Box::new(on.clone()), Box::new(E::Str("addProperty".into())))),
                                vec![E::Str(func.name.clone()), getter, setter],
                            )));
                        }
                    }
                }
            }
            Member::Var { name, is_static, value: Some(v) } => {
                let on = if *is_static { class_reg.clone() } else { proto_reg.clone() };
                set.push(S::Expr(E::Assign(None, Box::new(E::Member(Box::new(on), Box::new(E::Str(name.clone())))), Box::new(v.clone()))));
            }
            _ => {}
        }
    }
    set.push(S::Expr(E::Call(Box::new(E::Id("ASSetPropFlags".into())), vec![E::Member(Box::new(full.clone()), Box::new(E::Str("prototype".into()))), E::Null, E::Num(1.0)])));
    // Package objects first, then the class itself unless it already exists.
    let mut all: Vec<S> = Vec::new();
    for n in 1..parts.len() {
        let path = global_path(&parts[..n]);
        all.push(S::If(
            E::Unary("!", Box::new(path.clone())),
            vec![S::Expr(E::Assign(None, Box::new(path), Box::new(E::New(Box::new(E::Id("Object".into())), Vec::new()))))],
            Vec::new(),
        ));
    }
    all.push(S::If(E::Unary("!", Box::new(full)), set, Vec::new()));
    let mut g = top();
    g.f.free = vec![3, 0];
    g.block(&all)?;
    g.line("End");
    Ok(pooled(g.out))
}
