//! Native built-in standard library modules for the vibeOS Python 3 interpreter (`no_std` + `alloc`).

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::eval::{
    as_float, as_int_or_bool, err, expect_arity, format_float_py, maths, no_kwargs, BuiltinFn,
    EvalResult, Host, Interpreter, ModuleObj, RuntimeError, Scope, Signal, Value,
};

const MAX_JSON_DEPTH: usize = 64;
const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const HTTP_ACCEPT_TIMEOUT_MS: u64 = 5_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StdlibFn {
    // math
    MathSqrt,
    MathSin,
    MathCos,
    MathFloor,
    MathCeil,
    MathFabs,
    MathPow,
    // json
    JsonLoads,
    JsonDumps,
    // sys
    SysExit,
    // time
    TimeTime,
    TimeSleep,
    // os / os.path
    OsMkdir,
    OsPathJoin,
    OsPathExists,
    // http
    HttpServe,
}

impl StdlibFn {
    pub fn name(self) -> &'static str {
        match self {
            StdlibFn::MathSqrt => "sqrt",
            StdlibFn::MathSin => "sin",
            StdlibFn::MathCos => "cos",
            StdlibFn::MathFloor => "floor",
            StdlibFn::MathCeil => "ceil",
            StdlibFn::MathFabs => "fabs",
            StdlibFn::MathPow => "pow",
            StdlibFn::JsonLoads => "loads",
            StdlibFn::JsonDumps => "dumps",
            StdlibFn::SysExit => "exit",
            StdlibFn::TimeTime => "time",
            StdlibFn::TimeSleep => "sleep",
            StdlibFn::OsMkdir => "mkdir",
            StdlibFn::OsPathJoin => "join",
            StdlibFn::OsPathExists => "exists",
            StdlibFn::HttpServe => "serve",
        }
    }
}

pub fn build_builtin_module(name: &str, argv: &Rc<RefCell<Vec<Value>>>) -> Option<Value> {
    let scope = Scope::new(None);
    {
        let mut s = scope.borrow_mut();
        s.set_local("__name__", Value::Str(name.to_string()));
        match name {
            "math" => {
                s.set_local("pi", Value::Float(core::f64::consts::PI));
                s.set_local("e", Value::Float(core::f64::consts::E));
                s.set_local("sqrt", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::MathSqrt)));
                s.set_local("sin", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::MathSin)));
                s.set_local("cos", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::MathCos)));
                s.set_local("floor", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::MathFloor)));
                s.set_local("ceil", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::MathCeil)));
                s.set_local("fabs", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::MathFabs)));
                s.set_local("pow", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::MathPow)));
            }
            "json" => {
                s.set_local("loads", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::JsonLoads)));
                s.set_local("dumps", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::JsonDumps)));
            }
            "sys" => {
                s.set_local("argv", Value::List(argv.clone()));
                s.set_local("exit", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::SysExit)));
            }
            "time" => {
                s.set_local("time", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::TimeTime)));
                s.set_local("sleep", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::TimeSleep)));
            }
            "os.path" => {
                s.set_local("join", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::OsPathJoin)));
                s.set_local("exists", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::OsPathExists)));
            }
            "os" => {
                let path_mod = build_builtin_module("os.path", argv).expect("os.path builtin");
                s.set_local("mkdir", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::OsMkdir)));
                s.set_local("path", path_mod);
            }
            "http" => {
                s.set_local("serve", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::HttpServe)));
            }
            _ => return None,
        }
    }
    Some(Value::Module(Rc::new(RefCell::new(ModuleObj {
        name: name.to_string(),
        scope,
    }))))
}

pub fn call_stdlib(
    interp: &mut Interpreter,
    func: StdlibFn,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    host: &mut dyn Host,
    line: usize,
) -> EvalResult<Value> {
    let path = interp.current_path();
    match func {
        StdlibFn::MathSqrt => {
            no_kwargs("sqrt", &kwargs, path, line)?;
            expect_arity("sqrt", &args, 1, 1, path, line)?;
            let x = need_real(&args[0], path, line)?;
            if x < 0.0 {
                return Err(err(path, line, "ValueError", "math domain error"));
            }
            Ok(Value::Float(maths::sqrt(x)))
        }
        StdlibFn::MathSin => {
            no_kwargs("sin", &kwargs, path, line)?;
            expect_arity("sin", &args, 1, 1, path, line)?;
            let x = need_real(&args[0], path, line)?;
            Ok(Value::Float(maths::sin(x)))
        }
        StdlibFn::MathCos => {
            no_kwargs("cos", &kwargs, path, line)?;
            expect_arity("cos", &args, 1, 1, path, line)?;
            let x = need_real(&args[0], path, line)?;
            Ok(Value::Float(maths::cos(x)))
        }
        StdlibFn::MathFloor => {
            no_kwargs("floor", &kwargs, path, line)?;
            expect_arity("floor", &args, 1, 1, path, line)?;
            let x = need_real(&args[0], path, line)?;
            float_to_int(maths::floor(x), path, line)
        }
        StdlibFn::MathCeil => {
            no_kwargs("ceil", &kwargs, path, line)?;
            expect_arity("ceil", &args, 1, 1, path, line)?;
            let x = need_real(&args[0], path, line)?;
            let f = maths::floor(x);
            let c = if f < x { f + 1.0 } else { f };
            float_to_int(c, path, line)
        }
        StdlibFn::MathFabs => {
            no_kwargs("fabs", &kwargs, path, line)?;
            expect_arity("fabs", &args, 1, 1, path, line)?;
            let x = need_real(&args[0], path, line)?;
            Ok(Value::Float(f64::from_bits(x.to_bits() & !(1u64 << 63))))
        }
        StdlibFn::MathPow => {
            no_kwargs("pow", &kwargs, path, line)?;
            expect_arity("pow", &args, 2, 2, path, line)?;
            let x = need_real(&args[0], path, line)?;
            let y = need_real(&args[1], path, line)?;
            if x == 0.0 && y < 0.0 {
                return Err(err(path, line, "ValueError", "math domain error"));
            }
            if x < 0.0 && y.is_finite() && y != maths::floor(y) {
                return Err(err(path, line, "ValueError", "math domain error"));
            }
            Ok(Value::Float(maths::pow(x, y)))
        }
        StdlibFn::JsonLoads => {
            no_kwargs("loads", &kwargs, path, line)?;
            expect_arity("loads", &args, 1, 1, path, line)?;
            let s = need_str("loads", &args[0], path, line)?;
            json_loads(s, path, line)
        }
        StdlibFn::JsonDumps => {
            no_kwargs("dumps", &kwargs, path, line)?;
            expect_arity("dumps", &args, 1, 1, path, line)?;
            let mut out = String::new();
            json_dumps(&args[0], &mut out, 0, path, line)?;
            Ok(Value::Str(out))
        }
        StdlibFn::SysExit => {
            no_kwargs("exit", &kwargs, path, line)?;
            expect_arity("exit", &args, 0, 1, path, line)?;
            let (code, msg) = match args.first() {
                None | Some(Value::None) => (0i64, String::new()),
                Some(v) => {
                    if let Some(n) = as_int_or_bool(v) {
                        (n, String::new())
                    } else if let Value::Str(s) = v {
                        (1, s.clone())
                    } else {
                        (1, crate::eval::value_to_str(v))
                    }
                }
            };
            Err(Signal::Error(Box::new(RuntimeError::system_exit(path, line, code, msg))))
        }
        StdlibFn::TimeTime => {
            no_kwargs("time", &kwargs, path, line)?;
            expect_arity("time", &args, 0, 0, path, line)?;
            Ok(Value::Float(host.time_ms() as f64 / 1000.0))
        }
        StdlibFn::TimeSleep => {
            no_kwargs("sleep", &kwargs, path, line)?;
            expect_arity("sleep", &args, 1, 1, path, line)?;
            let secs = need_real(&args[0], path, line)?;
            if !secs.is_finite() || secs < 0.0 {
                return Err(err(path, line, "ValueError", "sleep length must be non-negative"));
            }
            let ms = (secs * 1000.0) as u64;
            host.sleep_ms(ms);
            Ok(Value::None)
        }
        StdlibFn::OsMkdir => {
            no_kwargs("mkdir", &kwargs, path, line)?;
            expect_arity("mkdir", &args, 1, 1, path, line)?;
            let dir = need_str("mkdir", &args[0], path, line)?;
            host.make_folder(dir)
                .map_err(|e| err(path, line, "OSError", format!("{dir}: {e}")))?;
            Ok(Value::None)
        }
        StdlibFn::OsPathJoin => {
            no_kwargs("join", &kwargs, path, line)?;
            if args.is_empty() {
                return Err(err(path, line, "TypeError", "join() missing 1 required positional argument"));
            }
            let mut out = String::new();
            for arg in &args {
                let part = need_str("join", arg, path, line)?;
                if part.starts_with('/') {
                    out.clear();
                    out.push_str(part);
                } else if out.is_empty() || out.ends_with('/') {
                    out.push_str(part);
                } else {
                    out.push('/');
                    out.push_str(part);
                }
            }
            Ok(Value::Str(out))
        }
        StdlibFn::OsPathExists => {
            no_kwargs("exists", &kwargs, path, line)?;
            expect_arity("exists", &args, 1, 1, path, line)?;
            let target = need_str("exists", &args[0], path, line)?;
            Ok(Value::Bool(host.file_exists(target)))
        }
        StdlibFn::HttpServe => http_serve(interp, args, kwargs, host, line),
    }
}

fn need_real(v: &Value, path: &str, line: usize) -> EvalResult<f64> {
    as_float(v).ok_or_else(|| {
        err(path, line, "TypeError", format!("must be real number, not {}", v.type_name()))
    })
}

fn need_str<'a>(fn_name: &str, v: &'a Value, path: &str, line: usize) -> EvalResult<&'a str> {
    match v {
        Value::Str(s) => Ok(s.as_str()),
        other => Err(err(
            path,
            line,
            "TypeError",
            format!("{fn_name}() argument must be str, not {}", other.type_name()),
        )),
    }
}

fn float_to_int(x: f64, path: &str, line: usize) -> EvalResult<Value> {
    if x.is_nan() {
        return Err(err(path, line, "ValueError", "cannot convert float NaN to integer"));
    }
    if x.is_infinite() {
        return Err(err(path, line, "OverflowError", "cannot convert float infinity to integer"));
    }
    if x < i64::MIN as f64 || x >= -(i64::MIN as f64) {
        return Err(err(path, line, "OverflowError", "float value out of int range"));
    }
    Ok(Value::Int(x as i64))
}

// ---------------------------------------------------------------------------
// JSON parser and serializer (RFC 8259)
// ---------------------------------------------------------------------------

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    path: &'a str,
    line: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str, path: &'a str, line: usize) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
            path,
            line,
        }
    }

    fn fail<T>(&self, msg: impl Into<String>) -> EvalResult<T> {
        Err(err(self.path, self.line, "ValueError", msg))
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_value(&mut self, depth: usize) -> EvalResult<Value> {
        if depth > MAX_JSON_DEPTH {
            return self.fail("JSON nesting depth exceeded");
        }
        self.skip_ws();
        match self.peek() {
            Some(b'n') => self.parse_literal(b"null", Value::None),
            Some(b't') => self.parse_literal(b"true", Value::Bool(true)),
            Some(b'f') => self.parse_literal(b"false", Value::Bool(false)),
            Some(b'"') => self.parse_string().map(Value::Str),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(_) => self.fail(format!("Invalid JSON value at position {}", self.pos)),
            None => self.fail("Unexpected end of JSON input"),
        }
    }

    fn parse_literal(&mut self, expected: &[u8], val: Value) -> EvalResult<Value> {
        if self.bytes.get(self.pos..self.pos + expected.len()) == Some(expected) {
            self.pos += expected.len();
            Ok(val)
        } else {
            self.fail(format!("Invalid JSON literal at position {}", self.pos))
        }
    }

    fn parse_hex4(&mut self) -> EvalResult<u16> {
        let mut val = 0u16;
        for _ in 0..4 {
            let Some(b) = self.bump() else {
                return self.fail("Truncated \\u escape in JSON string");
            };
            let d = (b as char)
                .to_digit(16)
                .ok_or_else(|| err(self.path, self.line, "ValueError", "Invalid \\uXXXX escape in JSON string"))?;
            val = val * 16 + d as u16;
        }
        Ok(val)
    }

    fn parse_string(&mut self) -> EvalResult<String> {
        self.bump(); // opening '"'
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b < 0x20 {
                return self.fail(format!("Unescaped control character in JSON string at position {}", self.pos));
            }
            if b == b'\\' {
                self.pos += 1;
                let Some(esc) = self.bump() else {
                    return self.fail("Unterminated escape sequence in JSON string");
                };
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0c'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let first = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&first) {
                            if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                return self.fail("Invalid UTF-16 high surrogate in JSON string");
                            }
                            self.pos += 2;
                            let second = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&second) {
                                return self.fail("Invalid UTF-16 low surrogate in JSON string");
                            }
                            let cp = 0x10000
                                + (((first as u32 - 0xD800) << 10) | (second as u32 - 0xDC00));
                            let ch = char::from_u32(cp)
                                .ok_or_else(|| err(self.path, self.line, "ValueError", "Invalid Unicode scalar value"))?;
                            out.push(ch);
                        } else if (0xDC00..=0xDFFF).contains(&first) {
                            return self.fail("Unexpected UTF-16 low surrogate in JSON string");
                        } else {
                            let ch = char::from_u32(first as u32)
                                .ok_or_else(|| err(self.path, self.line, "ValueError", "Invalid Unicode scalar value"))?;
                            out.push(ch);
                        }
                    }
                    _ => return self.fail(format!("Invalid escape '\\{}' in JSON string", esc as char)),
                }
                continue;
            }
            if b < 0x80 {
                out.push(b as char);
                self.pos += 1;
            } else {
                let s = core::str::from_utf8(&self.bytes[self.pos..])
                    .map_err(|_| err(self.path, self.line, "ValueError", "Invalid UTF-8 in JSON string"))?;
                let ch = s.chars().next().unwrap();
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        self.fail("Unterminated JSON string")
    }

    fn parse_number(&mut self) -> EvalResult<Value> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
            }
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return self.fail(format!("Invalid JSON number at position {start}")),
        }
        let mut is_float = false;
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            let frac_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return self.fail(format!("Invalid JSON number fraction at position {start}"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return self.fail(format!("Invalid JSON number exponent at position {start}"));
            }
        }
        let raw = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| err(self.path, self.line, "ValueError", "Invalid JSON number"))?;
        if !is_float {
            if let Ok(n) = raw.parse::<i64>() {
                return Ok(Value::Int(n));
            }
        }
        let f = raw
            .parse::<f64>()
            .map_err(|_| err(self.path, self.line, "ValueError", format!("Invalid JSON number '{raw}'")))?;
        if !f.is_finite() {
            return self.fail(format!("JSON number out of range '{raw}'"));
        }
        Ok(Value::Float(f))
    }

    fn parse_array(&mut self, depth: usize) -> EvalResult<Value> {
        self.bump(); // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::List(Rc::new(RefCell::new(items))));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b']') => return Ok(Value::List(Rc::new(RefCell::new(items)))),
                _ => return self.fail(format!("Expected ',' or ']' in JSON array at position {}", self.pos)),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> EvalResult<Value> {
        self.bump(); // '{'
        let mut entries: Vec<(Value, Value)> = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Dict(Rc::new(RefCell::new(entries))));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return self.fail(format!("Expected string key in JSON object at position {}", self.pos));
            }
            let key = Value::Str(self.parse_string()?);
            self.skip_ws();
            if self.bump() != Some(b':') {
                return self.fail(format!("Expected ':' in JSON object at position {}", self.pos));
            }
            let val = self.parse_value(depth)?;
            if let Some((_, slot)) = entries.iter_mut().find(|(k, _)| match (k, &key) {
                (Value::Str(a), Value::Str(b)) => a == b,
                _ => false,
            }) {
                *slot = val;
            } else {
                entries.push((key, val));
            }
            self.skip_ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b'}') => return Ok(Value::Dict(Rc::new(RefCell::new(entries)))),
                _ => return self.fail(format!("Expected ',' or '}}' in JSON object at position {}", self.pos)),
            }
        }
    }
}

pub fn json_loads(input: &str, path: &str, line: usize) -> EvalResult<Value> {
    let mut parser = JsonParser::new(input, path, line);
    let value = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(err(
            path,
            line,
            "ValueError",
            format!("Extra data in JSON at position {}", parser.pos),
        ));
    }
    Ok(value)
}

fn push_json_str(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

pub fn json_dumps(val: &Value, out: &mut String, depth: usize, path: &str, line: usize) -> EvalResult<()> {
    if depth > MAX_JSON_DEPTH {
        return Err(err(path, line, "ValueError", "Circular reference or max depth exceeded in JSON"));
    }
    match val {
        Value::None => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Int(i) => out.push_str(&format!("{i}")),
        Value::Float(f) => {
            if !f.is_finite() {
                return Err(err(path, line, "ValueError", "Out of range float values are not JSON compliant"));
            }
            out.push_str(&format_float_py(*f));
        }
        Value::Str(s) => push_json_str(s, out),
        Value::List(xs) => {
            out.push('[');
            let list = xs.borrow();
            for (i, item) in list.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                json_dumps(item, out, depth + 1, path, line)?;
            }
            out.push(']');
        }
        Value::Tuple(xs) => {
            out.push('[');
            for (i, item) in xs.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                json_dumps(item, out, depth + 1, path, line)?;
            }
            out.push(']');
        }
        Value::Dict(d) => {
            out.push('{');
            let map = d.borrow();
            for (i, (k, v)) in map.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                match k {
                    Value::Str(ks) => push_json_str(ks, out),
                    Value::None => out.push_str("\"null\""),
                    Value::Bool(true) => out.push_str("\"true\""),
                    Value::Bool(false) => out.push_str("\"false\""),
                    Value::Int(n) => out.push_str(&format!("\"{n}\"")),
                    Value::Float(f) => {
                        if !f.is_finite() {
                            return Err(err(path, line, "ValueError", "Out of range float values are not JSON compliant"));
                        }
                        out.push('"');
                        out.push_str(&format_float_py(*f));
                        out.push('"');
                    }
                    other => {
                        return Err(err(
                            path,
                            line,
                            "TypeError",
                            format!("keys must be str, int, float, bool or None, not {}", other.type_name()),
                        ));
                    }
                }
                out.push_str(": ");
                json_dumps(v, out, depth + 1, path, line)?;
            }
            out.push('}');
        }
        other => {
            return Err(err(
                path,
                line,
                "TypeError",
                format!("Object of type {} is not JSON serializable", other.type_name()),
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// HTTP/1.1 server
// ---------------------------------------------------------------------------

fn status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "OK",
    }
}

fn parse_request_line(raw: &[u8]) -> Option<(String, String)> {
    let text = core::str::from_utf8(raw).ok()?;
    let first_line = text.lines().next()?.trim_end_matches('\r');
    let mut parts = first_line.split_ascii_whitespace();
    let method = parts.next()?;
    let path = parts.next()?;
    Some((method.to_string(), path.to_string()))
}

fn http_serve(
    interp: &mut Interpreter,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    host: &mut dyn Host,
    line: usize,
) -> EvalResult<Value> {
    let err_path = interp.current_path().to_string();
    let mut max_requests_kw: Option<Value> = None;
    for (k, v) in kwargs {
        if k == "max_requests" {
            max_requests_kw = Some(v);
        } else {
            return Err(err(
                &err_path,
                line,
                "TypeError",
                format!("'{k}' is an invalid keyword argument for serve()"),
            ));
        }
    }
    expect_arity("serve", &args, 2, 3, &err_path, line)?;
    let port_i = as_int_or_bool(&args[0]).ok_or_else(|| {
        err(&err_path, line, "TypeError", "serve() port must be an integer")
    })?;
    if !(1..=65535).contains(&port_i) {
        return Err(err(&err_path, line, "ValueError", "port must be between 1 and 65535"));
    }
    let handler = args[1].clone();
    if !matches!(
        handler,
        Value::Function(_) | Value::Builtin(_) | Value::BoundMethod { .. } | Value::TypeObj(_)
    ) {
        return Err(err(
            &err_path,
            line,
            "TypeError",
            format!("'{}' object is not callable", handler.type_name()),
        ));
    }
    let max_requests_val = match (args.get(2), max_requests_kw) {
        (Some(_), Some(_)) => {
            return Err(err(
                &err_path,
                line,
                "TypeError",
                "serve() got multiple values for argument 'max_requests'",
            ));
        }
        (Some(v), None) => Some(v.clone()),
        (None, Some(v)) => Some(v),
        (None, None) => None,
    };
    let max_requests = match max_requests_val {
        None => 0usize,
        Some(v) => {
            let n = as_int_or_bool(&v).ok_or_else(|| {
                err(&err_path, line, "TypeError", "serve() max_requests must be an integer")
            })?;
            if n < 0 {
                return Err(err(&err_path, line, "ValueError", "max_requests must be non-negative"));
            }
            n as usize
        }
    };

    host.net_listen(port_i as u16)
        .map_err(|e| err(&err_path, line, "OSError", format!("cannot listen on port {port_i}: {e}")))?;

    let mut served = 0usize;
    loop {
        let Some(conn) = host.net_accept(HTTP_ACCEPT_TIMEOUT_MS) else {
            continue;
        };
        let mut data = Vec::new();
        let mut buf = [0u8; 1024];
        while !data.windows(4).any(|w| w == b"\r\n\r\n")
            && !data.windows(2).any(|w| w == b"\n\n")
            && data.len() < MAX_HTTP_HEADER_BYTES
        {
            match host.net_read(conn, &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => data.extend_from_slice(&buf[..n]),
            }
        }
        let Some((method, req_path)) = parse_request_line(&data) else {
            host.net_close(conn);
            continue;
        };
        let resp_val = match interp.call_value(
            handler.clone(),
            vec![Value::Str(method), Value::Str(req_path)],
            Vec::new(),
            host,
            line,
        ) {
            Ok(v) => v,
            Err(sig) => {
                host.net_close(conn);
                return Err(sig);
            }
        };
        let (status, content_type, body) = match resp_val {
            Value::Str(body) => (200u16, "text/plain; charset=utf-8".to_string(), body),
            Value::Tuple(items) if items.len() == 3 => {
                let status_i = match as_int_or_bool(&items[0]) {
                    Some(n) => n,
                    None => {
                        host.net_close(conn);
                        return Err(err(&err_path, line, "TypeError", "HTTP status code must be an integer"));
                    }
                };
                if !(100..=599).contains(&status_i) {
                    host.net_close(conn);
                    return Err(err(&err_path, line, "ValueError", "HTTP status code must be between 100 and 599"));
                }
                let ct = match &items[1] {
                    Value::Str(s) => s.clone(),
                    other => {
                        host.net_close(conn);
                        return Err(err(
                            &err_path,
                            line,
                            "TypeError",
                            format!("HTTP content type must be str, not {}", other.type_name()),
                        ));
                    }
                };
                let body = match &items[2] {
                    Value::Str(s) => s.clone(),
                    other => {
                        host.net_close(conn);
                        return Err(err(
                            &err_path,
                            line,
                            "TypeError",
                            format!("HTTP body must be str, not {}", other.type_name()),
                        ));
                    }
                };
                (status_i as u16, ct, body)
            }
            other => {
                host.net_close(conn);
                return Err(err(
                    &err_path,
                    line,
                    "TypeError",
                    format!(
                        "HTTP handler must return str or (status, content_type, body), not {}",
                        other.type_name()
                    ),
                ));
            }
        };
        let reason = status_reason(status);
        let head = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = host.net_write(conn, head.as_bytes()).and_then(|()| host.net_write(conn, body.as_bytes()));
        host.net_close(conn);
        served += 1;
        if max_requests > 0 && served >= max_requests {
            break;
        }
    }
    Ok(Value::None)
}
