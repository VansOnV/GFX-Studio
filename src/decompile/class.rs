//! Rebuilds an ActionScript 2 class from the code the compiler made of it:
//! package guards, a constructor, then assignments to the prototype.
use super::{declare_locals, Expr, Func, Stmt};
use std::collections::{BTreeSet, HashMap};

pub(super) enum Member {
    Value { name: String, is_static: bool, value: Expr },
    Method { name: String, is_static: bool, accessor: &'static str, function: Func },
}

pub(super) struct Class {
    pub name: String,
    pub extends: Option<String>,
    pub implements: Vec<String>,
    /// Instance variables with no starting value.
    pub fields: Vec<String>,
    pub constructor: Func,
    pub members: Vec<Member>,
    /// Statements that did not fit, shown so that nothing is hidden.
    pub rest: Vec<Stmt>,
}

impl Class {
    pub fn short_name(&self) -> &str {
        self.name.rsplit('.').next().unwrap_or(&self.name)
    }
}

/// What a register holds while the class is being set up.
#[derive(Clone, Copy, PartialEq)]
enum Holds {
    Class,
    Prototype,
}

/// Properties every movie clip has, which are not fields of a class.
const BUILT_IN: &[&str] = &[
    "_x", "_y", "_xscale", "_yscale", "_currentframe", "_totalframes", "_alpha", "_visible", "_width", "_height",
    "_rotation", "_target", "_framesloaded", "_name", "_parent", "_root", "_url", "_xmouse", "_ymouse", "__proto__",
];

/// `a.b.c` for a chain of plain names, without `_global`.
fn path(e: &Expr) -> Option<String> {
    match e {
        Expr::Name(n) if n == "_global" => Some(String::new()),
        Expr::Name(n) => Some(n.clone()),
        Expr::Member(o, k) => match &**k {
            Expr::Str(k) => {
                let o = path(o)?;
                Some(if o.is_empty() { k.clone() } else { format!("{o}.{k}") })
            }
            _ => None,
        },
        _ => None,
    }
}

/// `if(!_global.a.b)`, which guards package creation and the class itself.
fn guarded(s: &Stmt) -> Option<&[Stmt]> {
    let Stmt::If(Expr::Unary("!", what), body, other) = s else { return None };
    let mut root = &**what;
    while let Expr::Member(o, _) = root {
        root = o;
    }
    (other.is_empty() && *root == Expr::Name("_global".into())).then_some(body.as_slice())
}

struct Builder {
    class: Class,
    registers: HashMap<String, Holds>,
}

impl Builder {
    fn holds(&self, e: &Expr) -> Option<Holds> {
        match e {
            Expr::Local(n) => self.registers.get(n).copied(),
            Expr::Assign(to, value) => self.holds(value).or_else(|| self.holds(to)),
            Expr::Member(o, k) if matches!(&**k, Expr::Str(k) if k == "prototype") => {
                (self.holds(o) == Some(Holds::Class)).then_some(Holds::Prototype)
            }
            e => (path(e)? == self.class.name).then_some(Holds::Class),
        }
    }

    /// Remembers registers set as a side effect of an expression.
    fn note(&mut self, e: &Expr) {
        if let Expr::Assign(to, value) = e {
            self.note(value);
            if let (Expr::Local(n), Some(h)) = (&**to, self.holds(value)) {
                self.registers.insert(n.clone(), h);
            }
        }
    }

    fn member(&mut self, is_static: bool, name: &str, value: &Expr) {
        let mut value = value;
        while let Expr::Assign(_, v) = value {
            value = v;
        }
        let member = match value {
            Expr::Function(f) => {
                let (accessor, name) = match (name.strip_prefix("__get__"), name.strip_prefix("__set__")) {
                    (Some(n), _) => ("get ", n),
                    (_, Some(n)) => ("set ", n),
                    _ => ("", name),
                };
                let mut function = (**f).clone();
                // The compiler ends a setter by calling the getter.
                if accessor == "set " && matches!(function.body.last(), Some(Stmt::Return(Some(Expr::Call(..))))) {
                    function.body.pop();
                }
                Member::Method { name: name.to_string(), is_static, accessor, function }
            }
            v => Member::Value { name: name.to_string(), is_static, value: v.clone() },
        };
        self.class.members.push(member);
    }

    fn read(&mut self, s: &Stmt) {
        match s {
            Stmt::Var(Expr::Local(n), Some(v)) | Stmt::Assign(Expr::Local(n), v) => {
                self.note(v);
                match self.holds(v) {
                    Some(h) => {
                        self.registers.insert(n.clone(), h);
                    }
                    None => self.class.rest.push(s.clone()),
                }
            }
            Stmt::Assign(Expr::Member(object, key), value) => {
                self.note(object);
                self.note(value);
                let Expr::Str(key) = &**key else {
                    self.class.rest.push(s.clone());
                    return;
                };
                match self.holds(object) {
                    Some(h) => self.member(h == Holds::Class, key, value),
                    None => self.class.rest.push(s.clone()),
                }
            }
            Stmt::Extends(_, parent) => self.class.extends = path(parent),
            Stmt::Implements(_, list) => self.class.implements = list.iter().rev().filter_map(path).collect(),
            Stmt::Expr(Expr::Call(f, _)) => match &**f {
                Expr::Name(n) if n == "ASSetPropFlags" => {}
                Expr::Member(_, k) if matches!(&**k, Expr::Str(k) if k == "addProperty") => {}
                _ => self.class.rest.push(s.clone()),
            },
            Stmt::If(..) if guarded(s).is_some() => {
                for s in guarded(s).unwrap_or_default() {
                    self.read(s);
                }
            }
            s => self.class.rest.push(s.clone()),
        }
    }
}

/// Visits every expression in a list of statements, nested functions included.
fn walk(body: &mut [Stmt], visit: &mut dyn FnMut(&mut Expr)) {
    fn expr(e: &mut Expr, visit: &mut dyn FnMut(&mut Expr)) {
        visit(e);
        match e {
            Expr::Eval(a) | Expr::Unary(_, a) | Expr::Step(_, a) | Expr::Enumerate(a) | Expr::EnumerationDone(a) => expr(a, visit),
            Expr::Member(a, b) | Expr::Binary(_, _, a, b) | Expr::Assign(a, b) => {
                expr(a, visit);
                expr(b, visit);
            }
            Expr::Ternary(a, b, c) => {
                expr(a, visit);
                expr(b, visit);
                expr(c, visit);
            }
            Expr::Call(a, l) | Expr::New(a, l) => {
                expr(a, visit);
                l.iter_mut().for_each(|e| expr(e, visit));
            }
            Expr::Array(l) => l.iter_mut().for_each(|e| expr(e, visit)),
            Expr::Object(l) => l.iter_mut().for_each(|f| expr(&mut f.1, visit)),
            Expr::Function(f) => walk(&mut f.body, visit),
            _ => {}
        }
    }
    for s in body {
        match s {
            Stmt::Expr(e) | Stmt::Throw(e) | Stmt::Return(Some(e)) => expr(e, visit),
            Stmt::Var(a, b) => {
                expr(a, visit);
                if let Some(b) = b {
                    expr(b, visit);
                }
            }
            Stmt::Assign(a, b) | Stmt::Extends(a, b) => {
                expr(a, visit);
                expr(b, visit);
            }
            Stmt::Implements(a, l) => {
                expr(a, visit);
                l.iter_mut().for_each(|e| expr(e, visit));
            }
            Stmt::If(c, a, b) => {
                expr(c, visit);
                walk(a, visit);
                walk(b, visit);
            }
            Stmt::While(c, b) | Stmt::DoWhile(b, c) | Stmt::With(c, b) => {
                expr(c, visit);
                walk(b, visit);
            }
            Stmt::ForIn { key, object, body, .. } => {
                expr(key, visit);
                expr(object, visit);
                walk(body, visit);
            }
            Stmt::Try(a, c, f) => {
                walk(a, visit);
                if let Some((_, c)) = c {
                    walk(c, visit);
                }
                if let Some(f) = f {
                    walk(f, visit);
                }
            }
            _ => {}
        }
    }
}

/// Instance fields are the `this.x` the class uses but never defines; uses of
/// its own statics are written without the class name.
fn finish(class: &mut Class) {
    let mut defined = BTreeSet::new();
    let mut statics = BTreeSet::new();
    for m in &class.members {
        let (Member::Value { name, is_static, .. } | Member::Method { name, is_static, .. }) = m;
        defined.insert(name.clone());
        if *is_static {
            statics.insert(name.clone());
        }
    }
    let mut used = BTreeSet::new();
    let mut undeclared = BTreeSet::new();
    let mut called = Vec::new();
    let own = class.name.clone();
    let mut visit = |e: &mut Expr| match e {
        Expr::Member(o, k) => {
            if let Expr::Str(k) = &**k {
                if **o == Expr::Name("this".into()) {
                    used.insert(k.clone());
                } else if k != "prototype" && path(o).as_deref() == Some(own.as_str()) {
                    if !statics.contains(k) {
                        undeclared.insert(k.clone());
                    }
                    *e = Expr::Name(k.clone());
                }
            }
        }
        // `this.f()` alone does not make `f` a variable.
        Expr::Call(f, _) => {
            if let Expr::Member(o, k) = &mut **f {
                if **o == Expr::Name("this".into()) {
                    if let Expr::Str(name) = &**k {
                        called.push(name.clone());
                        **f = Expr::Name(format!("this.{name}"));
                    }
                }
            }
        }
        _ => {}
    };
    walk(&mut class.constructor.body, &mut visit);
    for m in &mut class.members {
        match m {
            Member::Method { function, .. } => walk(&mut function.body, &mut visit),
            Member::Value { value, .. } => {
                let mut s = [Stmt::Expr(value.clone())];
                walk(&mut s, &mut visit);
                if let [Stmt::Expr(e)] = s {
                    *value = e;
                }
            }
        }
    }
    walk(&mut class.rest, &mut visit);
    for name in undeclared.into_iter().rev() {
        let value = Expr::Word("undefined");
        class.members.insert(0, Member::Value { name, is_static: true, value });
    }
    class.fields = used.into_iter().filter(|n| !defined.contains(n) && !BUILT_IN.contains(&n.as_str())).collect();
}

/// The class a script defines, if it is compiled class code.
pub(super) fn find(script: &[Stmt]) -> Option<Class> {
    // The last guard holds the class; the ones before make its packages.
    let (at, body) = script.iter().enumerate().rev().find_map(|(i, s)| {
        let body = guarded(s)?;
        let constructs = matches!(body.first(), Some(Stmt::Assign(_, v)) if is_function(v));
        constructs.then_some((i, body))
    })?;
    let Some(Stmt::Assign(target, value)) = body.first() else { return None };
    let name = path(target)?;
    let mut ctor = value;
    let mut registers = HashMap::new();
    while let Expr::Assign(to, v) = ctor {
        if let Expr::Local(n) = &**to {
            registers.insert(n.clone(), Holds::Class);
        }
        ctor = v;
    }
    let Expr::Function(constructor) = ctor else { return None };
    let class = Class {
        name,
        extends: None,
        implements: Vec::new(),
        fields: Vec::new(),
        constructor: (**constructor).clone(),
        members: Vec::new(),
        rest: Vec::new(),
    };
    let mut b = Builder { class, registers };
    for s in &body[1..] {
        b.read(s);
    }
    // Anything besides package creation around the class is kept.
    for (i, s) in script.iter().enumerate() {
        let package = guarded(s).is_some_and(|g| matches!(g, [Stmt::Assign(_, Expr::New(..))]));
        if i != at && !package {
            b.class.rest.push(s.clone());
        }
    }
    declare_locals(&mut b.class.rest);
    finish(&mut b.class);
    Some(b.class)
}

fn is_function(e: &Expr) -> bool {
    match e {
        Expr::Function(_) => true,
        Expr::Assign(_, v) => is_function(v),
        _ => false,
    }
}
