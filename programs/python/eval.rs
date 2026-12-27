//! Tree-walking evaluator for the native vibeOS Python 3 interpreter (`no_std` + `alloc`).

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::{Rc, Weak};
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

#[path = "../../src/maths.rs"]
#[allow(dead_code)]
pub(crate) mod maths;

use crate::parser::{
    BinOp, BoolOp, CmpOp, CompClause, Expr, ExprKind, ImportItem, ParsedFStrPart, Stmt, StmtKind,
    Target, UnaryOp,
};
use crate::stdlib::{self, StdlibFn};

const MAX_CALL_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiEvent {
    Timeout,
    Close,
    Click { x: i32, y: i32 },
    Key(String),
    Resized { width: i32, height: i32 },
}

/// Platform boundary so the interpreter is 100% host-testable without vibeOS syscalls.
pub trait Host {
    fn write(&mut self, s: &str);
    fn read_file(&mut self, path: &str) -> Result<Vec<u8>, String>;
    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String>;
    fn read_line(&mut self, prompt: &str) -> Option<String>;
    fn time_ms(&self) -> u64 {
        0
    }
    fn sleep_ms(&mut self, _ms: u64) {}
    fn random_u64(&mut self) -> u64 {
        0
    }
    fn make_folder(&mut self, _path: &str) -> Result<(), String> {
        Err("not supported".to_string())
    }
    fn file_exists(&mut self, path: &str) -> bool {
        self.read_file(path).is_ok()
    }
    fn net_listen(&mut self, _port: u16) -> Result<(), String> {
        Err("networking not supported".to_string())
    }
    fn net_accept(&mut self, _timeout_ms: u64) -> Option<u64> {
        None
    }
    fn net_read(&mut self, _conn: u64, _buf: &mut [u8]) -> Result<usize, String> {
        Err("networking not supported".to_string())
    }
    fn net_write(&mut self, _conn: u64, _data: &[u8]) -> Result<(), String> {
        Err("networking not supported".to_string())
    }
    fn net_close(&mut self, _conn: u64) {}
    fn net_open(&mut self, _host: &str, _port: u16, _secure: bool) -> Result<u32, String> {
        Err("networking not supported".to_string())
    }
    fn ui_open(&mut self, _title: &str, _width: i32, _height: i32) -> Result<u64, String> {
        Err("UI not supported".to_string())
    }
    fn ui_fill(&mut self, _win: u64, _x: i32, _y: i32, _w: i32, _h: i32, _color: u32) {}
    fn ui_circle(&mut self, _win: u64, _x: i32, _y: i32, _r: i32, _color: u32) {}
    fn ui_line(&mut self, _win: u64, _x1: i32, _y1: i32, _x2: i32, _y2: i32, _color: u32) {}
    fn ui_text(&mut self, _win: u64, _x: i32, _y: i32, _size: i32, _color: u32, _text: &str) {}
    fn ui_show(&mut self, _win: u64) {}
    fn ui_wait(&mut self, _win: u64, _timeout_ms: u64) -> UiEvent {
        UiEvent::Timeout
    }
    fn ui_close(&mut self, _win: u64) {}
    fn local_date(&mut self) -> (i32, u8, u8, u8, u8, u8) {
        (1970, 1, 1, 0, 0, 0)
    }
    fn memory_free(&mut self) -> u64 {
        0
    }
    fn clipboard_get(&mut self) -> String {
        String::new()
    }
    fn clipboard_set(&mut self, _text: &str) {}
}

#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeError {
    pub kind: String,
    pub msg: String,
    pub line: usize,
    pub path: String,
    pub exit_code: Option<i64>,
}

impl RuntimeError {
    pub fn new(path: &str, line: usize, kind: &str, msg: impl Into<String>) -> Self {
        Self {
            kind: kind.to_string(),
            msg: msg.into(),
            line,
            path: path.to_string(),
            exit_code: None,
        }
    }

    pub fn system_exit(path: &str, line: usize, code: i64, msg: impl Into<String>) -> Self {
        Self {
            kind: "SystemExit".to_string(),
            msg: msg.into(),
            line,
            path: path.to_string(),
            exit_code: Some(code),
        }
    }

    pub fn format(&self) -> String {
        if self.msg.is_empty() {
            format!(
                "Traceback (most recent call last):\n  File \"{}\", line {}\n{}",
                self.path, self.line, self.kind
            )
        } else {
            format!(
                "Traceback (most recent call last):\n  File \"{}\", line {}\n{}: {}",
                self.path, self.line, self.kind, self.msg
            )
        }
    }

    pub fn short_msg(&self) -> String {
        if self.msg.is_empty() {
            self.kind.clone()
        } else {
            format!("{}: {}", self.kind, self.msg)
        }
    }
}

pub fn format_syntax_error(path: &str, line: usize, msg: &str) -> String {
    format!("File \"{path}\", line {line}\nSyntaxError: {msg}")
}

pub(crate) enum Signal {
    Break,
    Continue,
    Return(Box<Value>),
    Error(Box<RuntimeError>),
}

pub(crate) type EvalResult<T> = Result<T, Signal>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeKind {
    NoneType,
    Bool,
    Int,
    Float,
    Str,
    List,
    Tuple,
    Dict,
    Set,
    Range,
    Function,
    Super,
    File,
    Window,
    Module,
    Type,
    Exception,
    Object,
}

impl TypeKind {
    fn name(self) -> &'static str {
        match self {
            TypeKind::NoneType => "NoneType",
            TypeKind::Bool => "bool",
            TypeKind::Int => "int",
            TypeKind::Float => "float",
            TypeKind::Str => "str",
            TypeKind::List => "list",
            TypeKind::Tuple => "tuple",
            TypeKind::Dict => "dict",
            TypeKind::Set => "set",
            TypeKind::Range => "range",
            TypeKind::Function => "function",
            TypeKind::Super => "super",
            TypeKind::File => "TextIOWrapper",
            TypeKind::Window => "Window",
            TypeKind::Module => "module",
            TypeKind::Type => "type",
            TypeKind::Exception => "Exception",
            TypeKind::Object => "object",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinFn {
    Print,
    Len,
    Range,
    Int,
    Float,
    Str,
    Bool,
    List,
    Dict,
    Set,
    Tuple,
    Abs,
    Min,
    Max,
    Sum,
    Sorted,
    Enumerate,
    Zip,
    Reversed,
    Round,
    Type,
    IsInstance,
    Input,
    Open,
    Repr,
    Super,
    Map,
    Filter,
    Any,
    All,
    Chr,
    Ord,
    Hex,
    Bin,
    Oct,
    DivMod,
    Pow,
    Stdlib(StdlibFn),
    Exc(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileMode {
    Read,
    Write,
    Append,
}

#[derive(Clone, Debug)]
pub struct FileObj {
    path: String,
    mode: FileMode,
    buf: String,
    cursor: usize,
    closed: bool,
    dirty: bool,
}

impl FileObj {
    fn is_readable(&self) -> bool {
        self.mode == FileMode::Read
    }

    fn is_writable(&self) -> bool {
        matches!(self.mode, FileMode::Write | FileMode::Append)
    }

    fn flush(&mut self, host: &mut dyn Host, path: &str, line: usize) -> EvalResult<()> {
        if self.closed {
            return Ok(());
        }
        if self.is_writable() && self.dirty {
            host.write_file(&self.path, self.buf.as_bytes())
                .map_err(|e| err(path, line, "IOError", e))?;
            self.dirty = false;
        }
        Ok(())
    }

    fn close(&mut self, host: &mut dyn Host, path: &str, line: usize) -> EvalResult<()> {
        if !self.closed {
            let res = self.flush(host, path, line);
            self.closed = true;
            res?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct WindowObj {
    pub id: u64,
    pub title: String,
    pub width: i32,
    pub height: i32,
    pub closed: bool,
}

#[derive(Clone)]
pub struct Function {
    pub name: String,
    pub params: Vec<String>,
    pub defaults: Vec<Option<Value>>,
    pub body: Vec<Stmt>,
    pub closure: Rc<RefCell<Scope>>,
    pub globals: Rc<RefCell<Scope>>,
    pub owner_class: Option<Weak<ClassObj>>,
}

#[derive(Clone)]
pub struct ModuleObj {
    pub name: String,
    pub scope: Rc<RefCell<Scope>>,
}

pub struct ClassObj {
    pub name: String,
    pub base: Option<Rc<ClassObj>>,
    pub methods: RefCell<BTreeMap<String, Value>>,
}

impl ClassObj {
    pub fn lookup(self: &Rc<Self>, name: &str) -> Option<Value> {
        let mut cur = Some(self.clone());
        while let Some(cls) = cur {
            if let Some(val) = cls.methods.borrow().get(name).cloned() {
                return Some(val);
            }
            cur = cls.base.clone();
        }
        None
    }

    pub fn is_subclass_of(self: &Rc<Self>, target: &Rc<Self>) -> bool {
        let mut cur = Some(self.clone());
        while let Some(cls) = cur {
            if Rc::ptr_eq(&cls, target) {
                return true;
            }
            cur = cls.base.clone();
        }
        false
    }
}

pub struct InstanceObj {
    pub class: Rc<ClassObj>,
    pub attrs: RefCell<BTreeMap<String, Value>>,
}

#[derive(Clone)]
pub enum Value {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Rc<RefCell<Vec<Value>>>),
    Tuple(Vec<Value>),
    Dict(Rc<RefCell<Vec<(Value, Value)>>>),
    Set(Rc<RefCell<Vec<Value>>>),
    Range { start: i64, stop: i64, step: i64 },
    Function(Rc<Function>),
    Builtin(BuiltinFn),
    BuiltinMethod { receiver: Box<Value>, name: String },
    BoundMethod { self_val: Box<Value>, func: Rc<Function> },
    Super { start_class: Option<Rc<ClassObj>>, self_val: Box<Value> },
    Class(Rc<ClassObj>),
    Instance(Rc<InstanceObj>),
    File(Rc<RefCell<FileObj>>),
    Window(Rc<RefCell<WindowObj>>),
    Module(Rc<RefCell<ModuleObj>>),
    TypeObj(TypeKind),
    Exception { kind: String, msg: String },
}

impl Value {
    fn type_kind(&self) -> TypeKind {
        match self {
            Value::None => TypeKind::NoneType,
            Value::Bool(_) => TypeKind::Bool,
            Value::Int(_) => TypeKind::Int,
            Value::Float(_) => TypeKind::Float,
            Value::Str(_) => TypeKind::Str,
            Value::List(_) => TypeKind::List,
            Value::Tuple(_) => TypeKind::Tuple,
            Value::Dict(_) => TypeKind::Dict,
            Value::Set(_) => TypeKind::Set,
            Value::Range { .. } => TypeKind::Range,
            Value::Function(_)
            | Value::Builtin(_)
            | Value::BuiltinMethod { .. }
            | Value::BoundMethod { .. } => TypeKind::Function,
            Value::Super { .. } => TypeKind::Super,
            Value::Class(_) => TypeKind::Type,
            Value::Instance(_) => TypeKind::Object,
            Value::File(_) => TypeKind::File,
            Value::Window(_) => TypeKind::Window,
            Value::Module(_) => TypeKind::Module,
            Value::TypeObj(_) => TypeKind::Type,
            Value::Exception { .. } => TypeKind::Exception,
        }
    }

    pub(crate) fn type_name(&self) -> &'static str {
        match self {
            Value::Builtin(_) | Value::BuiltinMethod { .. } => "builtin_function_or_method",
            Value::BoundMethod { .. } => "method",
            other => other.type_kind().name(),
        }
    }

    fn truthy(&self) -> bool {
        match self {
            Value::None => false,
            Value::Bool(b) => *b,
            Value::Int(i) => *i != 0,
            Value::Float(f) => *f != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::List(xs) => !xs.borrow().is_empty(),
            Value::Tuple(xs) => !xs.is_empty(),
            Value::Dict(d) => !d.borrow().is_empty(),
            Value::Set(s) => !s.borrow().is_empty(),
            Value::Range { start, stop, step } => range_len(*start, *stop, *step) > 0,
            _ => true,
        }
    }

    fn is_hashable(&self) -> bool {
        match self {
            Value::List(_) | Value::Dict(_) | Value::Set(_) => false,
            Value::Tuple(xs) => xs.iter().all(Value::is_hashable),
            _ => true,
        }
    }
}

pub struct Scope {
    vars: Vec<(String, Value)>,
    globals: Vec<String>,
    parent: Option<Rc<RefCell<Scope>>>,
}

impl Scope {
    pub(crate) fn new(parent: Option<Rc<RefCell<Scope>>>) -> Rc<RefCell<Self>> {
        Rc::new(RefCell::new(Self {
            vars: Vec::new(),
            globals: Vec::new(),
            parent,
        }))
    }

    pub(crate) fn get_local(&self, name: &str) -> Option<Value> {
        self.vars.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.clone())
    }

    pub(crate) fn set_local(&mut self, name: &str, value: Value) {
        if let Some((_, slot)) = self.vars.iter_mut().find(|(k, _)| k == name) {
            *slot = value;
        } else {
            self.vars.push((name.to_string(), value));
        }
    }

    fn del_local(&mut self, name: &str) -> bool {
        if let Some(pos) = self.vars.iter().position(|(k, _)| k == name) {
            self.vars.remove(pos);
            true
        } else {
            false
        }
    }

    fn is_global(&self, name: &str) -> bool {
        self.globals.iter().any(|g| g == name)
    }

    fn mark_global(&mut self, name: &str) {
        if !self.is_global(name) {
            self.globals.push(name.to_string());
        }
    }
}

pub struct Interpreter {
    builtins: Rc<RefCell<Scope>>,
    globals: Rc<RefCell<Scope>>,
    modules: Vec<(String, Value)>,
    argv: Rc<RefCell<Vec<Value>>>,
    path: String,
    call_depth: usize,
    active_exc: Option<RuntimeError>,
    current_super: Option<(Rc<ClassObj>, Value)>,
}

const EXCEPTION_NAMES: &[&str] = &[
    "BaseException",
    "Exception",
    "SystemExit",
    "ValueError",
    "TypeError",
    "KeyError",
    "IndexError",
    "ZeroDivisionError",
    "NameError",
    "AttributeError",
    "FileNotFoundError",
    "ImportError",
    "ModuleNotFoundError",
    "IOError",
    "OSError",
    "AssertionError",
    "RuntimeError",
    "EOFError",
    "OverflowError",
    "RecursionError",
    "ArithmeticError",
    "LookupError",
];

impl Interpreter {
    pub fn new(path: impl Into<String>) -> Self {
        let path_str = path.into();
        let builtins = Scope::new(None);
        {
            let mut g = builtins.borrow_mut();
            g.set_local("print", Value::Builtin(BuiltinFn::Print));
            g.set_local("len", Value::Builtin(BuiltinFn::Len));
            g.set_local("range", Value::Builtin(BuiltinFn::Range));
            g.set_local("int", Value::Builtin(BuiltinFn::Int));
            g.set_local("float", Value::Builtin(BuiltinFn::Float));
            g.set_local("str", Value::Builtin(BuiltinFn::Str));
            g.set_local("bool", Value::Builtin(BuiltinFn::Bool));
            g.set_local("list", Value::Builtin(BuiltinFn::List));
            g.set_local("dict", Value::Builtin(BuiltinFn::Dict));
            g.set_local("set", Value::Builtin(BuiltinFn::Set));
            g.set_local("tuple", Value::Builtin(BuiltinFn::Tuple));
            g.set_local("abs", Value::Builtin(BuiltinFn::Abs));
            g.set_local("min", Value::Builtin(BuiltinFn::Min));
            g.set_local("max", Value::Builtin(BuiltinFn::Max));
            g.set_local("sum", Value::Builtin(BuiltinFn::Sum));
            g.set_local("sorted", Value::Builtin(BuiltinFn::Sorted));
            g.set_local("enumerate", Value::Builtin(BuiltinFn::Enumerate));
            g.set_local("zip", Value::Builtin(BuiltinFn::Zip));
            g.set_local("reversed", Value::Builtin(BuiltinFn::Reversed));
            g.set_local("round", Value::Builtin(BuiltinFn::Round));
            g.set_local("type", Value::Builtin(BuiltinFn::Type));
            g.set_local("isinstance", Value::Builtin(BuiltinFn::IsInstance));
            g.set_local("input", Value::Builtin(BuiltinFn::Input));
            g.set_local("open", Value::Builtin(BuiltinFn::Open));
            g.set_local("repr", Value::Builtin(BuiltinFn::Repr));
            g.set_local("super", Value::Builtin(BuiltinFn::Super));
            g.set_local("map", Value::Builtin(BuiltinFn::Map));
            g.set_local("filter", Value::Builtin(BuiltinFn::Filter));
            g.set_local("any", Value::Builtin(BuiltinFn::Any));
            g.set_local("all", Value::Builtin(BuiltinFn::All));
            g.set_local("chr", Value::Builtin(BuiltinFn::Chr));
            g.set_local("ord", Value::Builtin(BuiltinFn::Ord));
            g.set_local("hex", Value::Builtin(BuiltinFn::Hex));
            g.set_local("bin", Value::Builtin(BuiltinFn::Bin));
            g.set_local("oct", Value::Builtin(BuiltinFn::Oct));
            g.set_local("divmod", Value::Builtin(BuiltinFn::DivMod));
            g.set_local("pow", Value::Builtin(BuiltinFn::Pow));
            for &name in EXCEPTION_NAMES {
                g.set_local(name, Value::Builtin(BuiltinFn::Exc(name)));
            }
        }
        let globals = Scope::new(Some(builtins.clone()));
        globals.borrow_mut().set_local("__name__", Value::Str("__main__".to_string()));
        let argv = Rc::new(RefCell::new(vec![Value::Str(path_str.clone())]));
        Self {
            builtins,
            globals,
            modules: Vec::new(),
            argv,
            path: path_str,
            call_depth: 0,
            active_exc: None,
            current_super: None,
        }
    }

    pub fn set_argv(&mut self, args: Vec<String>) {
        let mut list = self.argv.borrow_mut();
        list.clear();
        for arg in args {
            list.push(Value::Str(arg));
        }
    }

    pub(crate) fn current_path(&self) -> &str {
        &self.path
    }

    pub fn eval_module(&mut self, stmts: &[Stmt], host: &mut dyn Host) -> Result<Value, RuntimeError> {
        let env = self.globals.clone();
        let mut last = Value::None;
        for stmt in stmts {
            match self.exec_stmt(stmt, &env, host) {
                Ok(v) => last = v,
                Err(Signal::Error(e)) => return Err(*e),
                Err(Signal::Return(_)) => {
                    return Err(RuntimeError::new(&self.path, stmt.line, "SyntaxError", "'return' outside function"));
                }
                Err(Signal::Break) => {
                    return Err(RuntimeError::new(&self.path, stmt.line, "SyntaxError", "'break' outside loop"));
                }
                Err(Signal::Continue) => {
                    return Err(RuntimeError::new(&self.path, stmt.line, "SyntaxError", "'continue' not properly in loop"));
                }
            }
        }
        Ok(last)
    }

    fn err(&self, line: usize, kind: &str, msg: impl Into<String>) -> Signal {
        err(&self.path, line, kind, msg)
    }

    fn lookup(&self, env: &Rc<RefCell<Scope>>, name: &str, line: usize) -> EvalResult<Value> {
        if env.borrow().is_global(name) {
            return self
                .globals
                .borrow()
                .get_local(name)
                .or_else(|| self.builtins.borrow().get_local(name))
                .ok_or_else(|| self.err(line, "NameError", format!("name '{name}' is not defined")));
        }
        let mut cur = Some(env.clone());
        while let Some(scope) = cur {
            let (found, parent) = {
                let s = scope.borrow();
                (s.get_local(name), s.parent.clone())
            };
            if let Some(val) = found {
                return Ok(val);
            }
            cur = parent;
        }
        Err(self.err(line, "NameError", format!("name '{name}' is not defined")))
    }

    fn assign_var(&self, env: &Rc<RefCell<Scope>>, name: &str, value: Value) {
        if env.borrow().is_global(name) {
            self.globals.borrow_mut().set_local(name, value);
        } else {
            env.borrow_mut().set_local(name, value);
        }
    }

    fn exec_block(&mut self, stmts: &[Stmt], env: &Rc<RefCell<Scope>>, host: &mut dyn Host) -> EvalResult<Value> {
        let mut last = Value::None;
        for stmt in stmts {
            last = self.exec_stmt(stmt, env, host)?;
        }
        Ok(last)
    }

    fn exec_stmt(&mut self, stmt: &Stmt, env: &Rc<RefCell<Scope>>, host: &mut dyn Host) -> EvalResult<Value> {
        match &stmt.kind {
            StmtKind::Pass => Ok(Value::None),
            StmtKind::Break => Err(Signal::Break),
            StmtKind::Continue => Err(Signal::Continue),
            StmtKind::Return(expr) => {
                let val = match expr {
                    Some(e) => self.eval_expr(e, env, host)?,
                    None => Value::None,
                };
                Err(Signal::Return(Box::new(val)))
            }
            StmtKind::Global(names) => {
                let mut s = env.borrow_mut();
                for n in names {
                    s.mark_global(n);
                }
                Ok(Value::None)
            }
            StmtKind::Expr(expr) => self.eval_expr(expr, env, host),
            StmtKind::Assign { targets, value } => {
                let val = self.eval_expr(value, env, host)?;
                for target in targets {
                    self.assign_target(target, val.clone(), env, host, stmt.line)?;
                }
                Ok(Value::None)
            }
            StmtKind::AugAssign { target, op, value } => {
                self.exec_aug_assign(target, *op, value, env, host, stmt.line)?;
                Ok(Value::None)
            }
            StmtKind::If { branches, else_body } => {
                for (cond, body) in branches {
                    if self.eval_expr(cond, env, host)?.truthy() {
                        self.exec_block(body, env, host)?;
                        return Ok(Value::None);
                    }
                }
                if !else_body.is_empty() {
                    self.exec_block(else_body, env, host)?;
                }
                Ok(Value::None)
            }
            StmtKind::While { cond, body, else_body } => {
                let mut broke = false;
                loop {
                    if !self.eval_expr(cond, env, host)?.truthy() {
                        break;
                    }
                    match self.exec_block(body, env, host) {
                        Ok(_) | Err(Signal::Continue) => {}
                        Err(Signal::Break) => {
                            broke = true;
                            break;
                        }
                        Err(other) => return Err(other),
                    }
                }
                if !broke && !else_body.is_empty() {
                    self.exec_block(else_body, env, host)?;
                }
                Ok(Value::None)
            }
            StmtKind::For { target, iter, body, else_body } => {
                let iterable = self.eval_expr(iter, env, host)?;
                let items = self.to_iter_vec(&iterable, host, stmt.line)?;
                let mut broke = false;
                for item in items {
                    self.assign_target(target, item, env, host, stmt.line)?;
                    match self.exec_block(body, env, host) {
                        Ok(_) | Err(Signal::Continue) => {}
                        Err(Signal::Break) => {
                            broke = true;
                            break;
                        }
                        Err(other) => return Err(other),
                    }
                }
                if !broke && !else_body.is_empty() {
                    self.exec_block(else_body, env, host)?;
                }
                Ok(Value::None)
            }
            StmtKind::Def { name, params, body } => {
                let mut pnames = Vec::with_capacity(params.len());
                let mut defaults = Vec::with_capacity(params.len());
                for p in params {
                    pnames.push(p.name.clone());
                    let def_val = match &p.default {
                        Some(expr) => Some(self.eval_expr(expr, env, host)?),
                        None => None,
                    };
                    defaults.push(def_val);
                }
                let func = Value::Function(Rc::new(Function {
                    name: name.clone(),
                    params: pnames,
                    defaults,
                    body: body.clone(),
                    closure: env.clone(),
                    globals: self.globals.clone(),
                    owner_class: None,
                }));
                self.assign_var(env, name, func);
                Ok(Value::None)
            }
            StmtKind::Class { name, base, body } => {
                let base_cls = match base {
                    Some(expr) => match self.eval_expr(expr, env, host)? {
                        Value::Class(c) => Some(c),
                        other => {
                            return Err(self.err(
                                expr.line,
                                "TypeError",
                                format!("base class must be a class, not {}", other.type_name()),
                            ));
                        }
                    },
                    None => None,
                };
                let class_scope = Scope::new(Some(env.clone()));
                match self.exec_block(body, &class_scope, host) {
                    Ok(_) => {}
                    Err(Signal::Error(e)) => return Err(Signal::Error(e)),
                    Err(Signal::Return(_)) => {
                        return Err(self.err(stmt.line, "SyntaxError", "'return' outside function"));
                    }
                    Err(Signal::Break) => {
                        return Err(self.err(stmt.line, "SyntaxError", "'break' outside loop"));
                    }
                    Err(Signal::Continue) => {
                        return Err(self.err(
                            stmt.line,
                            "SyntaxError",
                            "'continue' not properly in loop",
                        ));
                    }
                }
                let mut methods = BTreeMap::new();
                let mut own_methods = Vec::new();
                for (k, v) in class_scope.borrow().vars.iter() {
                    let val = match v {
                        Value::Function(f) if Rc::ptr_eq(&f.closure, &class_scope) => {
                            own_methods.push(k.clone());
                            Value::Function(Rc::new(Function {
                                name: f.name.clone(),
                                params: f.params.clone(),
                                defaults: f.defaults.clone(),
                                body: f.body.clone(),
                                closure: env.clone(),
                                globals: f.globals.clone(),
                                owner_class: None,
                            }))
                        }
                        other => other.clone(),
                    };
                    methods.insert(k.clone(), val);
                }
                let cls = Rc::new(ClassObj {
                    name: name.clone(),
                    base: base_cls,
                    methods: RefCell::new(methods),
                });
                {
                    let mut mmap = cls.methods.borrow_mut();
                    for key in own_methods {
                        if let Some(Value::Function(f)) = mmap.get(&key).cloned() {
                            mmap.insert(
                                key,
                                Value::Function(Rc::new(Function {
                                    name: f.name.clone(),
                                    params: f.params.clone(),
                                    defaults: f.defaults.clone(),
                                    body: f.body.clone(),
                                    closure: f.closure.clone(),
                                    globals: f.globals.clone(),
                                    owner_class: Some(Rc::downgrade(&cls)),
                                })),
                            );
                        }
                    }
                }
                self.assign_var(env, name, Value::Class(cls));
                Ok(Value::None)
            }
            StmtKind::With { items, body } => {
                let mut entered: Vec<Value> = Vec::with_capacity(items.len());
                let mut result = Ok(Value::None);
                for item in items {
                    let ctx = match self.eval_expr(&item.expr, env, host) {
                        Ok(v) => v,
                        Err(s) => {
                            result = Err(s);
                            break;
                        }
                    };
                    entered.push(ctx.clone());
                    if let Some(target) = &item.target {
                        if let Err(s) = self.assign_target(target, ctx, env, host, stmt.line) {
                            result = Err(s);
                            break;
                        }
                    }
                }
                if result.is_ok() {
                    result = self.exec_block(body, env, host).map(|_| Value::None);
                }
                // Always exit context managers in LIFO order.
                for ctx in entered.into_iter().rev() {
                    match ctx {
                        Value::File(f) => {
                            let close_res = f.borrow_mut().close(host, &self.path, stmt.line);
                            if result.is_ok() {
                                if let Err(s) = close_res {
                                    result = Err(s);
                                }
                            }
                        }
                        Value::Window(w) => {
                            let mut win = w.borrow_mut();
                            if !win.closed {
                                win.closed = true;
                                host.ui_close(win.id);
                            }
                        }
                        _ => {}
                    }
                }
                result
            }
            StmtKind::Try { body, handlers, else_body, finally_body } => {
                let mut outcome = self.exec_block(body, env, host).map(|_| Value::None);
                let mut had_exc = false;
                if let Err(Signal::Error(e)) = outcome {
                    had_exc = true;
                    let mut handled = false;
                    let mut handler_outcome = Err(Signal::Error(e.clone()));
                    for h in handlers {
                        if exc_matches(&e.kind, &h.exc_types) {
                            handled = true;
                            let prev_exc = self.active_exc.replace((*e).clone());
                            if let Some(name) = &h.name {
                                self.assign_var(
                                    env,
                                    name,
                                    Value::Exception { kind: e.kind.clone(), msg: e.msg.clone() },
                                );
                            }
                            handler_outcome = self.exec_block(&h.body, env, host).map(|_| Value::None);
                            self.active_exc = prev_exc;
                            break;
                        }
                    }
                    if handled {
                        outcome = handler_outcome;
                    } else {
                        outcome = Err(Signal::Error(e));
                    }
                }
                if !had_exc && outcome.is_ok() && !else_body.is_empty() {
                    outcome = self.exec_block(else_body, env, host).map(|_| Value::None);
                }
                if !finally_body.is_empty() {
                    let fin = self.exec_block(finally_body, env, host).map(|_| Value::None);
                    if fin.is_err() {
                        return fin;
                    }
                }
                outcome
            }
            StmtKind::Assert { test, msg } => {
                if !self.eval_expr(test, env, host)?.truthy() {
                    let text = match msg {
                        Some(m) => {
                            let val = self.eval_expr(m, env, host)?;
                            self.value_to_str_eval(&val, host, stmt.line)?
                        }
                        None => String::new(),
                    };
                    return Err(self.err(stmt.line, "AssertionError", text));
                }
                Ok(Value::None)
            }
            StmtKind::Raise(expr) => match expr {
                None => {
                    if let Some(e) = &self.active_exc {
                        Err(Signal::Error(Box::new(e.clone())))
                    } else {
                        Err(self.err(stmt.line, "RuntimeError", "No active exception to reraise"))
                    }
                }
                Some(e) => {
                    let val = self.eval_expr(e, env, host)?;
                    match val {
                        Value::Exception { kind, msg } => Err(self.err(stmt.line, &kind, msg)),
                        Value::Builtin(BuiltinFn::Exc(kind)) => Err(self.err(stmt.line, kind, "")),
                        Value::Str(msg) => Err(self.err(stmt.line, "Exception", msg)),
                        other => Err(self.err(
                            stmt.line,
                            "TypeError",
                            format!("exceptions must derive from BaseException, not {}", other.type_name()),
                        )),
                    }
                }
            },
            StmtKind::Del(targets) => {
                for target in targets {
                    self.exec_del_target(target, env, host, stmt.line)?;
                }
                Ok(Value::None)
            }
            StmtKind::Import(items) => {
                self.exec_import(items, env, host, stmt.line)?;
                Ok(Value::None)
            }
            StmtKind::FromImport { module, items } => {
                self.exec_from_import(module, items, env, host, stmt.line)?;
                Ok(Value::None)
            }
        }
    }

    fn cached_module(&self, name: &str) -> Option<Value> {
        self.modules.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
    }

    fn cache_module(&mut self, name: &str, val: Value) {
        if let Some((_, slot)) = self.modules.iter_mut().find(|(k, _)| k == name) {
            *slot = val;
        } else {
            self.modules.push((name.to_string(), val));
        }
    }

    fn load_module(&mut self, module_name: &str, host: &mut dyn Host, line: usize) -> EvalResult<Value> {
        if let Some(cached) = self.cached_module(module_name) {
            return Ok(cached);
        }
        if module_name == "os.path" {
            let os_mod = self.load_module("os", host, line)?;
            let path_mod = self.eval_attr(os_mod, "path", line)?;
            self.cache_module("os.path", path_mod.clone());
            return Ok(path_mod);
        }
        if let Some(builtin_mod) = stdlib::build_builtin_module(module_name, &self.argv) {
            if module_name == "os" {
                if let Ok(path_mod) = self.eval_attr(builtin_mod.clone(), "path", line) {
                    self.cache_module("os.path", path_mod);
                }
            }
            self.cache_module(module_name, builtin_mod.clone());
            return Ok(builtin_mod);
        }

        let rel = format!("{}.py", module_name.replace('.', "/"));
        let mut candidates = Vec::with_capacity(2);
        if let Some((dir, _)) = self.path.rsplit_once('/') {
            let full = if dir.is_empty() {
                format!("/{rel}")
            } else {
                format!("{dir}/{rel}")
            };
            candidates.push(full);
        }
        if !candidates.iter().any(|c| c == &rel) {
            candidates.push(rel);
        }

        let mut loaded: Option<(String, Vec<u8>)> = None;
        for cand in candidates {
            if let Ok(bytes) = host.read_file(&cand) {
                loaded = Some((cand, bytes));
                break;
            }
        }
        let Some((found_path, bytes)) = loaded else {
            return Err(self.err(
                line,
                "ModuleNotFoundError",
                format!("No module named '{module_name}'"),
            ));
        };
        let source = String::from_utf8(bytes).map_err(|_| {
            err(&found_path, 0, "SyntaxError", format!("file '{found_path}' is not valid UTF-8"))
        })?;
        let stmts = crate::parser::parse_source(&source).map_err(|e| {
            err(&found_path, e.line, "SyntaxError", e.msg)
        })?;

        let mod_scope = Scope::new(Some(self.builtins.clone()));
        mod_scope
            .borrow_mut()
            .set_local("__name__", Value::Str(module_name.to_string()));
        let module_val = Value::Module(Rc::new(RefCell::new(ModuleObj {
            name: module_name.to_string(),
            scope: mod_scope.clone(),
        })));
        self.cache_module(module_name, module_val.clone());

        let prev_globals = core::mem::replace(&mut self.globals, mod_scope.clone());
        let prev_path = core::mem::replace(&mut self.path, found_path.clone());
        let res = self.exec_block(&stmts, &mod_scope, host);
        self.globals = prev_globals;
        self.path = prev_path;

        match res {
            Ok(_) => Ok(module_val),
            Err(Signal::Error(e)) => {
                self.modules.retain(|(k, _)| k != module_name);
                Err(Signal::Error(e))
            }
            Err(Signal::Return(_)) => {
                self.modules.retain(|(k, _)| k != module_name);
                Err(err(&found_path, line, "SyntaxError", "'return' outside function"))
            }
            Err(Signal::Break) => {
                self.modules.retain(|(k, _)| k != module_name);
                Err(err(&found_path, line, "SyntaxError", "'break' outside loop"))
            }
            Err(Signal::Continue) => {
                self.modules.retain(|(k, _)| k != module_name);
                Err(err(&found_path, line, "SyntaxError", "'continue' not properly in loop"))
            }
        }
    }

    fn exec_import(
        &mut self,
        items: &[ImportItem],
        env: &Rc<RefCell<Scope>>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<()> {
        for item in items {
            let module_val = self.load_module(&item.name, host, line)?;
            if let Some(alias) = &item.alias {
                self.assign_var(env, alias, module_val);
            } else if let Some((root, rest)) = item.name.split_once('.') {
                let root_mod = if let Some(existing) = self.cached_module(root) {
                    existing
                } else {
                    let pkg = Value::Module(Rc::new(RefCell::new(ModuleObj {
                        name: root.to_string(),
                        scope: Scope::new(None),
                    })));
                    self.cache_module(root, pkg.clone());
                    pkg
                };
                if !rest.contains('.') && item.name != "os.path" {
                    if let Value::Module(m) = &root_mod {
                        m.borrow().scope.borrow_mut().set_local(rest, module_val);
                    }
                } else if rest.contains('.') {
                    let mut cur = root_mod.clone();
                    let parts: Vec<&str> = rest.split('.').collect();
                    let mut prefix = root.to_string();
                    for (i, part) in parts.iter().enumerate() {
                        prefix.push('.');
                        prefix.push_str(part);
                        let child = if i + 1 == parts.len() {
                            module_val.clone()
                        } else if let Some(existing) = self.cached_module(&prefix) {
                            existing
                        } else {
                            let pkg = Value::Module(Rc::new(RefCell::new(ModuleObj {
                                name: prefix.clone(),
                                scope: Scope::new(None),
                            })));
                            self.cache_module(&prefix, pkg.clone());
                            pkg
                        };
                        if let Value::Module(m) = &cur {
                            m.borrow().scope.borrow_mut().set_local(part, child.clone());
                        }
                        cur = child;
                    }
                }
                self.assign_var(env, root, root_mod);
            } else {
                self.assign_var(env, &item.name, module_val);
            }
        }
        Ok(())
    }

    fn exec_from_import(
        &mut self,
        module: &str,
        items: &[ImportItem],
        env: &Rc<RefCell<Scope>>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<()> {
        let module_val = self.load_module(module, host, line)?;
        let Value::Module(mod_obj) = module_val else {
            return Err(self.err(line, "ImportError", format!("cannot import from '{module}'")));
        };
        for item in items {
            let val = mod_obj
                .borrow()
                .scope
                .borrow()
                .get_local(&item.name)
                .ok_or_else(|| {
                    self.err(
                        line,
                        "ImportError",
                        format!("cannot import name '{}' from '{module}'", item.name),
                    )
                })?;
            let bind_name = item.alias.as_deref().unwrap_or(&item.name);
            self.assign_var(env, bind_name, val);
        }
        Ok(())
    }

    fn exec_del_target(
        &mut self,
        target: &Target,
        env: &Rc<RefCell<Scope>>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<()> {
        match target {
            Target::Name(name) => {
                let deleted = if env.borrow().is_global(name) {
                    self.globals.borrow_mut().del_local(name)
                } else {
                    env.borrow_mut().del_local(name)
                };
                if !deleted {
                    return Err(self.err(line, "NameError", format!("name '{name}' is not defined")));
                }
                Ok(())
            }
            Target::Attr { obj, name } => {
                let container = self.eval_expr(obj, env, host)?;
                match container {
                    Value::Instance(inst) => {
                        if inst.attrs.borrow_mut().remove(name).is_none() {
                            return Err(self.err(
                                line,
                                "AttributeError",
                                format!("'{}' object has no attribute '{name}'", inst.class.name),
                            ));
                        }
                        Ok(())
                    }
                    Value::Class(cls) => {
                        if cls.methods.borrow_mut().remove(name).is_none() {
                            return Err(self.err(
                                line,
                                "AttributeError",
                                format!("type object '{}' has no attribute '{name}'", cls.name),
                            ));
                        }
                        Ok(())
                    }
                    other => Err(self.err(
                        line,
                        "AttributeError",
                        format!("'{}' object has no attribute '{name}'", other.type_name()),
                    )),
                }
            }
            Target::Index { obj, index } => {
                let container = self.eval_expr(obj, env, host)?;
                let key = self.eval_expr(index, env, host)?;
                match container {
                    Value::List(xs) => {
                        let idx = self.resolve_index(&key, xs.borrow().len(), line)?;
                        xs.borrow_mut().remove(idx);
                        Ok(())
                    }
                    Value::Dict(d) => {
                        ensure_hashable(&key, &self.path, line)?;
                        let mut map = d.borrow_mut();
                        if let Some(pos) = map.iter().position(|(k, _)| values_equal(k, &key)) {
                            map.remove(pos);
                            Ok(())
                        } else {
                            Err(self.err(line, "KeyError", value_repr(&key)))
                        }
                    }
                    other => Err(self.err(
                        line,
                        "TypeError",
                        format!("'{}' object doesn't support item deletion", other.type_name()),
                    )),
                }
            }
            Target::Tuple(items) => {
                for item in items {
                    self.exec_del_target(item, env, host, line)?;
                }
                Ok(())
            }
        }
    }

    fn assign_target(
        &mut self,
        target: &Target,
        value: Value,
        env: &Rc<RefCell<Scope>>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<()> {
        match target {
            Target::Name(name) => {
                self.assign_var(env, name, value);
                Ok(())
            }
            Target::Attr { obj, name } => {
                let container = self.eval_expr(obj, env, host)?;
                self.set_attr(container, name, value, line)
            }
            Target::Index { obj, index } => {
                let container = self.eval_expr(obj, env, host)?;
                let key = self.eval_expr(index, env, host)?;
                self.set_item(container, key, value, line)
            }
            Target::Tuple(targets) => {
                let items = self.to_iter_vec(&value, host, line)?;
                if items.len() < targets.len() {
                    return Err(self.err(
                        line,
                        "ValueError",
                        format!("not enough values to unpack (expected {}, got {})", targets.len(), items.len()),
                    ));
                }
                if items.len() > targets.len() {
                    return Err(self.err(
                        line,
                        "ValueError",
                        format!("too many values to unpack (expected {})", targets.len()),
                    ));
                }
                for (t, v) in targets.iter().zip(items) {
                    self.assign_target(t, v, env, host, line)?;
                }
                Ok(())
            }
        }
    }

    fn set_attr(&self, container: Value, name: &str, value: Value, line: usize) -> EvalResult<()> {
        match container {
            Value::Instance(inst) => {
                inst.attrs.borrow_mut().insert(name.to_string(), value);
                Ok(())
            }
            Value::Class(cls) => {
                cls.methods.borrow_mut().insert(name.to_string(), value);
                Ok(())
            }
            other => Err(self.err(
                line,
                "AttributeError",
                format!("'{}' object has no attribute '{name}'", other.type_name()),
            )),
        }
    }

    fn set_item(&self, container: Value, key: Value, value: Value, line: usize) -> EvalResult<()> {
        match container {
            Value::List(xs) => {
                let idx = self.resolve_index(&key, xs.borrow().len(), line)?;
                xs.borrow_mut()[idx] = value;
                Ok(())
            }
            Value::Dict(d) => {
                ensure_hashable(&key, &self.path, line)?;
                let mut map = d.borrow_mut();
                if let Some((_, slot)) = map.iter_mut().find(|(k, _)| values_equal(k, &key)) {
                    *slot = value;
                } else {
                    map.push((key, value));
                }
                Ok(())
            }
            other => Err(self.err(
                line,
                "TypeError",
                format!("'{}' object does not support item assignment", other.type_name()),
            )),
        }
    }

    fn exec_aug_assign(
        &mut self,
        target: &Target,
        op: BinOp,
        value_expr: &Expr,
        env: &Rc<RefCell<Scope>>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<()> {
        match target {
            Target::Name(name) => {
                let old = self.lookup(env, name, line)?;
                let rhs = self.eval_expr(value_expr, env, host)?;
                if op == BinOp::Add {
                    if let Value::List(xs) = &old {
                        let extra = self.to_iter_vec(&rhs, host, line)?;
                        xs.borrow_mut().extend(extra);
                        return Ok(());
                    }
                }
                let new_val = self.eval_binop(old, op, rhs, line)?;
                self.assign_var(env, name, new_val);
                Ok(())
            }
            Target::Attr { obj, name } => {
                let container = self.eval_expr(obj, env, host)?;
                let old = self.eval_attr(container.clone(), name, line)?;
                let rhs = self.eval_expr(value_expr, env, host)?;
                if op == BinOp::Add {
                    if let Value::List(xs) = &old {
                        let extra = self.to_iter_vec(&rhs, host, line)?;
                        xs.borrow_mut().extend(extra);
                        return Ok(());
                    }
                }
                let new_val = self.eval_binop(old, op, rhs, line)?;
                self.set_attr(container, name, new_val, line)
            }
            Target::Index { obj, index } => {
                let container = self.eval_expr(obj, env, host)?;
                let key = self.eval_expr(index, env, host)?;
                let old = self.get_item(&container, &key, line)?;
                let rhs = self.eval_expr(value_expr, env, host)?;
                if op == BinOp::Add {
                    if let Value::List(xs) = &old {
                        let extra = self.to_iter_vec(&rhs, host, line)?;
                        xs.borrow_mut().extend(extra);
                        return Ok(());
                    }
                }
                let new_val = self.eval_binop(old, op, rhs, line)?;
                self.set_item(container, key, new_val, line)
            }
            Target::Tuple(_) => Err(self.err(
                line,
                "SyntaxError",
                "illegal expression for augmented assignment",
            )),
        }
    }

    fn eval_expr(&mut self, expr: &Expr, env: &Rc<RefCell<Scope>>, host: &mut dyn Host) -> EvalResult<Value> {
        let line = expr.line;
        match &expr.kind {
            ExprKind::None => Ok(Value::None),
            ExprKind::Bool(b) => Ok(Value::Bool(*b)),
            ExprKind::Int(i) => Ok(Value::Int(*i)),
            ExprKind::Float(f) => Ok(Value::Float(*f)),
            ExprKind::Str(s) => Ok(Value::Str(s.clone())),
            ExprKind::FStr(parts) => {
                let mut out = String::new();
                for part in parts {
                    match part {
                        ParsedFStrPart::Text(t) => out.push_str(t),
                        ParsedFStrPart::Expr { expr, spec } => {
                            let val = self.eval_expr(expr, env, host)?;
                            match spec {
                                None => out.push_str(&self.value_to_str_eval(&val, host, expr.line)?),
                                Some(s) => out.push_str(&self.format_with_spec_eval(&val, s, host, expr.line)?),
                            }
                        }
                    }
                }
                Ok(Value::Str(out))
            }
            ExprKind::Name(name) => self.lookup(env, name, line),
            ExprKind::List(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.eval_expr(item, env, host)?);
                }
                Ok(Value::List(Rc::new(RefCell::new(out))))
            }
            ExprKind::Tuple(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.eval_expr(item, env, host)?);
                }
                Ok(Value::Tuple(out))
            }
            ExprKind::Dict(entries) => {
                let mut map: Vec<(Value, Value)> = Vec::with_capacity(entries.len());
                for (k, v) in entries {
                    let key = self.eval_expr(k, env, host)?;
                    ensure_hashable(&key, &self.path, k.line)?;
                    let val = self.eval_expr(v, env, host)?;
                    if let Some((_, slot)) = map.iter_mut().find(|(ek, _)| values_equal(ek, &key)) {
                        *slot = val;
                    } else {
                        map.push((key, val));
                    }
                }
                Ok(Value::Dict(Rc::new(RefCell::new(map))))
            }
            ExprKind::Set(items) => {
                let mut out: Vec<Value> = Vec::with_capacity(items.len());
                for item in items {
                    let val = self.eval_expr(item, env, host)?;
                    ensure_hashable(&val, &self.path, item.line)?;
                    set_add(&mut out, val);
                }
                Ok(Value::Set(Rc::new(RefCell::new(out))))
            }
            ExprKind::ListComp { elt, clauses } => {
                let comp_env = Scope::new(Some(env.clone()));
                let mut out = Vec::new();
                self.eval_comp_clauses(elt, clauses, 0, &comp_env, &mut out, host, line)?;
                Ok(Value::List(Rc::new(RefCell::new(out))))
            }
            ExprKind::DictComp { key, value, clauses } => {
                let comp_env = Scope::new(Some(env.clone()));
                let mut map = Vec::new();
                self.eval_dict_comp_clauses(key, value, clauses, 0, &comp_env, &mut map, host, line)?;
                Ok(Value::Dict(Rc::new(RefCell::new(map))))
            }
            ExprKind::Lambda { params, body } => {
                let mut pnames = Vec::with_capacity(params.len());
                let mut defaults = Vec::with_capacity(params.len());
                for p in params {
                    pnames.push(p.name.clone());
                    let def_val = match &p.default {
                        Some(expr) => Some(self.eval_expr(expr, env, host)?),
                        None => None,
                    };
                    defaults.push(def_val);
                }
                Ok(Value::Function(Rc::new(Function {
                    name: "<lambda>".to_string(),
                    params: pnames,
                    defaults,
                    body: vec![Stmt {
                        kind: StmtKind::Return(Some((**body).clone())),
                        line: body.line,
                    }],
                    closure: env.clone(),
                    globals: self.globals.clone(),
                    owner_class: None,
                })))
            }
            ExprKind::Unary { op, expr } => {
                let val = self.eval_expr(expr, env, host)?;
                match op {
                    UnaryOp::Not => Ok(Value::Bool(!val.truthy())),
                    UnaryOp::Neg => match val {
                        Value::Bool(b) => Ok(Value::Int(-(b as i64))),
                        Value::Int(i) => i
                            .checked_neg()
                            .map(Value::Int)
                            .ok_or_else(|| self.err(line, "OverflowError", "integer overflow")),
                        Value::Float(f) => Ok(Value::Float(-f)),
                        other => Err(self.err(
                            line,
                            "TypeError",
                            format!("bad operand type for unary -: '{}'", other.type_name()),
                        )),
                    },
                    UnaryOp::Pos => match val {
                        Value::Bool(b) => Ok(Value::Int(b as i64)),
                        Value::Int(i) => Ok(Value::Int(i)),
                        Value::Float(f) => Ok(Value::Float(f)),
                        other => Err(self.err(
                            line,
                            "TypeError",
                            format!("bad operand type for unary +: '{}'", other.type_name()),
                        )),
                    },
                }
            }
            ExprKind::Binary { left, op, right } => {
                let l = self.eval_expr(left, env, host)?;
                let r = self.eval_expr(right, env, host)?;
                self.eval_binop(l, *op, r, line)
            }
            ExprKind::BoolOp { op, values } => {
                let mut last = Value::None;
                for v in values {
                    last = self.eval_expr(v, env, host)?;
                    match op {
                        BoolOp::And if !last.truthy() => return Ok(last),
                        BoolOp::Or if last.truthy() => return Ok(last),
                        _ => {}
                    }
                }
                Ok(last)
            }
            ExprKind::Compare { left, ops } => {
                let mut cur = self.eval_expr(left, env, host)?;
                for (op, rhs_expr) in ops {
                    let rhs = self.eval_expr(rhs_expr, env, host)?;
                    let ok = self.eval_cmp(&cur, *op, &rhs, rhs_expr.line)?;
                    if !ok {
                        return Ok(Value::Bool(false));
                    }
                    cur = rhs;
                }
                Ok(Value::Bool(true))
            }
            ExprKind::Ternary { body, cond, else_body } => {
                if self.eval_expr(cond, env, host)?.truthy() {
                    self.eval_expr(body, env, host)
                } else {
                    self.eval_expr(else_body, env, host)
                }
            }
            ExprKind::Call { func, args, kwargs } => {
                let callee = self.eval_expr(func, env, host)?;
                let mut eval_args = Vec::with_capacity(args.len());
                for a in args {
                    eval_args.push(self.eval_expr(a, env, host)?);
                }
                let mut eval_kwargs = Vec::with_capacity(kwargs.len());
                for (k, v) in kwargs {
                    eval_kwargs.push((k.clone(), self.eval_expr(v, env, host)?));
                }
                self.call_value(callee, eval_args, eval_kwargs, host, line)
            }
            ExprKind::Index { obj, index } => {
                let container = self.eval_expr(obj, env, host)?;
                let key = self.eval_expr(index, env, host)?;
                self.get_item(&container, &key, line)
            }
            ExprKind::Slice { obj, start, stop, step } => {
                let container = self.eval_expr(obj, env, host)?;
                let s = match start {
                    Some(e) => Some(self.eval_expr(e, env, host)?),
                    None => None,
                };
                let e = match stop {
                    Some(e) => Some(self.eval_expr(e, env, host)?),
                    None => None,
                };
                let st = match step {
                    Some(e) => Some(self.eval_expr(e, env, host)?),
                    None => None,
                };
                self.eval_slice(&container, s.as_ref(), e.as_ref(), st.as_ref(), line)
            }
            ExprKind::Attr { obj, name } => {
                let receiver = self.eval_expr(obj, env, host)?;
                self.eval_attr(receiver, name, line)
            }
        }
    }

    fn eval_comp_clauses(
        &mut self,
        elt: &Expr,
        clauses: &[CompClause],
        idx: usize,
        env: &Rc<RefCell<Scope>>,
        out: &mut Vec<Value>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<()> {
        if idx >= clauses.len() {
            out.push(self.eval_expr(elt, env, host)?);
            return Ok(());
        }
        let clause = &clauses[idx];
        let iterable = self.eval_expr(&clause.iter, env, host)?;
        let items = self.to_iter_vec(&iterable, host, clause.iter.line)?;
        for item in items {
            self.assign_target(&clause.target, item, env, host, line)?;
            let mut keep = true;
            for cond in &clause.ifs {
                if !self.eval_expr(cond, env, host)?.truthy() {
                    keep = false;
                    break;
                }
            }
            if keep {
                self.eval_comp_clauses(elt, clauses, idx + 1, env, out, host, line)?;
            }
        }
        Ok(())
    }

    fn eval_dict_comp_clauses(
        &mut self,
        key: &Expr,
        value: &Expr,
        clauses: &[CompClause],
        idx: usize,
        env: &Rc<RefCell<Scope>>,
        out: &mut Vec<(Value, Value)>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<()> {
        if idx >= clauses.len() {
            let k = self.eval_expr(key, env, host)?;
            ensure_hashable(&k, &self.path, key.line)?;
            let v = self.eval_expr(value, env, host)?;
            dict_set(out, k, v);
            return Ok(());
        }
        let clause = &clauses[idx];
        let iterable = self.eval_expr(&clause.iter, env, host)?;
        let items = self.to_iter_vec(&iterable, host, clause.iter.line)?;
        for item in items {
            self.assign_target(&clause.target, item, env, host, line)?;
            let mut keep = true;
            for cond in &clause.ifs {
                if !self.eval_expr(cond, env, host)?.truthy() {
                    keep = false;
                    break;
                }
            }
            if keep {
                self.eval_dict_comp_clauses(key, value, clauses, idx + 1, env, out, host, line)?;
            }
        }
        Ok(())
    }

    fn eval_attr(&self, receiver: Value, name: &str, line: usize) -> EvalResult<Value> {
        match (&receiver, name) {
            (
                Value::Str(_),
                "strip" | "lstrip" | "rstrip" | "split" | "splitlines" | "join" | "upper"
                | "lower" | "replace" | "startswith" | "endswith" | "find" | "count",
            ) => Ok(Value::BuiltinMethod {
                receiver: Box::new(receiver),
                name: name.to_string(),
            }),
            (
                Value::List(_),
                "append" | "extend" | "pop" | "sort" | "reverse" | "clear" | "copy",
            ) => Ok(Value::BuiltinMethod {
                receiver: Box::new(receiver),
                name: name.to_string(),
            }),
            (
                Value::Dict(_),
                "keys" | "values" | "items" | "get" | "pop" | "update",
            ) => Ok(Value::BuiltinMethod {
                receiver: Box::new(receiver),
                name: name.to_string(),
            }),
            (
                Value::Set(_),
                "add" | "remove" | "discard" | "clear" | "copy" | "union" | "intersection"
                | "difference",
            ) => Ok(Value::BuiltinMethod {
                receiver: Box::new(receiver),
                name: name.to_string(),
            }),
            (Value::File(_), "read" | "readlines" | "readline" | "write" | "close" | "flush") => {
                Ok(Value::BuiltinMethod {
                    receiver: Box::new(receiver),
                    name: name.to_string(),
                })
            }
            (Value::File(f), "closed") => Ok(Value::Bool(f.borrow().closed)),
            (Value::File(f), "name") => Ok(Value::Str(f.borrow().path.clone())),
            (
                Value::Window(_),
                "clear" | "rect" | "circle" | "line" | "text" | "show" | "wait" | "close",
            ) => Ok(Value::BuiltinMethod {
                receiver: Box::new(receiver),
                name: name.to_string(),
            }),
            (Value::Window(w), "width") => Ok(Value::Int(w.borrow().width as i64)),
            (Value::Window(w), "height") => Ok(Value::Int(w.borrow().height as i64)),
            (Value::Window(w), "closed") => Ok(Value::Bool(w.borrow().closed)),
            (Value::Window(w), "title") => Ok(Value::Str(w.borrow().title.clone())),
            (Value::Range { start, .. }, "start") => Ok(Value::Int(*start)),
            (Value::Range { stop, .. }, "stop") => Ok(Value::Int(*stop)),
            (Value::Range { step, .. }, "step") => Ok(Value::Int(*step)),
            (Value::Instance(inst), attr) => {
                if let Some(val) = inst.attrs.borrow().get(attr).cloned() {
                    return Ok(val);
                }
                if let Some(val) = inst.class.lookup(attr) {
                    return Ok(match val {
                        Value::Function(func) => Value::BoundMethod {
                            self_val: Box::new(Value::Instance(inst.clone())),
                            func,
                        },
                        other => other,
                    });
                }
                if attr == "__class__" {
                    return Ok(Value::Class(inst.class.clone()));
                }
                Err(self.err(
                    line,
                    "AttributeError",
                    format!("'{}' object has no attribute '{attr}'", inst.class.name),
                ))
            }
            (Value::Super { start_class, self_val }, attr) => {
                if let Some(cls) = start_class {
                    if let Some(val) = cls.lookup(attr) {
                        return Ok(match val {
                            Value::Function(func) => Value::BoundMethod {
                                self_val: self_val.clone(),
                                func,
                            },
                            other => other,
                        });
                    }
                }
                Err(self.err(
                    line,
                    "AttributeError",
                    format!("'super' object has no attribute '{attr}'"),
                ))
            }
            (Value::Class(cls), attr) => {
                if let Some(val) = cls.lookup(attr) {
                    return Ok(val);
                }
                if attr == "__name__" {
                    return Ok(Value::Str(cls.name.clone()));
                }
                Err(self.err(
                    line,
                    "AttributeError",
                    format!("type object '{}' has no attribute '{attr}'", cls.name),
                ))
            }
            (Value::Module(m), attr) => {
                let mod_ref = m.borrow();
                let found = mod_ref.scope.borrow().get_local(attr);
                let mod_name = mod_ref.name.clone();
                drop(mod_ref);
                found.ok_or_else(|| {
                    self.err(
                        line,
                        "AttributeError",
                        format!("module '{mod_name}' has no attribute '{attr}'"),
                    )
                })
            }
            _ => Err(self.err(
                line,
                "AttributeError",
                format!("'{}' object has no attribute '{name}'", receiver.type_name()),
            )),
        }
    }

    fn eval_binop(&self, l: Value, op: BinOp, r: Value, line: usize) -> EvalResult<Value> {
        match op {
            BinOp::Add => match (l, r) {
                (Value::Str(a), Value::Str(b)) => Ok(Value::Str(a + &b)),
                (Value::List(a), Value::List(b)) => {
                    let mut out = a.borrow().clone();
                    out.extend(b.borrow().iter().cloned());
                    Ok(Value::List(Rc::new(RefCell::new(out))))
                }
                (Value::Tuple(a), Value::Tuple(b)) => {
                    let mut out = a;
                    out.extend(b);
                    Ok(Value::Tuple(out))
                }
                (a, b) => match (as_int_or_bool(&a), as_int_or_bool(&b)) {
                    (Some(x), Some(y)) => x
                        .checked_add(y)
                        .map(Value::Int)
                        .ok_or_else(|| self.err(line, "OverflowError", "integer overflow")),
                    _ => match (as_float(&a), as_float(&b)) {
                        (Some(x), Some(y)) => Ok(Value::Float(x + y)),
                        _ => Err(self.err(
                            line,
                            "TypeError",
                            format!("unsupported operand type(s) for +: '{}' and '{}'", a.type_name(), b.type_name()),
                        )),
                    },
                },
            },
            BinOp::Sub => match (&l, &r) {
                (Value::Set(a), Value::Set(b)) => {
                    let rhs = b.borrow();
                    let out: Vec<Value> = a
                        .borrow()
                        .iter()
                        .filter(|v| !rhs.iter().any(|x| values_equal(v, x)))
                        .cloned()
                        .collect();
                    Ok(Value::Set(Rc::new(RefCell::new(out))))
                }
                _ => match (as_int_or_bool(&l), as_int_or_bool(&r)) {
                    (Some(x), Some(y)) => x
                        .checked_sub(y)
                        .map(Value::Int)
                        .ok_or_else(|| self.err(line, "OverflowError", "integer overflow")),
                    _ => match (as_float(&l), as_float(&r)) {
                        (Some(x), Some(y)) => Ok(Value::Float(x - y)),
                        _ => Err(self.err(
                            line,
                            "TypeError",
                            format!("unsupported operand type(s) for -: '{}' and '{}'", l.type_name(), r.type_name()),
                        )),
                    },
                },
            },
            BinOp::BitOr => match (&l, &r) {
                (Value::Set(a), Value::Set(b)) => {
                    let mut out = a.borrow().clone();
                    for v in b.borrow().iter() {
                        set_add(&mut out, v.clone());
                    }
                    Ok(Value::Set(Rc::new(RefCell::new(out))))
                }
                _ => Err(self.err(
                    line,
                    "TypeError",
                    format!("unsupported operand type(s) for |: '{}' and '{}'", l.type_name(), r.type_name()),
                )),
            },
            BinOp::BitAnd => match (&l, &r) {
                (Value::Set(a), Value::Set(b)) => {
                    let rhs = b.borrow();
                    let out: Vec<Value> = a
                        .borrow()
                        .iter()
                        .filter(|v| rhs.iter().any(|x| values_equal(v, x)))
                        .cloned()
                        .collect();
                    Ok(Value::Set(Rc::new(RefCell::new(out))))
                }
                _ => Err(self.err(
                    line,
                    "TypeError",
                    format!("unsupported operand type(s) for &: '{}' and '{}'", l.type_name(), r.type_name()),
                )),
            },
            BinOp::Mul => match (&l, &r) {
                (Value::Str(s), n) | (n, Value::Str(s)) => {
                    if let Some(count) = as_int_or_bool(n) {
                        if count <= 0 {
                            Ok(Value::Str(String::new()))
                        } else {
                            let c = count as usize;
                            let total = s.len().saturating_mul(c);
                            if total > 16 * 1024 * 1024 {
                                return Err(self.err(line, "OverflowError", "repeated string too large"));
                            }
                            Ok(Value::Str(s.repeat(c)))
                        }
                    } else {
                        Err(self.err(line, "TypeError", format!("can't multiply sequence by non-int of type '{}'", n.type_name())))
                    }
                }
                (Value::List(xs), n) | (n, Value::List(xs)) => {
                    if let Some(count) = as_int_or_bool(n) {
                        let items = xs.borrow();
                        let mut out = Vec::new();
                        if count > 0 {
                            let c = count as usize;
                            if items.len().saturating_mul(c) > 1_000_000 {
                                return Err(self.err(line, "OverflowError", "repeated list too large"));
                            }
                            for _ in 0..c {
                                out.extend(items.iter().cloned());
                            }
                        }
                        Ok(Value::List(Rc::new(RefCell::new(out))))
                    } else {
                        Err(self.err(line, "TypeError", format!("can't multiply sequence by non-int of type '{}'", n.type_name())))
                    }
                }
                (Value::Tuple(xs), n) | (n, Value::Tuple(xs)) => {
                    if let Some(count) = as_int_or_bool(n) {
                        let mut out = Vec::new();
                        if count > 0 {
                            let c = count as usize;
                            if xs.len().saturating_mul(c) > 1_000_000 {
                                return Err(self.err(line, "OverflowError", "repeated tuple too large"));
                            }
                            for _ in 0..c {
                                out.extend(xs.iter().cloned());
                            }
                        }
                        Ok(Value::Tuple(out))
                    } else {
                        Err(self.err(line, "TypeError", format!("can't multiply sequence by non-int of type '{}'", n.type_name())))
                    }
                }
                _ => match (as_int_or_bool(&l), as_int_or_bool(&r)) {
                    (Some(x), Some(y)) => x
                        .checked_mul(y)
                        .map(Value::Int)
                        .ok_or_else(|| self.err(line, "OverflowError", "integer overflow")),
                    _ => match (as_float(&l), as_float(&r)) {
                        (Some(x), Some(y)) => Ok(Value::Float(x * y)),
                        _ => Err(self.err(
                            line,
                            "TypeError",
                            format!("unsupported operand type(s) for *: '{}' and '{}'", l.type_name(), r.type_name()),
                        )),
                    },
                },
            },
            BinOp::Div => match (as_float(&l), as_float(&r)) {
                (Some(x), Some(y)) => {
                    if y == 0.0 {
                        Err(self.err(line, "ZeroDivisionError", "division by zero"))
                    } else {
                        Ok(Value::Float(x / y))
                    }
                }
                _ => Err(self.err(
                    line,
                    "TypeError",
                    format!("unsupported operand type(s) for /: '{}' and '{}'", l.type_name(), r.type_name()),
                )),
            },
            BinOp::FloorDiv => match (as_int_or_bool(&l), as_int_or_bool(&r)) {
                (Some(x), Some(y)) => {
                    if y == 0 {
                        return Err(self.err(line, "ZeroDivisionError", "integer division or modulo by zero"));
                    }
                    py_divmod_int(x, y)
                        .map(|(q, _)| Value::Int(q))
                        .ok_or_else(|| self.err(line, "OverflowError", "integer overflow"))
                }
                _ => match (as_float(&l), as_float(&r)) {
                    (Some(x), Some(y)) => {
                        if y == 0.0 {
                            Err(self.err(line, "ZeroDivisionError", "float floor division by zero"))
                        } else {
                            Ok(Value::Float(maths::floor(x / y)))
                        }
                    }
                    _ => Err(self.err(
                        line,
                        "TypeError",
                        format!("unsupported operand type(s) for //: '{}' and '{}'", l.type_name(), r.type_name()),
                    )),
                },
            },
            BinOp::Mod => match (as_int_or_bool(&l), as_int_or_bool(&r)) {
                (Some(x), Some(y)) => {
                    if y == 0 {
                        return Err(self.err(line, "ZeroDivisionError", "integer division or modulo by zero"));
                    }
                    py_divmod_int(x, y)
                        .map(|(_, rem)| Value::Int(rem))
                        .ok_or_else(|| self.err(line, "OverflowError", "integer overflow"))
                }
                _ => match (as_float(&l), as_float(&r)) {
                    (Some(x), Some(y)) => {
                        if y == 0.0 {
                            Err(self.err(line, "ZeroDivisionError", "float modulo"))
                        } else {
                            Ok(Value::Float(x - maths::floor(x / y) * y))
                        }
                    }
                    _ => Err(self.err(
                        line,
                        "TypeError",
                        format!("unsupported operand type(s) for %: '{}' and '{}'", l.type_name(), r.type_name()),
                    )),
                },
            },
            BinOp::Pow => match (as_int_or_bool(&l), as_int_or_bool(&r)) {
                (Some(x), Some(y)) if y >= 0 => {
                    let mut base = x;
                    let mut exp = y as u64;
                    let mut acc: i64 = 1;
                    while exp > 0 {
                        if exp & 1 == 1 {
                            acc = acc
                                .checked_mul(base)
                                .ok_or_else(|| self.err(line, "OverflowError", "integer overflow"))?;
                        }
                        exp >>= 1;
                        if exp > 0 {
                            base = base
                                .checked_mul(base)
                                .ok_or_else(|| self.err(line, "OverflowError", "integer overflow"))?;
                        }
                    }
                    Ok(Value::Int(acc))
                }
                (Some(0), Some(y)) if y < 0 => {
                    Err(self.err(line, "ZeroDivisionError", "0.0 cannot be raised to a negative power"))
                }
                _ => match (as_float(&l), as_float(&r)) {
                    (Some(x), Some(y)) => {
                        if x == 0.0 && y < 0.0 {
                            Err(self.err(line, "ZeroDivisionError", "0.0 cannot be raised to a negative power"))
                        } else {
                            Ok(Value::Float(maths::pow(x, y)))
                        }
                    }
                    _ => Err(self.err(
                        line,
                        "TypeError",
                        format!("unsupported operand type(s) for **: '{}' and '{}'", l.type_name(), r.type_name()),
                    )),
                },
            },
        }
    }

    fn eval_cmp(&self, l: &Value, op: CmpOp, r: &Value, line: usize) -> EvalResult<bool> {
        match op {
            CmpOp::Eq => Ok(values_equal(l, r)),
            CmpOp::NotEq => Ok(!values_equal(l, r)),
            CmpOp::Is => Ok(values_identical(l, r)),
            CmpOp::IsNot => Ok(!values_identical(l, r)),
            CmpOp::In => self.contains(r, l, line),
            CmpOp::NotIn => Ok(!self.contains(r, l, line)?),
            CmpOp::Lt | CmpOp::LtEq | CmpOp::Gt | CmpOp::GtEq => {
                let ord = compare_values(l, r, &self.path, line)?;
                Ok(match (op, ord) {
                    (CmpOp::Lt, Some(core::cmp::Ordering::Less)) => true,
                    (CmpOp::LtEq, Some(core::cmp::Ordering::Less | core::cmp::Ordering::Equal)) => true,
                    (CmpOp::Gt, Some(core::cmp::Ordering::Greater)) => true,
                    (CmpOp::GtEq, Some(core::cmp::Ordering::Greater | core::cmp::Ordering::Equal)) => true,
                    _ => false,
                })
            }
        }
    }

    fn contains(&self, container: &Value, needle: &Value, line: usize) -> EvalResult<bool> {
        match container {
            Value::Str(haystack) => match needle {
                Value::Str(sub) => Ok(haystack.contains(sub.as_str())),
                other => Err(self.err(
                    line,
                    "TypeError",
                    format!("'in <string>' requires string as left operand, not {}", other.type_name()),
                )),
            },
            Value::List(xs) => Ok(xs.borrow().iter().any(|v| values_equal(v, needle))),
            Value::Tuple(xs) => Ok(xs.iter().any(|v| values_equal(v, needle))),
            Value::Dict(d) => {
                ensure_hashable(needle, &self.path, line)?;
                Ok(d.borrow().iter().any(|(k, _)| values_equal(k, needle)))
            }
            Value::Set(s) => {
                ensure_hashable(needle, &self.path, line)?;
                Ok(s.borrow().iter().any(|v| values_equal(v, needle)))
            }
            Value::Range { start, stop, step } => {
                let Some(n) = as_int_or_bool(needle) else { return Ok(false) };
                if *step > 0 {
                    Ok(n >= *start && n < *stop && (n - *start) % *step == 0)
                } else {
                    Ok(n <= *start && n > *stop && (*start - n) % (-*step) == 0)
                }
            }
            other => Err(self.err(
                line,
                "TypeError",
                format!("argument of type '{}' is not iterable", other.type_name()),
            )),
        }
    }

    fn resolve_index(&self, key: &Value, len: usize, line: usize) -> EvalResult<usize> {
        let Some(mut idx) = as_int_or_bool(key) else {
            return Err(self.err(
                line,
                "TypeError",
                format!("indices must be integers, not {}", key.type_name()),
            ));
        };
        if idx < 0 {
            idx += len as i64;
        }
        if idx < 0 || idx >= len as i64 {
            return Err(self.err(line, "IndexError", "index out of range"));
        }
        Ok(idx as usize)
    }

    fn get_item(&self, container: &Value, key: &Value, line: usize) -> EvalResult<Value> {
        match container {
            Value::Str(s) => {
                let chars: Vec<char> = s.chars().collect();
                let idx = self.resolve_index(key, chars.len(), line)?;
                Ok(Value::Str(chars[idx].to_string()))
            }
            Value::List(xs) => {
                let list = xs.borrow();
                let idx = self.resolve_index(key, list.len(), line)?;
                Ok(list[idx].clone())
            }
            Value::Tuple(xs) => {
                let idx = self.resolve_index(key, xs.len(), line)?;
                Ok(xs[idx].clone())
            }
            Value::Range { start, stop, step } => {
                let len = range_len(*start, *stop, *step);
                let idx = self.resolve_index(key, len, line)? as i64;
                Ok(Value::Int(start + idx * step))
            }
            Value::Dict(d) => {
                ensure_hashable(key, &self.path, line)?;
                d.borrow()
                    .iter()
                    .find(|(k, _)| values_equal(k, key))
                    .map(|(_, v)| v.clone())
                    .ok_or_else(|| self.err(line, "KeyError", value_repr(key)))
            }
            other => Err(self.err(
                line,
                "TypeError",
                format!("'{}' object is not subscriptable", other.type_name()),
            )),
        }
    }

    fn eval_slice(
        &self,
        container: &Value,
        start: Option<&Value>,
        stop: Option<&Value>,
        step: Option<&Value>,
        line: usize,
    ) -> EvalResult<Value> {
        let step_val = match step {
            None | Some(Value::None) => 1i64,
            Some(v) => as_int_or_bool(v).ok_or_else(|| {
                self.err(line, "TypeError", "slice indices must be integers or None")
            })?,
        };
        if step_val == 0 {
            return Err(self.err(line, "ValueError", "slice step cannot be zero"));
        }
        let opt_int = |v: Option<&Value>| -> EvalResult<Option<i64>> {
            match v {
                None | Some(Value::None) => Ok(None),
                Some(x) => as_int_or_bool(x)
                    .map(Some)
                    .ok_or_else(|| self.err(line, "TypeError", "slice indices must be integers or None")),
            }
        };
        let s = opt_int(start)?;
        let e = opt_int(stop)?;

        match container {
            Value::Str(text) => {
                let chars: Vec<char> = text.chars().collect();
                let indices = slice_indices(chars.len(), s, e, step_val);
                let out: String = indices.into_iter().map(|i| chars[i]).collect();
                Ok(Value::Str(out))
            }
            Value::List(xs) => {
                let list = xs.borrow();
                let indices = slice_indices(list.len(), s, e, step_val);
                let out: Vec<Value> = indices.into_iter().map(|i| list[i].clone()).collect();
                Ok(Value::List(Rc::new(RefCell::new(out))))
            }
            Value::Tuple(xs) => {
                let indices = slice_indices(xs.len(), s, e, step_val);
                let out: Vec<Value> = indices.into_iter().map(|i| xs[i].clone()).collect();
                Ok(Value::Tuple(out))
            }
            Value::Range { start: rs, stop: re, step: rstep } => {
                let len = range_len(*rs, *re, *rstep);
                let indices = slice_indices(len, s, e, step_val);
                let out: Vec<Value> = indices
                    .into_iter()
                    .map(|i| Value::Int(rs + i as i64 * rstep))
                    .collect();
                Ok(Value::List(Rc::new(RefCell::new(out))))
            }
            other => Err(self.err(
                line,
                "TypeError",
                format!("'{}' object is not subscriptable", other.type_name()),
            )),
        }
    }

    pub(crate) fn to_iter_vec(&self, val: &Value, host: &mut dyn Host, line: usize) -> EvalResult<Vec<Value>> {
        match val {
            Value::List(xs) => Ok(xs.borrow().clone()),
            Value::Tuple(xs) => Ok(xs.clone()),
            Value::Str(s) => Ok(s.chars().map(|c| Value::Str(c.to_string())).collect()),
            Value::Dict(d) => Ok(d.borrow().iter().map(|(k, _)| k.clone()).collect()),
            Value::Set(s) => Ok(s.borrow().clone()),
            Value::Range { start, stop, step } => Ok(range_values(*start, *stop, *step)),
            Value::File(f) => {
                let mut file = f.borrow_mut();
                if file.closed {
                    return Err(self.err(line, "ValueError", "I/O operation on closed file"));
                }
                if !file.is_readable() {
                    return Err(self.err(line, "IOError", "file not open for reading"));
                }
                let _ = host;
                let lines = read_lines_from(&mut file);
                Ok(lines.into_iter().map(Value::Str).collect())
            }
            other => Err(self.err(
                line,
                "TypeError",
                format!("'{}' object is not iterable", other.type_name()),
            )),
        }
    }

    pub(crate) fn call_value(
        &mut self,
        callee: Value,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<Value> {
        match callee {
            Value::Function(func) => self.call_function(&func, args, kwargs, host, line),
            Value::Builtin(b) => self.call_builtin(b, args, kwargs, host, line),
            Value::BuiltinMethod { receiver, name } => {
                self.call_method(*receiver, &name, args, kwargs, host, line)
            }
            Value::BoundMethod { self_val, func } => {
                let mut full = Vec::with_capacity(args.len() + 1);
                full.push(*self_val);
                full.extend(args);
                self.call_function(&func, full, kwargs, host, line)
            }
            Value::Class(cls) => self.call_class(cls, args, kwargs, host, line),
            Value::TypeObj(kind) => self.call_type(kind, args, kwargs, host, line),
            other => Err(self.err(
                line,
                "TypeError",
                format!("'{}' object is not callable", other.type_name()),
            )),
        }
    }

    fn call_class(
        &mut self,
        cls: Rc<ClassObj>,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<Value> {
        let inst = Rc::new(InstanceObj {
            class: cls.clone(),
            attrs: RefCell::new(BTreeMap::new()),
        });
        let inst_val = Value::Instance(inst);
        if let Some(init) = cls.lookup("__init__") {
            let mut full = Vec::with_capacity(args.len() + 1);
            full.push(inst_val.clone());
            full.extend(args);
            let ret = match init {
                Value::Function(func) => self.call_function(&func, full, kwargs, host, line)?,
                other => self.call_value(other, full, kwargs, host, line)?,
            };
            if !matches!(ret, Value::None) {
                return Err(self.err(
                    line,
                    "TypeError",
                    format!("__init__() should return None, not '{}'", ret.type_name()),
                ));
            }
        } else if !args.is_empty() || !kwargs.is_empty() {
            return Err(self.err(
                line,
                "TypeError",
                format!("{}() takes no arguments", cls.name),
            ));
        }
        Ok(inst_val)
    }

    fn call_type(
        &mut self,
        kind: TypeKind,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<Value> {
        let builtin = match kind {
            TypeKind::Int => BuiltinFn::Int,
            TypeKind::Float => BuiltinFn::Float,
            TypeKind::Str => BuiltinFn::Str,
            TypeKind::Bool => BuiltinFn::Bool,
            TypeKind::List => BuiltinFn::List,
            TypeKind::Tuple => BuiltinFn::Tuple,
            TypeKind::Dict => BuiltinFn::Dict,
            TypeKind::Set => BuiltinFn::Set,
            _ => {
                return Err(self.err(
                    line,
                    "TypeError",
                    format!("cannot create '{}' instances", kind.name()),
                ));
            }
        };
        self.call_builtin(builtin, args, kwargs, host, line)
    }

    fn call_function(
        &mut self,
        func: &Rc<Function>,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<Value> {
        if self.call_depth >= MAX_CALL_DEPTH {
            return Err(self.err(line, "RecursionError", "maximum recursion depth exceeded"));
        }
        if args.len() > func.params.len() {
            return Err(self.err(
                line,
                "TypeError",
                format!(
                    "{}() takes {} positional argument(s) but {} were given",
                    func.name,
                    func.params.len(),
                    args.len()
                ),
            ));
        }

        let scope = Scope::new(Some(func.closure.clone()));
        let mut bound: Vec<Option<Value>> = vec![None; func.params.len()];
        for (i, val) in args.into_iter().enumerate() {
            bound[i] = Some(val);
        }
        for (k, v) in kwargs {
            let Some(pos) = func.params.iter().position(|p| p == &k) else {
                return Err(self.err(
                    line,
                    "TypeError",
                    format!("{}() got an unexpected keyword argument '{k}'", func.name),
                ));
            };
            if bound[pos].is_some() {
                return Err(self.err(
                    line,
                    "TypeError",
                    format!("{}() got multiple values for argument '{k}'", func.name),
                ));
            }
            bound[pos] = Some(v);
        }
        for (i, slot) in bound.into_iter().enumerate() {
            let val = match slot.or_else(|| func.defaults[i].clone()) {
                Some(v) => v,
                None => {
                    return Err(self.err(
                        line,
                        "TypeError",
                        format!("{}() missing required argument: '{}'", func.name, func.params[i]),
                    ));
                }
            };
            scope.borrow_mut().set_local(&func.params[i], val);
        }

        let next_super = func
            .owner_class
            .as_ref()
            .and_then(Weak::upgrade)
            .and_then(|cls| {
                func.params
                    .first()
                    .and_then(|p| scope.borrow().get_local(p))
                    .map(|self_val| (cls, self_val))
            });

        self.call_depth += 1;
        let prev_globals = core::mem::replace(&mut self.globals, func.globals.clone());
        let prev_super = core::mem::replace(&mut self.current_super, next_super);
        let res = self.exec_block(&func.body, &scope, host);
        self.current_super = prev_super;
        self.globals = prev_globals;
        self.call_depth -= 1;
        match res {
            Ok(_) => Ok(Value::None),
            Err(Signal::Return(v)) => Ok(*v),
            Err(Signal::Break) => Err(self.err(line, "SyntaxError", "'break' outside loop")),
            Err(Signal::Continue) => Err(self.err(line, "SyntaxError", "'continue' not properly in loop")),
            Err(Signal::Error(e)) => Err(Signal::Error(e)),
        }
    }

    fn call_builtin(
        &mut self,
        b: BuiltinFn,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<Value> {
        match b {
            BuiltinFn::Print => {
                let mut sep = " ".to_string();
                let mut end = "\n".to_string();
                for (k, v) in kwargs {
                    match k.as_str() {
                        "sep" => match v {
                            Value::None => sep = " ".to_string(),
                            Value::Str(s) => sep = s,
                            other => return Err(self.err(line, "TypeError", format!("sep must be None or a string, not {}", other.type_name()))),
                        },
                        "end" => match v {
                            Value::None => end = "\n".to_string(),
                            Value::Str(s) => end = s,
                            other => return Err(self.err(line, "TypeError", format!("end must be None or a string, not {}", other.type_name()))),
                        },
                        _ => return Err(self.err(line, "TypeError", format!("'{k}' is an invalid keyword argument for print()"))),
                    }
                }
                let mut out = String::new();
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        out.push_str(&sep);
                    }
                    out.push_str(&self.value_to_str_eval(arg, host, line)?);
                }
                out.push_str(&end);
                host.write(&out);
                Ok(Value::None)
            }
            BuiltinFn::Len => {
                no_kwargs("len", &kwargs, &self.path, line)?;
                expect_arity("len", &args, 1, 1, &self.path, line)?;
                let len = match &args[0] {
                    Value::Str(s) => s.chars().count(),
                    Value::List(xs) => xs.borrow().len(),
                    Value::Tuple(xs) => xs.len(),
                    Value::Dict(d) => d.borrow().len(),
                    Value::Set(s) => s.borrow().len(),
                    Value::Range { start, stop, step } => range_len(*start, *stop, *step),
                    other => return Err(self.err(line, "TypeError", format!("object of type '{}' has no len()", other.type_name()))),
                };
                Ok(Value::Int(len as i64))
            }
            BuiltinFn::Range => {
                no_kwargs("range", &kwargs, &self.path, line)?;
                expect_arity("range", &args, 1, 3, &self.path, line)?;
                let need_int = |v: &Value| -> EvalResult<i64> {
                    as_int_or_bool(v).ok_or_else(|| {
                        self.err(line, "TypeError", format!("'{}' object cannot be interpreted as an integer", v.type_name()))
                    })
                };
                let (start, stop, step) = match args.len() {
                    1 => (0, need_int(&args[0])?, 1),
                    2 => (need_int(&args[0])?, need_int(&args[1])?, 1),
                    3 => (need_int(&args[0])?, need_int(&args[1])?, need_int(&args[2])?),
                    _ => unreachable!(),
                };
                if step == 0 {
                    return Err(self.err(line, "ValueError", "range() arg 3 must not be zero"));
                }
                Ok(Value::Range { start, stop, step })
            }
            BuiltinFn::Int => {
                no_kwargs("int", &kwargs, &self.path, line)?;
                expect_arity("int", &args, 0, 2, &self.path, line)?;
                if args.is_empty() {
                    return Ok(Value::Int(0));
                }
                if args.len() == 2 {
                    let s = match &args[0] {
                        Value::Str(s) => s.as_str(),
                        _ => return Err(self.err(line, "TypeError", "int() can't convert non-string with explicit base")),
                    };
                    let base = as_int_or_bool(&args[1]).ok_or_else(|| {
                        self.err(line, "TypeError", "base must be an integer")
                    })?;
                    return parse_py_int(s, base, &self.path, line).map(Value::Int);
                }
                match &args[0] {
                    Value::Int(i) => Ok(Value::Int(*i)),
                    Value::Bool(b) => Ok(Value::Int(*b as i64)),
                    Value::Float(f) => {
                        if !f.is_finite() {
                            Err(self.err(line, "OverflowError", "cannot convert float infinity or NaN to integer"))
                        } else {
                            Ok(Value::Int(*f as i64))
                        }
                    }
                    Value::Str(s) => parse_py_int(s, 10, &self.path, line).map(Value::Int),
                    other => Err(self.err(line, "TypeError", format!("int() argument must be a string or a number, not '{}'", other.type_name()))),
                }
            }
            BuiltinFn::Float => {
                no_kwargs("float", &kwargs, &self.path, line)?;
                expect_arity("float", &args, 0, 1, &self.path, line)?;
                if args.is_empty() {
                    return Ok(Value::Float(0.0));
                }
                match &args[0] {
                    Value::Float(f) => Ok(Value::Float(*f)),
                    Value::Int(i) => Ok(Value::Float(*i as f64)),
                    Value::Bool(b) => Ok(Value::Float(if *b { 1.0 } else { 0.0 })),
                    Value::Str(s) => {
                        let t = s.trim();
                        let lower = t.to_ascii_lowercase();
                        let val = match lower.as_str() {
                            "inf" | "+inf" | "infinity" | "+infinity" => Ok(f64::INFINITY),
                            "-inf" | "-infinity" => Ok(f64::NEG_INFINITY),
                            "nan" | "+nan" | "-nan" => Ok(f64::NAN),
                            _ => t.replace('_', "").parse::<f64>(),
                        };
                        val.map(Value::Float)
                            .map_err(|_| self.err(line, "ValueError", format!("could not convert string to float: '{}'", s)))
                    }
                    other => Err(self.err(line, "TypeError", format!("float() argument must be a string or a number, not '{}'", other.type_name()))),
                }
            }
            BuiltinFn::Str => {
                no_kwargs("str", &kwargs, &self.path, line)?;
                expect_arity("str", &args, 0, 1, &self.path, line)?;
                Ok(Value::Str(if args.is_empty() {
                    String::new()
                } else {
                    self.value_to_str_eval(&args[0], host, line)?
                }))
            }
            BuiltinFn::Repr => {
                no_kwargs("repr", &kwargs, &self.path, line)?;
                expect_arity("repr", &args, 1, 1, &self.path, line)?;
                Ok(Value::Str(self.value_repr_eval(&args[0], host, line)?))
            }
            BuiltinFn::Super => {
                no_kwargs("super", &kwargs, &self.path, line)?;
                match args.len() {
                    0 => {
                        let Some((owner_cls, self_val)) = self.current_super.clone() else {
                            return Err(self.err(line, "RuntimeError", "super(): no arguments"));
                        };
                        Ok(Value::Super {
                            start_class: owner_cls.base.clone(),
                            self_val: Box::new(self_val),
                        })
                    }
                    2 => {
                        let Value::Class(cls) = &args[0] else {
                            return Err(self.err(
                                line,
                                "TypeError",
                                format!("super() argument 1 must be type, not {}", args[0].type_name()),
                            ));
                        };
                        Ok(Value::Super {
                            start_class: cls.base.clone(),
                            self_val: Box::new(args[1].clone()),
                        })
                    }
                    _ => Err(self.err(
                        line,
                        "TypeError",
                        format!("super() expected 0 or 2 arguments, got {}", args.len()),
                    )),
                }
            }
            BuiltinFn::Map => {
                no_kwargs("map", &kwargs, &self.path, line)?;
                if args.len() < 2 {
                    return Err(self.err(line, "TypeError", "map() must have at least two arguments."));
                }
                let func = args[0].clone();
                let mut iters = Vec::with_capacity(args.len() - 1);
                let mut min_len = usize::MAX;
                for arg in &args[1..] {
                    let v = self.to_iter_vec(arg, host, line)?;
                    min_len = min_len.min(v.len());
                    iters.push(v);
                }
                let mut out = Vec::with_capacity(min_len);
                for i in 0..min_len {
                    let call_args: Vec<Value> = iters.iter().map(|it| it[i].clone()).collect();
                    out.push(self.call_value(func.clone(), call_args, Vec::new(), host, line)?);
                }
                Ok(Value::List(Rc::new(RefCell::new(out))))
            }
            BuiltinFn::Filter => {
                no_kwargs("filter", &kwargs, &self.path, line)?;
                expect_arity("filter", &args, 2, 2, &self.path, line)?;
                let func = args[0].clone();
                let items = self.to_iter_vec(&args[1], host, line)?;
                let mut out = Vec::new();
                if matches!(func, Value::None) {
                    for item in items {
                        if item.truthy() {
                            out.push(item);
                        }
                    }
                } else {
                    for item in items {
                        let keep = self.call_value(func.clone(), vec![item.clone()], Vec::new(), host, line)?;
                        if keep.truthy() {
                            out.push(item);
                        }
                    }
                }
                Ok(Value::List(Rc::new(RefCell::new(out))))
            }
            BuiltinFn::Any => {
                no_kwargs("any", &kwargs, &self.path, line)?;
                expect_arity("any", &args, 1, 1, &self.path, line)?;
                let items = self.to_iter_vec(&args[0], host, line)?;
                Ok(Value::Bool(items.iter().any(Value::truthy)))
            }
            BuiltinFn::All => {
                no_kwargs("all", &kwargs, &self.path, line)?;
                expect_arity("all", &args, 1, 1, &self.path, line)?;
                let items = self.to_iter_vec(&args[0], host, line)?;
                Ok(Value::Bool(items.iter().all(Value::truthy)))
            }
            BuiltinFn::Chr => {
                no_kwargs("chr", &kwargs, &self.path, line)?;
                expect_arity("chr", &args, 1, 1, &self.path, line)?;
                let n = as_int_or_bool(&args[0]).ok_or_else(|| {
                    self.err(line, "TypeError", format!("'{}' object cannot be interpreted as an integer", args[0].type_name()))
                })?;
                if !(0..=0x10_FFFF).contains(&n) {
                    return Err(self.err(line, "ValueError", "chr() arg not in range(0x110000)"));
                }
                let ch = char::from_u32(n as u32)
                    .ok_or_else(|| self.err(line, "ValueError", "chr() arg is a surrogate code point"))?;
                Ok(Value::Str(ch.to_string()))
            }
            BuiltinFn::Ord => {
                no_kwargs("ord", &kwargs, &self.path, line)?;
                expect_arity("ord", &args, 1, 1, &self.path, line)?;
                let Value::Str(s) = &args[0] else {
                    return Err(self.err(line, "TypeError", format!("ord() expected string of length 1, but {} found", args[0].type_name())));
                };
                let count = s.chars().count();
                if count != 1 {
                    return Err(self.err(line, "TypeError", format!("ord() expected a character, but string of length {count} found")));
                }
                Ok(Value::Int(s.chars().next().unwrap() as u32 as i64))
            }
            BuiltinFn::Hex | BuiltinFn::Bin | BuiltinFn::Oct => {
                let (name, prefix, fmt_fn): (&str, &str, fn(u64) -> String) = match b {
                    BuiltinFn::Hex => ("hex", "0x", |n| format!("{n:x}")),
                    BuiltinFn::Bin => ("bin", "0b", |n| format!("{n:b}")),
                    _ => ("oct", "0o", |n| format!("{n:o}")),
                };
                no_kwargs(name, &kwargs, &self.path, line)?;
                expect_arity(name, &args, 1, 1, &self.path, line)?;
                let n = as_int_or_bool(&args[0]).ok_or_else(|| {
                    self.err(line, "TypeError", format!("'{}' object cannot be interpreted as an integer", args[0].type_name()))
                })?;
                let digits = fmt_fn(n.unsigned_abs());
                let out = if n < 0 {
                    format!("-{prefix}{digits}")
                } else {
                    format!("{prefix}{digits}")
                };
                Ok(Value::Str(out))
            }
            BuiltinFn::DivMod => {
                no_kwargs("divmod", &kwargs, &self.path, line)?;
                expect_arity("divmod", &args, 2, 2, &self.path, line)?;
                match (as_int_or_bool(&args[0]), as_int_or_bool(&args[1])) {
                    (Some(x), Some(y)) => {
                        if y == 0 {
                            return Err(self.err(line, "ZeroDivisionError", "integer division or modulo by zero"));
                        }
                        let (q, r) = py_divmod_int(x, y)
                            .ok_or_else(|| self.err(line, "OverflowError", "integer overflow"))?;
                        Ok(Value::Tuple(vec![Value::Int(q), Value::Int(r)]))
                    }
                    _ => match (as_float(&args[0]), as_float(&args[1])) {
                        (Some(x), Some(y)) => {
                            if y == 0.0 {
                                return Err(self.err(line, "ZeroDivisionError", "float divmod()"));
                            }
                            let q = maths::floor(x / y);
                            let r = x - q * y;
                            Ok(Value::Tuple(vec![Value::Float(q), Value::Float(r)]))
                        }
                        _ => Err(self.err(
                            line,
                            "TypeError",
                            format!("unsupported operand type(s) for divmod(): '{}' and '{}'", args[0].type_name(), args[1].type_name()),
                        )),
                    },
                }
            }
            BuiltinFn::Pow => {
                let mut base_kw: Option<Value> = None;
                let mut exp_kw: Option<Value> = None;
                let mut mod_kw: Option<Value> = None;
                for (k, v) in kwargs {
                    match k.as_str() {
                        "base" => base_kw = Some(v),
                        "exp" => exp_kw = Some(v),
                        "mod" => mod_kw = Some(v),
                        _ => return Err(self.err(line, "TypeError", format!("'{k}' is an invalid keyword argument for pow()"))),
                    }
                }
                if args.len() > 3 {
                    return Err(self.err(line, "TypeError", format!("pow() expected at most 3 arguments, got {}", args.len())));
                }
                let base = match (args.first(), base_kw) {
                    (Some(_), Some(_)) => return Err(self.err(line, "TypeError", "pow() got multiple values for argument 'base'")),
                    (Some(v), None) => v.clone(),
                    (None, Some(v)) => v,
                    (None, None) => return Err(self.err(line, "TypeError", "pow() missing required argument 'base'")),
                };
                let exp = match (args.get(1), exp_kw) {
                    (Some(_), Some(_)) => return Err(self.err(line, "TypeError", "pow() got multiple values for argument 'exp'")),
                    (Some(v), None) => v.clone(),
                    (None, Some(v)) => v,
                    (None, None) => return Err(self.err(line, "TypeError", "pow() missing required argument 'exp'")),
                };
                let mod_val = match (args.get(2), mod_kw) {
                    (Some(_), Some(_)) => return Err(self.err(line, "TypeError", "pow() got multiple values for argument 'mod'")),
                    (Some(v), None) => v.clone(),
                    (None, Some(v)) => v,
                    (None, None) => Value::None,
                };
                if matches!(mod_val, Value::None) {
                    self.eval_binop(base, BinOp::Pow, exp, line)
                } else {
                    let (Some(b), Some(e), Some(m)) = (as_int_or_bool(&base), as_int_or_bool(&exp), as_int_or_bool(&mod_val)) else {
                        return Err(self.err(line, "TypeError", "pow() 3rd argument not allowed unless all arguments are integers"));
                    };
                    py_pow_mod(b, e, m)
                        .map(Value::Int)
                        .map_err(|msg| self.err(line, "ValueError", msg))
                }
            }
            BuiltinFn::Bool => {
                no_kwargs("bool", &kwargs, &self.path, line)?;
                expect_arity("bool", &args, 0, 1, &self.path, line)?;
                Ok(Value::Bool(args.first().is_some_and(Value::truthy)))
            }
            BuiltinFn::List => {
                no_kwargs("list", &kwargs, &self.path, line)?;
                expect_arity("list", &args, 0, 1, &self.path, line)?;
                let items = if args.is_empty() {
                    Vec::new()
                } else {
                    self.to_iter_vec(&args[0], host, line)?
                };
                Ok(Value::List(Rc::new(RefCell::new(items))))
            }
            BuiltinFn::Tuple => {
                no_kwargs("tuple", &kwargs, &self.path, line)?;
                expect_arity("tuple", &args, 0, 1, &self.path, line)?;
                let items = if args.is_empty() {
                    Vec::new()
                } else {
                    self.to_iter_vec(&args[0], host, line)?
                };
                Ok(Value::Tuple(items))
            }
            BuiltinFn::Dict => {
                expect_arity("dict", &args, 0, 1, &self.path, line)?;
                let mut map: Vec<(Value, Value)> = Vec::new();
                if let Some(arg) = args.first() {
                    self.dict_update_from(&mut map, arg, host, line)?;
                }
                for (k, v) in kwargs {
                    dict_set(&mut map, Value::Str(k), v);
                }
                Ok(Value::Dict(Rc::new(RefCell::new(map))))
            }
            BuiltinFn::Set => {
                no_kwargs("set", &kwargs, &self.path, line)?;
                expect_arity("set", &args, 0, 1, &self.path, line)?;
                let mut out: Vec<Value> = Vec::new();
                if let Some(arg) = args.first() {
                    let items = self.to_iter_vec(arg, host, line)?;
                    for item in items {
                        ensure_hashable(&item, &self.path, line)?;
                        set_add(&mut out, item);
                    }
                }
                Ok(Value::Set(Rc::new(RefCell::new(out))))
            }
            BuiltinFn::Abs => {
                no_kwargs("abs", &kwargs, &self.path, line)?;
                expect_arity("abs", &args, 1, 1, &self.path, line)?;
                match &args[0] {
                    Value::Bool(b) => Ok(Value::Int(*b as i64)),
                    Value::Int(i) => i
                        .checked_abs()
                        .map(Value::Int)
                        .ok_or_else(|| self.err(line, "OverflowError", "integer overflow")),
                    Value::Float(f) => Ok(Value::Float(f64::from_bits(f.to_bits() & !(1 << 63)))),
                    other => Err(self.err(line, "TypeError", format!("bad operand type for abs(): '{}'", other.type_name()))),
                }
            }
            BuiltinFn::Min | BuiltinFn::Max => {
                let is_max = matches!(b, BuiltinFn::Max);
                let name = if is_max { "max" } else { "min" };
                let mut key_fn: Option<Value> = None;
                let mut default_val: Option<Value> = None;
                for (k, v) in kwargs {
                    match k.as_str() {
                        "key" => if !matches!(v, Value::None) { key_fn = Some(v); },
                        "default" => default_val = Some(v),
                        _ => return Err(self.err(line, "TypeError", format!("'{k}' is an invalid keyword argument for {name}()"))),
                    }
                }
                let items = if args.is_empty() {
                    return Err(self.err(line, "TypeError", format!("{name} expected at least 1 argument, got 0")));
                } else if args.len() == 1 {
                    self.to_iter_vec(&args[0], host, line)?
                } else {
                    if default_val.is_some() {
                        return Err(self.err(line, "TypeError", format!("Cannot specify a default for {name}() with multiple positional arguments")));
                    }
                    args
                };
                if items.is_empty() {
                    return default_val.ok_or_else(|| self.err(line, "ValueError", format!("{name}() arg is an empty sequence")));
                }
                let mut best = items[0].clone();
                let mut best_key = match &key_fn {
                    Some(f) => self.call_value(f.clone(), vec![best.clone()], Vec::new(), host, line)?,
                    None => best.clone(),
                };
                for item in items.into_iter().skip(1) {
                    let cur_key = match &key_fn {
                        Some(f) => self.call_value(f.clone(), vec![item.clone()], Vec::new(), host, line)?,
                        None => item.clone(),
                    };
                    let ord = compare_values(&cur_key, &best_key, &self.path, line)?;
                    let better = if is_max {
                        ord == Some(core::cmp::Ordering::Greater)
                    } else {
                        ord == Some(core::cmp::Ordering::Less)
                    };
                    if better {
                        best = item;
                        best_key = cur_key;
                    }
                }
                Ok(best)
            }
            BuiltinFn::Sum => {
                no_kwargs("sum", &kwargs, &self.path, line)?;
                expect_arity("sum", &args, 1, 2, &self.path, line)?;
                let mut acc = args.get(1).cloned().unwrap_or(Value::Int(0));
                if matches!(acc, Value::Str(_)) {
                    return Err(self.err(line, "TypeError", "sum() can't sum strings"));
                }
                let items = self.to_iter_vec(&args[0], host, line)?;
                for item in items {
                    acc = self.eval_binop(acc, BinOp::Add, item, line)?;
                }
                Ok(acc)
            }
            BuiltinFn::Sorted => {
                let mut reverse = false;
                let mut key_fn: Option<Value> = None;
                for (k, v) in kwargs {
                    match k.as_str() {
                        "reverse" => reverse = v.truthy(),
                        "key" => if !matches!(v, Value::None) { key_fn = Some(v); },
                        _ => return Err(self.err(line, "TypeError", format!("'{k}' is an invalid keyword argument for sorted()"))),
                    }
                }
                expect_arity("sorted", &args, 1, 1, &self.path, line)?;
                let mut items = self.to_iter_vec(&args[0], host, line)?;
                self.sort_values(&mut items, key_fn, reverse, host, line)?;
                Ok(Value::List(Rc::new(RefCell::new(items))))
            }
            BuiltinFn::Enumerate => {
                let mut start = 0i64;
                for (k, v) in kwargs {
                    if k == "start" {
                        start = as_int_or_bool(&v).ok_or_else(|| {
                            self.err(line, "TypeError", "enumerate() start must be an integer")
                        })?;
                    } else {
                        return Err(self.err(line, "TypeError", format!("'{k}' is an invalid keyword argument for enumerate()")));
                    }
                }
                expect_arity("enumerate", &args, 1, 2, &self.path, line)?;
                if args.len() == 2 {
                    start = as_int_or_bool(&args[1]).ok_or_else(|| {
                        self.err(line, "TypeError", "enumerate() start must be an integer")
                    })?;
                }
                let items = self.to_iter_vec(&args[0], host, line)?;
                let out = items
                    .into_iter()
                    .enumerate()
                    .map(|(i, v)| Value::Tuple(vec![Value::Int(start + i as i64), v]))
                    .collect();
                Ok(Value::List(Rc::new(RefCell::new(out))))
            }
            BuiltinFn::Zip => {
                no_kwargs("zip", &kwargs, &self.path, line)?;
                if args.is_empty() {
                    return Ok(Value::List(Rc::new(RefCell::new(Vec::new()))));
                }
                let mut iters = Vec::with_capacity(args.len());
                let mut min_len = usize::MAX;
                for arg in &args {
                    let v = self.to_iter_vec(arg, host, line)?;
                    min_len = min_len.min(v.len());
                    iters.push(v);
                }
                let mut out = Vec::with_capacity(min_len);
                for i in 0..min_len {
                    let row: Vec<Value> = iters.iter().map(|it| it[i].clone()).collect();
                    out.push(Value::Tuple(row));
                }
                Ok(Value::List(Rc::new(RefCell::new(out))))
            }
            BuiltinFn::Reversed => {
                no_kwargs("reversed", &kwargs, &self.path, line)?;
                expect_arity("reversed", &args, 1, 1, &self.path, line)?;
                let mut items = self.to_iter_vec(&args[0], host, line)?;
                items.reverse();
                Ok(Value::List(Rc::new(RefCell::new(items))))
            }
            BuiltinFn::Round => {
                no_kwargs("round", &kwargs, &self.path, line)?;
                expect_arity("round", &args, 1, 2, &self.path, line)?;
                let ndigits = match args.get(1) {
                    None | Some(Value::None) => None,
                    Some(v) => Some(as_int_or_bool(v).ok_or_else(|| {
                        self.err(line, "TypeError", "ndigits must be an integer or None")
                    })?),
                };
                match ndigits {
                    None => match &args[0] {
                        Value::Int(i) => Ok(Value::Int(*i)),
                        Value::Bool(b) => Ok(Value::Int(*b as i64)),
                        Value::Float(f) => {
                            if !f.is_finite() {
                                return Err(self.err(line, "OverflowError", "cannot convert float infinity or NaN to integer"));
                            }
                            Ok(Value::Int(round_half_even(*f) as i64))
                        }
                        other => Err(self.err(line, "TypeError", format!("type {} doesn't define __round__", other.type_name()))),
                    },
                    Some(n) => match &args[0] {
                        Value::Int(_) | Value::Bool(_) => {
                            let v = as_int_or_bool(&args[0]).unwrap();
                            if n >= 0 {
                                Ok(Value::Int(v))
                            } else {
                                let factor = maths::pow(10.0, (-n) as f64);
                                Ok(Value::Int((round_half_even(v as f64 / factor) * factor) as i64))
                            }
                        }
                        Value::Float(f) => {
                            if !f.is_finite() {
                                return Ok(Value::Float(*f));
                            }
                            let factor = maths::pow(10.0, n as f64);
                            Ok(Value::Float(round_half_even(*f * factor) / factor))
                        }
                        other => Err(self.err(line, "TypeError", format!("type {} doesn't define __round__", other.type_name()))),
                    },
                }
            }
            BuiltinFn::Type => {
                no_kwargs("type", &kwargs, &self.path, line)?;
                expect_arity("type", &args, 1, 1, &self.path, line)?;
                match &args[0] {
                    Value::Instance(inst) => Ok(Value::Class(inst.class.clone())),
                    Value::Class(_) => Ok(Value::TypeObj(TypeKind::Type)),
                    other => Ok(Value::TypeObj(other.type_kind())),
                }
            }
            BuiltinFn::IsInstance => {
                no_kwargs("isinstance", &kwargs, &self.path, line)?;
                expect_arity("isinstance", &args, 2, 2, &self.path, line)?;
                Ok(Value::Bool(is_instance(&args[0], &args[1], &self.path, line)?))
            }
            BuiltinFn::Input => {
                no_kwargs("input", &kwargs, &self.path, line)?;
                expect_arity("input", &args, 0, 1, &self.path, line)?;
                let prompt = match args.first() {
                    Some(v) => self.value_to_str_eval(v, host, line)?,
                    None => String::new(),
                };
                host.read_line(&prompt)
                    .map(Value::Str)
                    .ok_or_else(|| self.err(line, "EOFError", "EOF when reading a line"))
            }
            BuiltinFn::Open => {
                let mut mode_str = "r".to_string();
                for (k, v) in kwargs {
                    if k == "mode" {
                        if let Value::Str(s) = v {
                            mode_str = s;
                        } else {
                            return Err(self.err(line, "TypeError", "open() mode must be str"));
                        }
                    } else {
                        return Err(self.err(line, "TypeError", format!("'{k}' is an invalid keyword argument for open()")));
                    }
                }
                expect_arity("open", &args, 1, 2, &self.path, line)?;
                let file_path = match &args[0] {
                    Value::Str(s) => s.clone(),
                    other => return Err(self.err(line, "TypeError", format!("expected str for file path, not {}", other.type_name()))),
                };
                if let Some(m) = args.get(1) {
                    match m {
                        Value::Str(s) => mode_str = s.clone(),
                        other => return Err(self.err(line, "TypeError", format!("open() mode must be str, not {}", other.type_name()))),
                    }
                }
                let mode = match mode_str.as_str() {
                    "r" | "rt" => FileMode::Read,
                    "w" | "wt" => FileMode::Write,
                    "a" | "at" => FileMode::Append,
                    _ => return Err(self.err(line, "ValueError", format!("invalid mode: '{mode_str}'"))),
                };
                let (buf, dirty) = match mode {
                    FileMode::Read => {
                        let bytes = host
                            .read_file(&file_path)
                            .map_err(|e| self.err(line, "FileNotFoundError", format!("{file_path}: {e}")))?;
                        (String::from_utf8_lossy(&bytes).into_owned(), false)
                    }
                    FileMode::Write => (String::new(), true),
                    FileMode::Append => {
                        let initial = host
                            .read_file(&file_path)
                            .map(|b| String::from_utf8_lossy(&b).into_owned())
                            .unwrap_or_default();
                        (initial, false)
                    }
                };
                let cursor = if mode == FileMode::Append { buf.len() } else { 0 };
                Ok(Value::File(Rc::new(RefCell::new(FileObj {
                    path: file_path,
                    mode,
                    buf,
                    cursor,
                    closed: false,
                    dirty,
                }))))
            }
            BuiltinFn::Stdlib(f) => stdlib::call_stdlib(self, f, args, kwargs, host, line),
            BuiltinFn::Exc(kind) => {
                no_kwargs(kind, &kwargs, &self.path, line)?;
                let msg = if args.is_empty() {
                    String::new()
                } else {
                    let mut parts = Vec::with_capacity(args.len());
                    for a in &args {
                        parts.push(self.value_to_str_eval(a, host, line)?);
                    }
                    parts.join(", ")
                };
                Ok(Value::Exception { kind: kind.to_string(), msg })
            }
        }
    }

    fn call_method(
        &mut self,
        receiver: Value,
        name: &str,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<Value> {
        match receiver {
            Value::Str(s) => self.call_str_method(&s, name, args, kwargs, line),
            Value::List(xs) => self.call_list_method(&xs, name, args, kwargs, host, line),
            Value::Dict(d) => self.call_dict_method(&d, name, args, kwargs, host, line),
            Value::Set(s) => self.call_set_method(&s, name, args, kwargs, host, line),
            Value::File(f) => self.call_file_method(&f, name, args, kwargs, host, line),
            Value::Window(w) => stdlib::call_window_method(self, &w, name, args, kwargs, host, line),
            other => Err(self.err(line, "AttributeError", format!("'{}' object has no attribute '{name}'", other.type_name()))),
        }
    }

    fn call_str_method(
        &self,
        s: &str,
        name: &str,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        line: usize,
    ) -> EvalResult<Value> {
        no_kwargs(name, &kwargs, &self.path, line)?;
        let need_str = |v: &Value| -> EvalResult<String> {
            match v {
                Value::Str(x) => Ok(x.clone()),
                other => Err(self.err(line, "TypeError", format!("{name}() argument must be str, not {}", other.type_name()))),
            }
        };
        match name {
            "strip" | "lstrip" | "rstrip" => {
                expect_arity(name, &args, 0, 1, &self.path, line)?;
                let out = match args.first() {
                    None | Some(Value::None) => match name {
                        "strip" => s.trim(),
                        "lstrip" => s.trim_start(),
                        _ => s.trim_end(),
                    },
                    Some(v) => {
                        let chars: Vec<char> = need_str(v)?.chars().collect();
                        let pred = |c: char| chars.contains(&c);
                        match name {
                            "strip" => s.trim_matches(pred),
                            "lstrip" => s.trim_start_matches(pred),
                            _ => s.trim_end_matches(pred),
                        }
                    }
                };
                Ok(Value::Str(out.to_string()))
            }
            "split" => {
                expect_arity("split", &args, 0, 2, &self.path, line)?;
                let sep = match args.first() {
                    None | Some(Value::None) => None,
                    Some(v) => Some(need_str(v)?),
                };
                let maxsplit = match args.get(1) {
                    None => -1i64,
                    Some(v) => as_int_or_bool(v).ok_or_else(|| {
                        self.err(line, "TypeError", "maxsplit must be an integer")
                    })?,
                };
                let parts: Vec<Value> = match sep {
                    None => {
                        if maxsplit < 0 {
                            s.split_whitespace().map(|p| Value::Str(p.to_string())).collect()
                        } else {
                            split_whitespace_max(s, maxsplit as usize)
                                .into_iter()
                                .map(Value::Str)
                                .collect()
                        }
                    }
                    Some(sep_str) if sep_str.is_empty() => return Err(self.err(line, "ValueError", "empty separator")),
                    Some(sep_str) => {
                        if maxsplit < 0 {
                            s.split(sep_str.as_str()).map(|p| Value::Str(p.to_string())).collect()
                        } else {
                            s.splitn(maxsplit as usize + 1, sep_str.as_str())
                                .map(|p| Value::Str(p.to_string()))
                                .collect()
                        }
                    }
                };
                Ok(Value::List(Rc::new(RefCell::new(parts))))
            }
            "splitlines" => {
                expect_arity("splitlines", &args, 0, 1, &self.path, line)?;
                let keepends = args.first().is_some_and(Value::truthy);
                let out = split_lines(s, keepends).into_iter().map(Value::Str).collect();
                Ok(Value::List(Rc::new(RefCell::new(out))))
            }
            "join" => {
                expect_arity("join", &args, 1, 1, &self.path, line)?;
                let mut parts = Vec::new();
                let raw = match &args[0] {
                    Value::List(xs) => xs.borrow().clone(),
                    Value::Tuple(xs) => xs.clone(),
                    Value::Str(t) => t.chars().map(|c| Value::Str(c.to_string())).collect(),
                    Value::Dict(d) => d.borrow().iter().map(|(k, _)| k.clone()).collect(),
                    Value::Set(s) => s.borrow().clone(),
                    Value::Range { start, stop, step } => range_values(*start, *stop, *step),
                    other => return Err(self.err(line, "TypeError", format!("can only join an iterable, not {}", other.type_name()))),
                };
                for (i, item) in raw.iter().enumerate() {
                    match item {
                        Value::Str(text) => parts.push(text.as_str()),
                        other => return Err(self.err(line, "TypeError", format!("sequence item {i}: expected str instance, {} found", other.type_name()))),
                    }
                }
                Ok(Value::Str(parts.join(s)))
            }
            "upper" => {
                expect_arity("upper", &args, 0, 0, &self.path, line)?;
                Ok(Value::Str(s.to_uppercase()))
            }
            "lower" => {
                expect_arity("lower", &args, 0, 0, &self.path, line)?;
                Ok(Value::Str(s.to_lowercase()))
            }
            "replace" => {
                expect_arity("replace", &args, 2, 3, &self.path, line)?;
                let old = need_str(&args[0])?;
                let new = need_str(&args[1])?;
                let count = match args.get(2) {
                    None => -1i64,
                    Some(v) => as_int_or_bool(v).ok_or_else(|| {
                        self.err(line, "TypeError", "count must be an integer")
                    })?,
                };
                let replaced = if count == 0 {
                    s.to_string()
                } else if count < 0 {
                    s.replace(old.as_str(), new.as_str())
                } else {
                    if old.is_empty() {
                        let mut out = String::new();
                        let mut left = count as usize;
                        for ch in s.chars() {
                            if left > 0 {
                                out.push_str(new.as_str());
                                left -= 1;
                            }
                            out.push(ch);
                        }
                        if left > 0 {
                            out.push_str(new.as_str());
                        }
                        out
                    } else {
                        s.replacen(old.as_str(), new.as_str(), count as usize)
                    }
                };
                Ok(Value::Str(replaced))
            }
            "startswith" | "endswith" => {
                expect_arity(name, &args, 1, 1, &self.path, line)?;
                let check_one = |pat: &str| {
                    if name == "startswith" {
                        s.starts_with(pat)
                    } else {
                        s.ends_with(pat)
                    }
                };
                let matched = match &args[0] {
                    Value::Str(pat) => check_one(pat),
                    Value::Tuple(pats) => {
                        let mut found = false;
                        for p in pats {
                            if check_one(&need_str(p)?) {
                                found = true;
                                break;
                            }
                        }
                        found
                    }
                    other => return Err(self.err(line, "TypeError", format!("{name} first arg must be str or a tuple of str, not {}", other.type_name()))),
                };
                Ok(Value::Bool(matched))
            }
            "find" => {
                expect_arity("find", &args, 1, 3, &self.path, line)?;
                let sub = need_str(&args[0])?;
                let chars: Vec<char> = s.chars().collect();
                let (lo, hi) = str_bounds(chars.len(), args.get(1), args.get(2), &self.path, line)?;
                let slice: String = chars[lo..hi].iter().collect();
                let found = slice.find(sub.as_str()).map(|byte_idx| {
                    (lo + slice[..byte_idx].chars().count()) as i64
                });
                Ok(Value::Int(found.unwrap_or(-1)))
            }
            "count" => {
                expect_arity("count", &args, 1, 3, &self.path, line)?;
                let sub = need_str(&args[0])?;
                let chars: Vec<char> = s.chars().collect();
                let (lo, hi) = str_bounds(chars.len(), args.get(1), args.get(2), &self.path, line)?;
                let slice: String = chars[lo..hi].iter().collect();
                let cnt = if sub.is_empty() {
                    hi - lo + 1
                } else {
                    slice.matches(sub.as_str()).count()
                };
                Ok(Value::Int(cnt as i64))
            }
            _ => Err(self.err(line, "AttributeError", format!("'str' object has no attribute '{name}'"))),
        }
    }

    fn call_list_method(
        &mut self,
        xs: &Rc<RefCell<Vec<Value>>>,
        name: &str,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<Value> {
        match name {
            "append" => {
                no_kwargs(name, &kwargs, &self.path, line)?;
                expect_arity(name, &args, 1, 1, &self.path, line)?;
                xs.borrow_mut().push(args[0].clone());
                Ok(Value::None)
            }
            "extend" => {
                no_kwargs(name, &kwargs, &self.path, line)?;
                expect_arity(name, &args, 1, 1, &self.path, line)?;
                let extra = self.to_iter_vec(&args[0], host, line)?;
                xs.borrow_mut().extend(extra);
                Ok(Value::None)
            }
            "pop" => {
                no_kwargs(name, &kwargs, &self.path, line)?;
                expect_arity(name, &args, 0, 1, &self.path, line)?;
                let len = xs.borrow().len();
                if len == 0 {
                    return Err(self.err(line, "IndexError", "pop from empty list"));
                }
                let idx = match args.first() {
                    None => len - 1,
                    Some(k) => self.resolve_index(k, len, line)?,
                };
                Ok(xs.borrow_mut().remove(idx))
            }
            "sort" => {
                let mut reverse = false;
                let mut key_fn: Option<Value> = None;
                for (k, v) in kwargs {
                    match k.as_str() {
                        "reverse" => reverse = v.truthy(),
                        "key" => if !matches!(v, Value::None) { key_fn = Some(v); },
                        _ => return Err(self.err(line, "TypeError", format!("'{k}' is an invalid keyword argument for sort()"))),
                    }
                }
                expect_arity("sort", &args, 0, 0, &self.path, line)?;
                // Snapshot outside RefCell borrow in case key_fn accesses the list.
                let mut copy = xs.borrow().clone();
                self.sort_values(&mut copy, key_fn, reverse, host, line)?;
                *xs.borrow_mut() = copy;
                Ok(Value::None)
            }
            "reverse" => {
                no_kwargs(name, &kwargs, &self.path, line)?;
                expect_arity(name, &args, 0, 0, &self.path, line)?;
                xs.borrow_mut().reverse();
                Ok(Value::None)
            }
            "clear" => {
                no_kwargs(name, &kwargs, &self.path, line)?;
                expect_arity(name, &args, 0, 0, &self.path, line)?;
                xs.borrow_mut().clear();
                Ok(Value::None)
            }
            "copy" => {
                no_kwargs(name, &kwargs, &self.path, line)?;
                expect_arity(name, &args, 0, 0, &self.path, line)?;
                Ok(Value::List(Rc::new(RefCell::new(xs.borrow().clone()))))
            }
            _ => Err(self.err(line, "AttributeError", format!("'list' object has no attribute '{name}'"))),
        }
    }

    fn call_dict_method(
        &mut self,
        d: &Rc<RefCell<Vec<(Value, Value)>>>,
        name: &str,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<Value> {
        match name {
            "keys" => {
                no_kwargs(name, &kwargs, &self.path, line)?;
                expect_arity(name, &args, 0, 0, &self.path, line)?;
                let keys = d.borrow().iter().map(|(k, _)| k.clone()).collect();
                Ok(Value::List(Rc::new(RefCell::new(keys))))
            }
            "values" => {
                no_kwargs(name, &kwargs, &self.path, line)?;
                expect_arity(name, &args, 0, 0, &self.path, line)?;
                let vals = d.borrow().iter().map(|(_, v)| v.clone()).collect();
                Ok(Value::List(Rc::new(RefCell::new(vals))))
            }
            "items" => {
                no_kwargs(name, &kwargs, &self.path, line)?;
                expect_arity(name, &args, 0, 0, &self.path, line)?;
                let items = d
                    .borrow()
                    .iter()
                    .map(|(k, v)| Value::Tuple(vec![k.clone(), v.clone()]))
                    .collect();
                Ok(Value::List(Rc::new(RefCell::new(items))))
            }
            "get" => {
                no_kwargs(name, &kwargs, &self.path, line)?;
                expect_arity(name, &args, 1, 2, &self.path, line)?;
                ensure_hashable(&args[0], &self.path, line)?;
                let found = d
                    .borrow()
                    .iter()
                    .find(|(k, _)| values_equal(k, &args[0]))
                    .map(|(_, v)| v.clone());
                Ok(found.unwrap_or_else(|| args.get(1).cloned().unwrap_or(Value::None)))
            }
            "pop" => {
                no_kwargs(name, &kwargs, &self.path, line)?;
                expect_arity(name, &args, 1, 2, &self.path, line)?;
                ensure_hashable(&args[0], &self.path, line)?;
                let mut map = d.borrow_mut();
                if let Some(pos) = map.iter().position(|(k, _)| values_equal(k, &args[0])) {
                    Ok(map.remove(pos).1)
                } else if let Some(def) = args.get(1) {
                    Ok(def.clone())
                } else {
                    Err(self.err(line, "KeyError", value_repr(&args[0])))
                }
            }
            "update" => {
                expect_arity(name, &args, 0, 1, &self.path, line)?;
                let mut map = d.borrow().clone();
                if let Some(arg) = args.first() {
                    self.dict_update_from(&mut map, arg, host, line)?;
                }
                for (k, v) in kwargs {
                    dict_set(&mut map, Value::Str(k), v);
                }
                *d.borrow_mut() = map;
                Ok(Value::None)
            }
            _ => Err(self.err(line, "AttributeError", format!("'dict' object has no attribute '{name}'"))),
        }
    }

    fn call_set_method(
        &mut self,
        s: &Rc<RefCell<Vec<Value>>>,
        name: &str,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<Value> {
        no_kwargs(name, &kwargs, &self.path, line)?;
        match name {
            "add" => {
                expect_arity("add", &args, 1, 1, &self.path, line)?;
                ensure_hashable(&args[0], &self.path, line)?;
                set_add(&mut s.borrow_mut(), args[0].clone());
                Ok(Value::None)
            }
            "remove" => {
                expect_arity("remove", &args, 1, 1, &self.path, line)?;
                ensure_hashable(&args[0], &self.path, line)?;
                let mut set = s.borrow_mut();
                if let Some(pos) = set.iter().position(|v| values_equal(v, &args[0])) {
                    set.remove(pos);
                    Ok(Value::None)
                } else {
                    Err(self.err(line, "KeyError", value_repr(&args[0])))
                }
            }
            "discard" => {
                expect_arity("discard", &args, 1, 1, &self.path, line)?;
                ensure_hashable(&args[0], &self.path, line)?;
                let mut set = s.borrow_mut();
                if let Some(pos) = set.iter().position(|v| values_equal(v, &args[0])) {
                    set.remove(pos);
                }
                Ok(Value::None)
            }
            "clear" => {
                expect_arity("clear", &args, 0, 0, &self.path, line)?;
                s.borrow_mut().clear();
                Ok(Value::None)
            }
            "copy" => {
                expect_arity("copy", &args, 0, 0, &self.path, line)?;
                Ok(Value::Set(Rc::new(RefCell::new(s.borrow().clone()))))
            }
            "union" => {
                let mut out = s.borrow().clone();
                for arg in &args {
                    let items = self.to_iter_vec(arg, host, line)?;
                    for item in items {
                        ensure_hashable(&item, &self.path, line)?;
                        set_add(&mut out, item);
                    }
                }
                Ok(Value::Set(Rc::new(RefCell::new(out))))
            }
            "intersection" => {
                let mut out = s.borrow().clone();
                for arg in &args {
                    let items = self.to_iter_vec(arg, host, line)?;
                    for item in &items {
                        ensure_hashable(item, &self.path, line)?;
                    }
                    out.retain(|v| items.iter().any(|x| values_equal(v, x)));
                }
                Ok(Value::Set(Rc::new(RefCell::new(out))))
            }
            "difference" => {
                let mut out = s.borrow().clone();
                for arg in &args {
                    let items = self.to_iter_vec(arg, host, line)?;
                    for item in &items {
                        ensure_hashable(item, &self.path, line)?;
                    }
                    out.retain(|v| !items.iter().any(|x| values_equal(v, x)));
                }
                Ok(Value::Set(Rc::new(RefCell::new(out))))
            }
            _ => Err(self.err(line, "AttributeError", format!("'set' object has no attribute '{name}'"))),
        }
    }

    fn dict_update_from(
        &mut self,
        map: &mut Vec<(Value, Value)>,
        arg: &Value,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<()> {
        if let Value::Dict(other) = arg {
            for (k, v) in other.borrow().iter() {
                dict_set(map, k.clone(), v.clone());
            }
            return Ok(());
        }
        let pairs = self.to_iter_vec(arg, host, line)?;
        for (idx, pair) in pairs.into_iter().enumerate() {
            let elems = self.to_iter_vec(&pair, host, line)?;
            if elems.len() != 2 {
                return Err(self.err(
                    line,
                    "ValueError",
                    format!("dictionary update sequence element #{idx} has length {}; 2 is required", elems.len()),
                ));
            }
            ensure_hashable(&elems[0], &self.path, line)?;
            dict_set(map, elems[0].clone(), elems[1].clone());
        }
        Ok(())
    }

    fn call_file_method(
        &self,
        f: &Rc<RefCell<FileObj>>,
        name: &str,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<Value> {
        no_kwargs(name, &kwargs, &self.path, line)?;
        match name {
            "read" => {
                expect_arity("read", &args, 0, 1, &self.path, line)?;
                let mut file = f.borrow_mut();
                if file.closed {
                    return Err(self.err(line, "ValueError", "I/O operation on closed file"));
                }
                if !file.is_readable() {
                    return Err(self.err(line, "IOError", "file not open for reading"));
                }
                let size = match args.first() {
                    None | Some(Value::None) => -1i64,
                    Some(v) => as_int_or_bool(v).ok_or_else(|| {
                        self.err(line, "TypeError", "read() argument must be an integer or None")
                    })?,
                };
                let rest = &file.buf[file.cursor..];
                if size < 0 {
                    let out = rest.to_string();
                    file.cursor = file.buf.len();
                    Ok(Value::Str(out))
                } else {
                    let mut end = 0usize;
                    for (count, (byte_idx, ch)) in rest.char_indices().enumerate() {
                        if count == size as usize {
                            break;
                        }
                        end = byte_idx + ch.len_utf8();
                    }
                    let out = rest[..end].to_string();
                    file.cursor += end;
                    Ok(Value::Str(out))
                }
            }
            "readlines" => {
                expect_arity("readlines", &args, 0, 0, &self.path, line)?;
                let mut file = f.borrow_mut();
                if file.closed {
                    return Err(self.err(line, "ValueError", "I/O operation on closed file"));
                }
                if !file.is_readable() {
                    return Err(self.err(line, "IOError", "file not open for reading"));
                }
                let lines = read_lines_from(&mut file).into_iter().map(Value::Str).collect();
                Ok(Value::List(Rc::new(RefCell::new(lines))))
            }
            "readline" => {
                expect_arity("readline", &args, 0, 0, &self.path, line)?;
                let mut file = f.borrow_mut();
                if file.closed {
                    return Err(self.err(line, "ValueError", "I/O operation on closed file"));
                }
                if !file.is_readable() {
                    return Err(self.err(line, "IOError", "file not open for reading"));
                }
                let rest = &file.buf[file.cursor..];
                if rest.is_empty() {
                    return Ok(Value::Str(String::new()));
                }
                let end = rest.find('\n').map(|i| i + 1).unwrap_or(rest.len());
                let out = rest[..end].to_string();
                file.cursor += end;
                Ok(Value::Str(out))
            }
            "write" => {
                expect_arity("write", &args, 1, 1, &self.path, line)?;
                let text = match &args[0] {
                    Value::Str(s) => s,
                    other => return Err(self.err(line, "TypeError", format!("write() argument must be str, not {}", other.type_name()))),
                };
                let mut file = f.borrow_mut();
                if file.closed {
                    return Err(self.err(line, "ValueError", "I/O operation on closed file"));
                }
                if !file.is_writable() {
                    return Err(self.err(line, "IOError", "file not open for writing"));
                }
                file.buf.push_str(text);
                file.cursor = file.buf.len();
                file.dirty = true;
                file.flush(host, &self.path, line)?;
                Ok(Value::Int(text.chars().count() as i64))
            }
            "flush" => {
                expect_arity("flush", &args, 0, 0, &self.path, line)?;
                f.borrow_mut().flush(host, &self.path, line)?;
                Ok(Value::None)
            }
            "close" => {
                expect_arity("close", &args, 0, 0, &self.path, line)?;
                f.borrow_mut().close(host, &self.path, line)?;
                Ok(Value::None)
            }
            _ => Err(self.err(line, "AttributeError", format!("'TextIOWrapper' object has no attribute '{name}'"))),
        }
    }

    fn sort_values(
        &mut self,
        items: &mut Vec<Value>,
        key_fn: Option<Value>,
        reverse: bool,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<()> {
        let mut keyed: Vec<(Value, usize, Value)> = Vec::with_capacity(items.len());
        for (i, item) in items.drain(..).enumerate() {
            let k = match &key_fn {
                Some(f) => self.call_value(f.clone(), vec![item.clone()], Vec::new(), host, line)?,
                None => item.clone(),
            };
            keyed.push((k, i, item));
        }
        // Simple stable insertion/merge sort so errors from comparisons propagate cleanly.
        let mut cmp_err: Option<Signal> = None;
        keyed.sort_by(|a, b| {
            if cmp_err.is_some() {
                return core::cmp::Ordering::Equal;
            }
            match compare_values(&a.0, &b.0, &self.path, line) {
                Ok(Some(ord)) => {
                    let ord = if reverse { ord.reverse() } else { ord };
                    if ord == core::cmp::Ordering::Equal {
                        a.1.cmp(&b.1)
                    } else {
                        ord
                    }
                }
                Ok(None) => a.1.cmp(&b.1),
                Err(s) => {
                    cmp_err = Some(s);
                    core::cmp::Ordering::Equal
                }
            }
        });
        if let Some(s) = cmp_err {
            return Err(s);
        }
        items.extend(keyed.into_iter().map(|(_, _, v)| v));
        Ok(())
    }
    fn format_with_spec_eval(
        &mut self,
        val: &Value,
        spec: &str,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<String> {
        if let Value::Instance(_) = val {
            if spec.is_empty() || spec.ends_with('s') {
                let s = self.value_to_str_eval(val, host, line)?;
                return format_with_spec(&Value::Str(s), spec, &self.path, line);
            }
        }
        format_with_spec(val, spec, &self.path, line)
    }

    pub fn value_to_str_eval(
        &mut self,
        val: &Value,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<String> {
        if let Value::Instance(inst) = val {
            if let Some(method) = inst.class.lookup("__str__") {
                let res = match method {
                    Value::Function(func) => {
                        self.call_function(&func, vec![Value::Instance(inst.clone())], Vec::new(), host, line)?
                    }
                    other => self.call_value(other, vec![Value::Instance(inst.clone())], Vec::new(), host, line)?,
                };
                return match res {
                    Value::Str(s) => Ok(s),
                    other => Err(self.err(
                        line,
                        "TypeError",
                        format!("__str__ returned non-string (type {})", other.type_name()),
                    )),
                };
            }
            return self.value_repr_eval(val, host, line);
        }
        Ok(value_to_str(val))
    }

    pub fn value_repr_eval(
        &mut self,
        val: &Value,
        host: &mut dyn Host,
        line: usize,
    ) -> EvalResult<String> {
        match val {
            Value::Instance(inst) => {
                if let Some(method) = inst.class.lookup("__repr__") {
                    let res = match method {
                        Value::Function(func) => {
                            self.call_function(&func, vec![Value::Instance(inst.clone())], Vec::new(), host, line)?
                        }
                        other => self.call_value(other, vec![Value::Instance(inst.clone())], Vec::new(), host, line)?,
                    };
                    return match res {
                        Value::Str(s) => Ok(s),
                        other => Err(self.err(
                            line,
                            "TypeError",
                            format!("__repr__ returned non-string (type {})", other.type_name()),
                        )),
                    };
                }
                Ok(format!("<{} object>", inst.class.name))
            }
            Value::List(xs) => {
                let items = xs.borrow().clone();
                let mut parts = Vec::with_capacity(items.len());
                for item in &items {
                    parts.push(self.value_repr_eval(item, host, line)?);
                }
                Ok(format!("[{}]", parts.join(", ")))
            }
            Value::Tuple(xs) => {
                if xs.len() == 1 {
                    Ok(format!("({},)", self.value_repr_eval(&xs[0], host, line)?))
                } else {
                    let mut parts = Vec::with_capacity(xs.len());
                    for item in xs {
                        parts.push(self.value_repr_eval(item, host, line)?);
                    }
                    Ok(format!("({})", parts.join(", ")))
                }
            }
            Value::Dict(d) => {
                let entries = d.borrow().clone();
                let mut parts = Vec::with_capacity(entries.len());
                for (k, v) in &entries {
                    let ks = self.value_repr_eval(k, host, line)?;
                    let vs = self.value_repr_eval(v, host, line)?;
                    parts.push(format!("{ks}: {vs}"));
                }
                Ok(format!("{{{}}}", parts.join(", ")))
            }
            Value::Set(s) => {
                let items = s.borrow().clone();
                if items.is_empty() {
                    Ok("set()".to_string())
                } else {
                    let mut parts = Vec::with_capacity(items.len());
                    for item in &items {
                        parts.push(self.value_repr_eval(item, host, line)?);
                    }
                    Ok(format!("{{{}}}", parts.join(", ")))
                }
            }
            other => Ok(value_repr(other)),
        }
    }

    pub fn format_repl_value(&mut self, val: &Value, host: &mut dyn Host) -> Result<String, RuntimeError> {
        match self.value_repr_eval(val, host, 0) {
            Ok(s) => Ok(s),
            Err(Signal::Error(e)) => Err(*e),
            Err(Signal::Return(_)) => Err(RuntimeError::new(&self.path, 0, "SyntaxError", "'return' outside function")),
            Err(Signal::Break) => Err(RuntimeError::new(&self.path, 0, "SyntaxError", "'break' outside loop")),
            Err(Signal::Continue) => Err(RuntimeError::new(&self.path, 0, "SyntaxError", "'continue' not properly in loop")),
        }
    }
}

pub(crate) fn err(path: &str, line: usize, kind: &str, msg: impl Into<String>) -> Signal {
    Signal::Error(Box::new(RuntimeError::new(path, line, kind, msg)))
}

pub(crate) fn no_kwargs(name: &str, kwargs: &[(String, Value)], path: &str, line: usize) -> EvalResult<()> {
    if let Some((k, _)) = kwargs.first() {
        Err(err(path, line, "TypeError", format!("{name}() takes no keyword argument '{k}'")))
    } else {
        Ok(())
    }
}

pub(crate) fn expect_arity(name: &str, args: &[Value], min: usize, max: usize, path: &str, line: usize) -> EvalResult<()> {
    if args.len() < min || args.len() > max {
        if min == max {
            Err(err(path, line, "TypeError", format!("{name}() takes exactly {min} argument(s) ({} given)", args.len())))
        } else {
            Err(err(path, line, "TypeError", format!("{name}() expected {min} to {max} arguments, got {}", args.len())))
        }
    } else {
        Ok(())
    }
}

pub(crate) fn as_int_or_bool(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Bool(b) => Some(*b as i64),
        _ => None,
    }
}

pub(crate) fn as_float(v: &Value) -> Option<f64> {
    match v {
        Value::Float(f) => Some(*f),
        Value::Int(i) => Some(*i as f64),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn py_divmod_int(a: i64, b: i64) -> Option<(i64, i64)> {
    if b == 0 {
        return None;
    }
    let q = a.checked_div(b)?;
    let r = a.checked_rem(b)?;
    if r != 0 && (r < 0) != (b < 0) {
        Some((q - 1, r + b))
    } else {
        Some((q, r))
    }
}

fn mod_inverse(a: i128, m: i128) -> Option<i128> {
    let mut t = 0i128;
    let mut new_t = 1i128;
    let mut r = m;
    let mut new_r = a.rem_euclid(m);
    while new_r != 0 {
        let q = r / new_r;
        (t, new_t) = (new_t, t - q * new_t);
        (r, new_r) = (new_r, r - q * new_r);
    }
    if r != 1 {
        return None;
    }
    Some(t.rem_euclid(m))
}

fn py_pow_mod(base: i64, exp: i64, modulus: i64) -> Result<i64, &'static str> {
    if modulus == 0 {
        return Err("pow() 3rd argument cannot be 0");
    }
    let m_abs = (modulus as i128).abs();
    if m_abs == 1 {
        return Ok(0);
    }
    let mut b = (base as i128).rem_euclid(m_abs) as u128;
    let mut e: u64 = if exp < 0 {
        let inv = mod_inverse(base as i128, m_abs)
            .ok_or("base is not invertible for the given modulus")?;
        b = inv as u128;
        exp.unsigned_abs()
    } else {
        exp as u64
    };
    let m = m_abs as u128;
    let mut acc = 1u128;
    while e > 0 {
        if e & 1 == 1 {
            acc = (acc * b) % m;
        }
        e >>= 1;
        if e > 0 {
            b = (b * b) % m;
        }
    }
    let res = if modulus < 0 && acc > 0 {
        acc as i128 - m_abs
    } else {
        acc as i128
    };
    Ok(res as i64)
}

fn round_half_even(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let f = maths::floor(x);
    let diff = x - f;
    if diff < 0.5 {
        f
    } else if diff > 0.5 {
        f + 1.0
    } else if f - maths::floor(f * 0.5) * 2.0 == 0.0 {
        f
    } else {
        f + 1.0
    }
}

fn range_len(start: i64, stop: i64, step: i64) -> usize {
    if step > 0 && start < stop {
        let diff = (stop as i128) - (start as i128);
        (((diff - 1) / (step as i128)) + 1) as usize
    } else if step < 0 && start > stop {
        let diff = (start as i128) - (stop as i128);
        (((diff - 1) / (-(step as i128))) + 1) as usize
    } else {
        0
    }
}

fn range_values(start: i64, stop: i64, step: i64) -> Vec<Value> {
    let mut out = Vec::new();
    let mut cur = start;
    if step > 0 {
        while cur < stop {
            out.push(Value::Int(cur));
            match cur.checked_add(step) {
                Some(next) => cur = next,
                None => break,
            }
        }
    } else {
        while cur > stop {
            out.push(Value::Int(cur));
            match cur.checked_add(step) {
                Some(next) => cur = next,
                None => break,
            }
        }
    }
    out
}

fn slice_indices(len: usize, start: Option<i64>, stop: Option<i64>, step: i64) -> Vec<usize> {
    let len_i = len as i64;
    let mut out = Vec::new();
    if step > 0 {
        let mut s = start.unwrap_or(0);
        let mut e = stop.unwrap_or(len_i);
        if s < 0 { s += len_i; }
        if e < 0 { e += len_i; }
        s = s.clamp(0, len_i);
        e = e.clamp(0, len_i);
        while s < e {
            out.push(s as usize);
            match s.checked_add(step) {
                Some(next) => s = next,
                None => break,
            }
        }
    } else {
        let mut s = start.unwrap_or(len_i - 1);
        let mut e = stop.unwrap_or(-len_i - 1);
        if s < 0 { s += len_i; }
        if e < 0 { e += len_i; }
        s = s.clamp(-1, len_i - 1);
        e = e.clamp(-1, len_i - 1);
        while s > e {
            out.push(s as usize);
            match s.checked_add(step) {
                Some(next) => s = next,
                None => break,
            }
        }
    }
    out
}

fn str_bounds(len: usize, start: Option<&Value>, stop: Option<&Value>, path: &str, line: usize) -> EvalResult<(usize, usize)> {
    let len_i = len as i64;
    let norm = |v: Option<&Value>, default: i64| -> EvalResult<usize> {
        match v {
            None | Some(Value::None) => Ok(default as usize),
            Some(x) => {
                let mut i = as_int_or_bool(x).ok_or_else(|| {
                    err(path, line, "TypeError", "slice indices must be integers or None")
                })?;
                if i < 0 { i += len_i; }
                Ok(i.clamp(0, len_i) as usize)
            }
        }
    };
    let lo = norm(start, 0)?;
    let hi = norm(stop, len_i)?;
    Ok((lo, hi.max(lo)))
}

pub(crate) fn ensure_hashable(key: &Value, path: &str, line: usize) -> EvalResult<()> {
    if key.is_hashable() {
        Ok(())
    } else {
        Err(err(path, line, "TypeError", format!("unhashable type: '{}'", key.type_name())))
    }
}

pub(crate) fn dict_set(map: &mut Vec<(Value, Value)>, key: Value, val: Value) {
    if let Some((_, slot)) = map.iter_mut().find(|(k, _)| values_equal(k, &key)) {
        *slot = val;
    } else {
        map.push((key, val));
    }
}

fn set_add(set: &mut Vec<Value>, val: Value) {
    if !set.iter().any(|existing| values_equal(existing, &val)) {
        set.push(val);
    }
}

fn values_identical(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::None, Value::None) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Float(x), Value::Float(y)) => x.to_bits() == y.to_bits(),
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::List(x), Value::List(y)) => Rc::ptr_eq(x, y),
        (Value::Dict(x), Value::Dict(y)) => Rc::ptr_eq(x, y),
        (Value::Set(x), Value::Set(y)) => Rc::ptr_eq(x, y),
        (Value::Function(x), Value::Function(y)) => Rc::ptr_eq(x, y),
        (Value::Class(x), Value::Class(y)) => Rc::ptr_eq(x, y),
        (Value::Instance(x), Value::Instance(y)) => Rc::ptr_eq(x, y),
        (Value::File(x), Value::File(y)) => Rc::ptr_eq(x, y),
        (Value::Window(x), Value::Window(y)) => Rc::ptr_eq(x, y),
        (Value::Module(x), Value::Module(y)) => Rc::ptr_eq(x, y),
        (Value::Builtin(x), Value::Builtin(y)) => x == y,
        (Value::TypeObj(x), Value::TypeObj(y)) => x == y,
        _ => false,
    }
}

pub(crate) fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::None, Value::None) => true,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::List(x), Value::List(y)) => {
            if Rc::ptr_eq(x, y) {
                return true;
            }
            let (xa, yb) = (x.borrow(), y.borrow());
            xa.len() == yb.len() && xa.iter().zip(yb.iter()).all(|(p, q)| values_equal(p, q))
        }
        (Value::Tuple(x), Value::Tuple(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| values_equal(p, q))
        }
        (Value::Dict(x), Value::Dict(y)) => {
            if Rc::ptr_eq(x, y) {
                return true;
            }
            let (xa, yb) = (x.borrow(), y.borrow());
            xa.len() == yb.len()
                && xa.iter().all(|(k, v)| {
                    yb.iter()
                        .find(|(yk, _)| values_equal(k, yk))
                        .is_some_and(|(_, yv)| values_equal(v, yv))
                })
        }
        (Value::Set(x), Value::Set(y)) => {
            if Rc::ptr_eq(x, y) {
                return true;
            }
            let (xa, yb) = (x.borrow(), y.borrow());
            xa.len() == yb.len() && xa.iter().all(|v| yb.iter().any(|w| values_equal(v, w)))
        }
        (Value::Range { start: s1, stop: e1, step: t1 }, Value::Range { start: s2, stop: e2, step: t2 }) => {
            let l1 = range_len(*s1, *e1, *t1);
            let l2 = range_len(*s2, *e2, *t2);
            if l1 != l2 {
                false
            } else if l1 == 0 {
                true
            } else if l1 == 1 {
                s1 == s2
            } else {
                s1 == s2 && t1 == t2
            }
        }
        (Value::TypeObj(x), Value::TypeObj(y)) => x == y,
        (Value::Builtin(x), Value::Builtin(y)) => x == y,
        (Value::Function(x), Value::Function(y)) => Rc::ptr_eq(x, y),
        (Value::Class(x), Value::Class(y)) => Rc::ptr_eq(x, y),
        (Value::Instance(x), Value::Instance(y)) => Rc::ptr_eq(x, y),
        (Value::File(x), Value::File(y)) => Rc::ptr_eq(x, y),
        (Value::Window(x), Value::Window(y)) => Rc::ptr_eq(x, y),
        (Value::Module(x), Value::Module(y)) => Rc::ptr_eq(x, y),
        (Value::Exception { kind: k1, msg: m1 }, Value::Exception { kind: k2, msg: m2 }) => {
            k1 == k2 && m1 == m2
        }
        _ => match (as_int_or_bool(a), as_int_or_bool(b)) {
            (Some(x), Some(y)) => x == y,
            _ => match (as_float(a), as_float(b)) {
                (Some(x), Some(y)) => x == y,
                _ => false,
            },
        },
    }
}

pub(crate) fn compare_values(a: &Value, b: &Value, path: &str, line: usize) -> EvalResult<Option<core::cmp::Ordering>> {
    match (a, b) {
        (Value::Str(x), Value::Str(y)) => Ok(Some(x.cmp(y))),
        (Value::List(x), Value::List(y)) => {
            let (xa, yb) = (x.borrow(), y.borrow());
            compare_seqs(&xa, &yb, path, line)
        }
        (Value::Tuple(x), Value::Tuple(y)) => compare_seqs(x, y, path, line),
        _ => match (as_int_or_bool(a), as_int_or_bool(b)) {
            (Some(x), Some(y)) => Ok(Some(x.cmp(&y))),
            _ => match (as_float(a), as_float(b)) {
                (Some(x), Some(y)) => Ok(x.partial_cmp(&y)),
                _ => Err(err(
                    path,
                    line,
                    "TypeError",
                    format!("'<' not supported between instances of '{}' and '{}'", a.type_name(), b.type_name()),
                )),
            },
        },
    }
}

fn compare_seqs(a: &[Value], b: &[Value], path: &str, line: usize) -> EvalResult<Option<core::cmp::Ordering>> {
    for (x, y) in a.iter().zip(b.iter()) {
        if values_equal(x, y) {
            continue;
        }
        return compare_values(x, y, path, line);
    }
    Ok(Some(a.len().cmp(&b.len())))
}

fn exc_matches(raised: &str, handlers: &[String]) -> bool {
    if handlers.is_empty() {
        return true;
    }
    handlers.iter().any(|h| {
        h == raised
            || h == "BaseException"
            || (h == "Exception" && raised != "SystemExit")
            || (h == "ImportError" && raised == "ModuleNotFoundError")
            || (matches!(h.as_str(), "OSError" | "IOError")
                && matches!(raised, "FileNotFoundError" | "IOError" | "OSError"))
            || (h == "ArithmeticError" && matches!(raised, "ZeroDivisionError" | "OverflowError"))
            || (h == "LookupError" && matches!(raised, "IndexError" | "KeyError"))
    })
}

fn is_instance(obj: &Value, cls: &Value, path: &str, line: usize) -> EvalResult<bool> {
    match cls {
        Value::Tuple(items) => {
            for item in items {
                if is_instance(obj, item, path, line)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Value::Class(target_cls) => match obj {
            Value::Instance(inst) => Ok(inst.class.is_subclass_of(target_cls)),
            _ => Ok(false),
        },
        Value::TypeObj(target) => {
            let actual = obj.type_kind();
            Ok(actual == *target || (*target == TypeKind::Int && actual == TypeKind::Bool))
        }
        Value::Builtin(b) => {
            let target = match b {
                BuiltinFn::Int => TypeKind::Int,
                BuiltinFn::Float => TypeKind::Float,
                BuiltinFn::Str => TypeKind::Str,
                BuiltinFn::Bool => TypeKind::Bool,
                BuiltinFn::List => TypeKind::List,
                BuiltinFn::Tuple => TypeKind::Tuple,
                BuiltinFn::Dict => TypeKind::Dict,
                BuiltinFn::Set => TypeKind::Set,
                BuiltinFn::Range => TypeKind::Range,
                BuiltinFn::Exc(name) => {
                    if let Value::Exception { kind, .. } = obj {
                        return Ok(exc_matches(kind, &[(*name).to_string()]));
                    }
                    return Ok(false);
                }
                _ => return Err(err(path, line, "TypeError", "isinstance() arg 2 must be a type or tuple of types")),
            };
            let actual = obj.type_kind();
            Ok(actual == target || (target == TypeKind::Int && actual == TypeKind::Bool))
        }
        _ => Err(err(path, line, "TypeError", "isinstance() arg 2 must be a type or tuple of types")),
    }
}

fn parse_py_int(raw: &str, base: i64, path: &str, line: usize) -> EvalResult<i64> {
    if base != 0 && !(2..=36).contains(&base) {
        return Err(err(path, line, "ValueError", "int() base must be >= 2 and <= 36, or 0"));
    }
    let s = raw.trim();
    if s.is_empty() {
        return Err(err(path, line, "ValueError", format!("invalid literal for int(): '{raw}'")));
    }
    let (neg, rest) = if let Some(r) = s.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = s.strip_prefix('+') {
        (false, r)
    } else {
        (false, s)
    };
    let (radix, digits) = if base == 0 {
        if let Some(r) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
            (16, r)
        } else if let Some(r) = rest.strip_prefix("0o").or_else(|| rest.strip_prefix("0O")) {
            (8, r)
        } else if let Some(r) = rest.strip_prefix("0b").or_else(|| rest.strip_prefix("0B")) {
            (2, r)
        } else {
            (10, rest)
        }
    } else if base == 16 {
        (16, rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")).unwrap_or(rest))
    } else if base == 8 {
        (8, rest.strip_prefix("0o").or_else(|| rest.strip_prefix("0O")).unwrap_or(rest))
    } else if base == 2 {
        (2, rest.strip_prefix("0b").or_else(|| rest.strip_prefix("0B")).unwrap_or(rest))
    } else {
        (base as u32, rest)
    };
    let cleaned: String = digits.chars().filter(|&c| c != '_').collect();
    let signed = if neg { format!("-{cleaned}") } else { cleaned };
    i64::from_str_radix(&signed, radix)
        .map_err(|_| err(path, line, "ValueError", format!("invalid literal for int() with base {radix}: '{raw}'")))
}

fn split_whitespace_max(s: &str, maxsplit: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s.trim_start();
    let mut splits = 0usize;
    while !rest.is_empty() {
        if splits == maxsplit {
            out.push(rest.to_string());
            break;
        }
        if let Some(ws) = rest.find(char::is_whitespace) {
            out.push(rest[..ws].to_string());
            rest = rest[ws..].trim_start();
            splits += 1;
        } else {
            out.push(rest.to_string());
            break;
        }
    }
    out
}

fn split_lines(s: &str, keepends: bool) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            let end = i;
            i += 1;
            if i < bytes.len() && bytes[i] == b'\n' {
                i += 1;
            }
            out.push(s[start..if keepends { i } else { end }].to_string());
            start = i;
        } else if bytes[i] == b'\n' {
            let end = i;
            i += 1;
            out.push(s[start..if keepends { i } else { end }].to_string());
            start = i;
        } else {
            i += 1;
        }
    }
    if start < bytes.len() {
        out.push(s[start..].to_string());
    }
    out
}

fn read_lines_from(file: &mut FileObj) -> Vec<String> {
    let rest = &file.buf[file.cursor..];
    let lines = split_lines(rest, true);
    file.cursor = file.buf.len();
    lines
}

pub(crate) fn format_float_py(x: f64) -> String {
    if x.is_nan() {
        return "nan".to_string();
    }
    if x == f64::INFINITY {
        return "inf".to_string();
    }
    if x == f64::NEG_INFINITY {
        return "-inf".to_string();
    }
    if x == 0.0 && x.is_sign_negative() {
        return "-0.0".to_string();
    }
    let mut s = format!("{x}");
    if !s.contains('.') && !s.contains('e') && !s.contains('E') {
        s.push_str(".0");
    }
    s
}

pub fn value_to_str(val: &Value) -> String {
    match val {
        Value::Str(s) => s.clone(),
        Value::Exception { msg, .. } => msg.clone(),
        other => value_repr(other),
    }
}

pub fn value_repr(val: &Value) -> String {
    match val {
        Value::None => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::Int(i) => format!("{i}"),
        Value::Float(f) => format_float_py(*f),
        Value::Str(s) => {
            let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
            let mut out = String::with_capacity(s.len() + 2);
            out.push(quote);
            for ch in s.chars() {
                match ch {
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c if c == quote => {
                        out.push('\\');
                        out.push(c);
                    }
                    c => out.push(c),
                }
            }
            out.push(quote);
            out
        }
        Value::List(xs) => {
            let parts: Vec<String> = xs.borrow().iter().map(value_repr).collect();
            format!("[{}]", parts.join(", "))
        }
        Value::Tuple(xs) => {
            if xs.len() == 1 {
                format!("({},)", value_repr(&xs[0]))
            } else {
                let parts: Vec<String> = xs.iter().map(value_repr).collect();
                format!("({})", parts.join(", "))
            }
        }
        Value::Dict(d) => {
            let parts: Vec<String> = d
                .borrow()
                .iter()
                .map(|(k, v)| format!("{}: {}", value_repr(k), value_repr(v)))
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
        Value::Set(s) => {
            let items = s.borrow();
            if items.is_empty() {
                "set()".to_string()
            } else {
                let parts: Vec<String> = items.iter().map(value_repr).collect();
                format!("{{{}}}", parts.join(", "))
            }
        }
        Value::Range { start, stop, step } => {
            if *step == 1 {
                format!("range({start}, {stop})")
            } else {
                format!("range({start}, {stop}, {step})")
            }
        }
        Value::Function(f) => format!("<function {}>", f.name),
        Value::Builtin(b) => match b {
            BuiltinFn::Exc(name) => format!("<class '{name}'>"),
            BuiltinFn::Stdlib(f) => format!("<built-in function {}>", f.name()),
            _ => "<built-in function>".to_string(),
        },
        Value::BuiltinMethod { name, .. } => format!("<built-in method {name}>"),
        Value::BoundMethod { self_val, func } => {
            format!("<bound method {} of {}>", func.name, value_repr(self_val))
        }
        Value::Super { start_class, self_val } => {
            let cls_name = start_class.as_ref().map(|c| c.name.as_str()).unwrap_or("object");
            format!("<super: <class '{cls_name}'>, {}>", value_repr(self_val))
        }
        Value::Class(cls) => format!("<class '{}'>", cls.name),
        Value::Instance(inst) => format!("<{} object>", inst.class.name),
        Value::File(f) => {
            let file = f.borrow();
            let mode = match file.mode {
                FileMode::Read => "r",
                FileMode::Write => "w",
                FileMode::Append => "a",
            };
            format!("<_io.TextIOWrapper name='{}' mode='{mode}'>", file.path)
        }
        Value::Window(w) => {
            let win = w.borrow();
            format!("<ui.Window '{}' {}x{}>", win.title, win.width, win.height)
        }
        Value::Module(m) => format!("<module '{}'>", m.borrow().name),
        Value::TypeObj(t) => format!("<class '{}'>", t.name()),
        Value::Exception { kind, msg } => format!("{kind}({})", value_repr(&Value::Str(msg.clone()))),
    }
}

fn format_with_spec(val: &Value, spec: &str, path: &str, line: usize) -> EvalResult<String> {
    if spec.is_empty() {
        return Ok(value_to_str(val));
    }
    let chars: Vec<char> = spec.chars().collect();
    let mut i = 0usize;
    let mut fill = ' ';
    let mut align: Option<char> = None;

    if chars.len() >= 2 && matches!(chars[1], '<' | '>' | '^') {
        fill = chars[0];
        align = Some(chars[1]);
        i = 2;
    } else if !chars.is_empty() && matches!(chars[0], '<' | '>' | '^') {
        align = Some(chars[0]);
        i = 1;
    }

    let mut zero_pad = false;
    if i < chars.len() && chars[i] == '0' {
        zero_pad = true;
        i += 1;
    }

    let w_start = i;
    while i < chars.len() && chars[i].is_ascii_digit() {
        i += 1;
    }
    let width: usize = if i > w_start {
        chars[w_start..i].iter().collect::<String>().parse().unwrap_or(0)
    } else {
        0
    };

    let mut prec: Option<usize> = None;
    if i < chars.len() && chars[i] == '.' {
        i += 1;
        let p_start = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        prec = Some(
            chars[p_start..i]
                .iter()
                .collect::<String>()
                .parse()
                .unwrap_or(0),
        );
    }

    let ty = if i < chars.len() { Some(chars[i]) } else { None };
    let mut formatted = match ty {
        Some('d') => {
            let n = as_int_or_bool(val).ok_or_else(|| {
                err(path, line, "ValueError", "Unknown format code 'd' for non-integer")
            })?;
            format!("{n}")
        }
        Some('x') => {
            let n = as_int_or_bool(val).ok_or_else(|| {
                err(path, line, "ValueError", "Unknown format code 'x' for non-integer")
            })?;
            if n < 0 { format!("-{:x}", n.unsigned_abs()) } else { format!("{n:x}") }
        }
        Some('X') => {
            let n = as_int_or_bool(val).ok_or_else(|| {
                err(path, line, "ValueError", "Unknown format code 'X' for non-integer")
            })?;
            if n < 0 { format!("-{:X}", n.unsigned_abs()) } else { format!("{n:X}") }
        }
        Some('o') => {
            let n = as_int_or_bool(val).ok_or_else(|| {
                err(path, line, "ValueError", "Unknown format code 'o' for non-integer")
            })?;
            if n < 0 { format!("-{:o}", n.unsigned_abs()) } else { format!("{n:o}") }
        }
        Some('b') => {
            let n = as_int_or_bool(val).ok_or_else(|| {
                err(path, line, "ValueError", "Unknown format code 'b' for non-integer")
            })?;
            if n < 0 { format!("-{:b}", n.unsigned_abs()) } else { format!("{n:b}") }
        }
        Some('f' | 'F') => {
            let f = as_float(val).ok_or_else(|| {
                err(path, line, "ValueError", "Unknown format code 'f' for non-number")
            })?;
            format!("{f:.*}", prec.unwrap_or(6))
        }
        Some('%') => {
            let f = as_float(val).ok_or_else(|| {
                err(path, line, "ValueError", "Unknown format code '%' for non-number")
            })?;
            format!("{:.*}%", prec.unwrap_or(6), f * 100.0)
        }
        Some('s') | None => {
            let s = value_to_str(val);
            if let (Some(p), Some('s')) = (prec, ty) {
                s.chars().take(p).collect()
            } else {
                s
            }
        }
        Some(other) => {
            return Err(err(path, line, "ValueError", format!("Invalid format specifier '{other}'")));
        }
    };

    let cur_len = formatted.chars().count();
    if width > cur_len {
        let pad = width - cur_len;
        if zero_pad && align.is_none() && matches!(val, Value::Int(_) | Value::Float(_) | Value::Bool(_)) {
            if let Some(rest) = formatted.strip_prefix('-') {
                formatted = format!("-{}{rest}", "0".repeat(pad));
            } else {
                formatted = format!("{}{formatted}", "0".repeat(pad));
            }
        } else {
            let default_align = if matches!(val, Value::Int(_) | Value::Float(_) | Value::Bool(_)) {
                '>'
            } else {
                '<'
            };
            match align.unwrap_or(default_align) {
                '<' => formatted.extend(core::iter::repeat(fill).take(pad)),
                '>' => {
                    let mut prefix = String::new();
                    prefix.extend(core::iter::repeat(fill).take(pad));
                    prefix.push_str(&formatted);
                    formatted = prefix;
                }
                '^' => {
                    let left = pad / 2;
                    let right = pad - left;
                    let mut out = String::new();
                    out.extend(core::iter::repeat(fill).take(left));
                    out.push_str(&formatted);
                    out.extend(core::iter::repeat(fill).take(right));
                    formatted = out;
                }
                _ => {}
            }
        }
    }
    Ok(formatted)
}
