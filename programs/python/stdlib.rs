//! Native built-in standard library modules for the vibeOS Python 3 interpreter (`no_std` + `alloc`).

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::eval::{
    as_float, as_int_or_bool, compare_values, dict_set, ensure_hashable, err, expect_arity,
    format_float_py, maths, no_kwargs, values_equal, BuiltinFn, EvalResult, Host, Interpreter,
    ModuleObj, RuntimeError, Scope, Signal, UiEvent, Value, WindowObj,
};

const MAX_JSON_DEPTH: usize = 64;
const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const MAX_HTTP_BODY_BYTES: usize = 16 * 1024 * 1024;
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
    OsPathBasename,
    OsPathDirname,
    OsPathSplitext,
    // csv
    CsvReader,
    CsvFormatRow,
    CsvDumps,
    // re
    ReSearch,
    ReMatch,
    ReFindall,
    ReSub,
    // http
    HttpServe,
    HttpGet,
    HttpPost,
    HttpJsonResponse,
    HttpHtmlResponse,
    HttpParseQuery,
    // random
    RandomRandom,
    RandomRandint,
    RandomChoice,
    RandomShuffle,
    // ui
    UiWindow,
    // datetime
    DatetimeNow,
    DatetimeToday,
    // vibeos
    VibeosDate,
    VibeosMemory,
    VibeosClipboard,
    VibeosCopy,
    // collections
    CollectionsCounter,
    CollectionsMostCommon,
    // itertools
    ItertoolsChain,
    ItertoolsIslice,
    ItertoolsRepeat,
    ItertoolsProduct,
    // db
    DbCreateTable,
    DbInsert,
    DbSelect,
    DbUpdate,
    DbDelete,
    DbTables,
    // hashlib
    HashlibSha256,
    // base64
    Base64B64Encode,
    Base64B64Decode,
    // urllib.parse
    UrllibParseQuote,
    UrllibParseUnquote,
    UrllibParseUrlencode,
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
            StdlibFn::OsPathBasename => "basename",
            StdlibFn::OsPathDirname => "dirname",
            StdlibFn::OsPathSplitext => "splitext",
            StdlibFn::CsvReader => "reader",
            StdlibFn::CsvFormatRow => "format_row",
            StdlibFn::CsvDumps => "dumps",
            StdlibFn::ReSearch => "search",
            StdlibFn::ReMatch => "match",
            StdlibFn::ReFindall => "findall",
            StdlibFn::ReSub => "sub",
            StdlibFn::HttpServe => "serve",
            StdlibFn::HttpGet => "get",
            StdlibFn::HttpPost => "post",
            StdlibFn::HttpJsonResponse => "json_response",
            StdlibFn::HttpHtmlResponse => "html_response",
            StdlibFn::HttpParseQuery => "parse_query",
            StdlibFn::RandomRandom => "random",
            StdlibFn::RandomRandint => "randint",
            StdlibFn::RandomChoice => "choice",
            StdlibFn::RandomShuffle => "shuffle",
            StdlibFn::UiWindow => "window",
            StdlibFn::DatetimeNow => "now",
            StdlibFn::DatetimeToday => "today",
            StdlibFn::VibeosDate => "date",
            StdlibFn::VibeosMemory => "memory",
            StdlibFn::VibeosClipboard => "clipboard",
            StdlibFn::VibeosCopy => "copy",
            StdlibFn::CollectionsCounter => "Counter",
            StdlibFn::CollectionsMostCommon => "most_common",
            StdlibFn::ItertoolsChain => "chain",
            StdlibFn::ItertoolsIslice => "islice",
            StdlibFn::ItertoolsRepeat => "repeat",
            StdlibFn::ItertoolsProduct => "product",
            StdlibFn::DbCreateTable => "create_table",
            StdlibFn::DbInsert => "insert",
            StdlibFn::DbSelect => "select",
            StdlibFn::DbUpdate => "update",
            StdlibFn::DbDelete => "delete",
            StdlibFn::DbTables => "tables",
            StdlibFn::HashlibSha256 => "sha256",
            StdlibFn::Base64B64Encode => "b64encode",
            StdlibFn::Base64B64Decode => "b64decode",
            StdlibFn::UrllibParseQuote => "quote",
            StdlibFn::UrllibParseUnquote => "unquote",
            StdlibFn::UrllibParseUrlencode => "urlencode",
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
                s.set_local("basename", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::OsPathBasename)));
                s.set_local("dirname", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::OsPathDirname)));
                s.set_local("splitext", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::OsPathSplitext)));
            }
            "csv" => {
                s.set_local("reader", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::CsvReader)));
                s.set_local("format_row", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::CsvFormatRow)));
                s.set_local("dumps", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::CsvDumps)));
            }
            "re" => {
                s.set_local("search", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::ReSearch)));
                s.set_local("match", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::ReMatch)));
                s.set_local("findall", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::ReFindall)));
                s.set_local("sub", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::ReSub)));
            }
            "os" => {
                let path_mod = build_builtin_module("os.path", argv).expect("os.path builtin");
                s.set_local("mkdir", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::OsMkdir)));
                s.set_local("path", path_mod);
            }
            "http" => {
                s.set_local("serve", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::HttpServe)));
                s.set_local("get", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::HttpGet)));
                s.set_local("post", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::HttpPost)));
                s.set_local(
                    "json_response",
                    Value::Builtin(BuiltinFn::Stdlib(StdlibFn::HttpJsonResponse)),
                );
                s.set_local(
                    "html_response",
                    Value::Builtin(BuiltinFn::Stdlib(StdlibFn::HttpHtmlResponse)),
                );
                s.set_local(
                    "parse_query",
                    Value::Builtin(BuiltinFn::Stdlib(StdlibFn::HttpParseQuery)),
                );
            }
            "random" => {
                s.set_local("random", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::RandomRandom)));
                s.set_local("randint", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::RandomRandint)));
                s.set_local("choice", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::RandomChoice)));
                s.set_local("shuffle", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::RandomShuffle)));
            }
            "ui" => {
                s.set_local("window", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::UiWindow)));
            }
            "datetime" => {
                s.set_local("now", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::DatetimeNow)));
                s.set_local("today", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::DatetimeToday)));
            }
            "vibeos" => {
                s.set_local("date", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::VibeosDate)));
                s.set_local("memory", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::VibeosMemory)));
                s.set_local("clipboard", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::VibeosClipboard)));
                s.set_local("copy", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::VibeosCopy)));
            }
            "collections" => {
                s.set_local("Counter", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::CollectionsCounter)));
                s.set_local("most_common", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::CollectionsMostCommon)));
            }
            "itertools" => {
                s.set_local("chain", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::ItertoolsChain)));
                s.set_local("islice", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::ItertoolsIslice)));
                s.set_local("repeat", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::ItertoolsRepeat)));
                s.set_local("product", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::ItertoolsProduct)));
            }
            "db" => {
                s.set_local("create_table", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::DbCreateTable)));
                s.set_local("insert", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::DbInsert)));
                s.set_local("select", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::DbSelect)));
                s.set_local("update", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::DbUpdate)));
                s.set_local("delete", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::DbDelete)));
                s.set_local("tables", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::DbTables)));
            }
            "hashlib" => {
                s.set_local("sha256", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::HashlibSha256)));
            }
            "base64" => {
                s.set_local("b64encode", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::Base64B64Encode)));
                s.set_local("b64decode", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::Base64B64Decode)));
            }
            "urllib.parse" => {
                s.set_local("quote", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::UrllibParseQuote)));
                s.set_local("unquote", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::UrllibParseUnquote)));
                s.set_local("urlencode", Value::Builtin(BuiltinFn::Stdlib(StdlibFn::UrllibParseUrlencode)));
            }
            "urllib" => {
                let parse_mod = build_builtin_module("urllib.parse", argv).expect("urllib.parse builtin");
                s.set_local("parse", parse_mod);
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
        StdlibFn::OsPathBasename => {
            no_kwargs("basename", &kwargs, path, line)?;
            expect_arity("basename", &args, 1, 1, path, line)?;
            let p = need_str("basename", &args[0], path, line)?;
            let base = match p.rfind('/') {
                Some(i) => &p[i + 1..],
                None => p,
            };
            Ok(Value::Str(base.to_string()))
        }
        StdlibFn::OsPathDirname => {
            no_kwargs("dirname", &kwargs, path, line)?;
            expect_arity("dirname", &args, 1, 1, path, line)?;
            let p = need_str("dirname", &args[0], path, line)?;
            let dir = match p.rfind('/') {
                None => "",
                Some(i) => {
                    let trimmed = p[..i].trim_end_matches('/');
                    if trimmed.is_empty() { "/" } else { trimmed }
                }
            };
            Ok(Value::Str(dir.to_string()))
        }
        StdlibFn::OsPathSplitext => {
            no_kwargs("splitext", &kwargs, path, line)?;
            expect_arity("splitext", &args, 1, 1, path, line)?;
            let p = need_str("splitext", &args[0], path, line)?;
            let base = match p.rfind('/') {
                Some(i) => i + 1,
                None => 0,
            };
            let filename = &p[base..];
            let (root, ext) = match filename.rfind('.') {
                Some(dot_rel) if filename[..dot_rel].chars().any(|c| c != '.') => {
                    (&p[..base + dot_rel], &p[base + dot_rel..])
                }
                _ => (p, ""),
            };
            Ok(Value::Tuple(vec![
                Value::Str(root.to_string()),
                Value::Str(ext.to_string()),
            ]))
        }
        StdlibFn::CsvReader => {
            no_kwargs("reader", &kwargs, path, line)?;
            expect_arity("reader", &args, 1, 1, path, line)?;
            let lines = interp.to_iter_vec(&args[0], host, line)?;
            let mut rows = Vec::with_capacity(lines.len());
            for item in lines {
                let s = need_str("reader", &item, path, line)?;
                let trimmed = s.trim_end_matches(|c| c == '\r' || c == '\n');
                let fields = parse_csv_line(trimmed)
                    .into_iter()
                    .map(Value::Str)
                    .collect();
                rows.push(Value::List(Rc::new(RefCell::new(fields))));
            }
            Ok(Value::List(Rc::new(RefCell::new(rows))))
        }
        StdlibFn::CsvFormatRow => {
            no_kwargs("format_row", &kwargs, path, line)?;
            expect_arity("format_row", &args, 1, 1, path, line)?;
            let row = interp.to_iter_vec(&args[0], host, line)?;
            let formatted = format_csv_row(interp, &row, host, line)?;
            Ok(Value::Str(formatted))
        }
        StdlibFn::CsvDumps => {
            no_kwargs("dumps", &kwargs, path, line)?;
            expect_arity("dumps", &args, 1, 1, path, line)?;
            let rows = interp.to_iter_vec(&args[0], host, line)?;
            let mut out = Vec::with_capacity(rows.len());
            for row_val in rows {
                let row = interp.to_iter_vec(&row_val, host, line)?;
                out.push(format_csv_row(interp, &row, host, line)?);
            }
            Ok(Value::Str(out.join("\n")))
        }
        StdlibFn::ReSearch => {
            no_kwargs("search", &kwargs, path, line)?;
            expect_arity("search", &args, 2, 2, path, line)?;
            let pat = need_str("search", &args[0], path, line)?;
            let text = need_str("search", &args[1], path, line)?;
            let re = Regex::compile(pat).map_err(|m| err(path, line, "ValueError", m))?;
            let chars: Vec<char> = text.chars().collect();
            for start in 0..=chars.len() {
                if let Some(end) = re.match_at(&chars, start) {
                    let s: String = chars[start..end].iter().collect();
                    return Ok(Value::Str(s));
                }
            }
            Ok(Value::None)
        }
        StdlibFn::ReMatch => {
            no_kwargs("match", &kwargs, path, line)?;
            expect_arity("match", &args, 2, 2, path, line)?;
            let pat = need_str("match", &args[0], path, line)?;
            let text = need_str("match", &args[1], path, line)?;
            let re = Regex::compile(pat).map_err(|m| err(path, line, "ValueError", m))?;
            let chars: Vec<char> = text.chars().collect();
            match re.match_at(&chars, 0) {
                Some(end) => {
                    let s: String = chars[..end].iter().collect();
                    Ok(Value::Str(s))
                }
                None => Ok(Value::None),
            }
        }
        StdlibFn::ReFindall => {
            no_kwargs("findall", &kwargs, path, line)?;
            expect_arity("findall", &args, 2, 2, path, line)?;
            let pat = need_str("findall", &args[0], path, line)?;
            let text = need_str("findall", &args[1], path, line)?;
            let re = Regex::compile(pat).map_err(|m| err(path, line, "ValueError", m))?;
            let chars: Vec<char> = text.chars().collect();
            let mut out = Vec::new();
            let mut pos = 0usize;
            while pos <= chars.len() {
                if let Some(end) = re.match_at(&chars, pos) {
                    let s: String = chars[pos..end].iter().collect();
                    out.push(Value::Str(s));
                    if end > pos {
                        pos = end;
                    } else if pos == chars.len() {
                        break;
                    } else {
                        pos += 1;
                    }
                } else {
                    pos += 1;
                }
            }
            Ok(Value::List(Rc::new(RefCell::new(out))))
        }
        StdlibFn::ReSub => {
            no_kwargs("sub", &kwargs, path, line)?;
            expect_arity("sub", &args, 3, 3, path, line)?;
            let pat = need_str("sub", &args[0], path, line)?;
            let repl = need_str("sub", &args[1], path, line)?;
            let text = need_str("sub", &args[2], path, line)?;
            let re = Regex::compile(pat).map_err(|m| err(path, line, "ValueError", m))?;
            let chars: Vec<char> = text.chars().collect();
            let mut out = String::new();
            let mut pos = 0usize;
            while pos <= chars.len() {
                if let Some(end) = re.match_at(&chars, pos) {
                    out.push_str(repl);
                    if end > pos {
                        pos = end;
                    } else if pos == chars.len() {
                        break;
                    } else {
                        out.push(chars[pos]);
                        pos += 1;
                    }
                } else if pos < chars.len() {
                    out.push(chars[pos]);
                    pos += 1;
                } else {
                    break;
                }
            }
            Ok(Value::Str(out))
        }
        StdlibFn::HttpServe => http_serve(interp, args, kwargs, host, line),
        StdlibFn::HttpGet => http_get(interp, args, kwargs, host, line),
        StdlibFn::HttpPost => http_post(interp, args, kwargs, host, line),
        StdlibFn::HttpJsonResponse => http_json_response(interp, args, kwargs, line),
        StdlibFn::HttpHtmlResponse => http_html_response(interp, args, kwargs, line),
        StdlibFn::HttpParseQuery => http_parse_query(interp, args, kwargs, line),
        StdlibFn::RandomRandom => {
            no_kwargs("random", &kwargs, path, line)?;
            expect_arity("random", &args, 0, 0, path, line)?;
            let bits = host.random_u64() & ((1u64 << 53) - 1);
            Ok(Value::Float((bits as f64) / ((1u64 << 53) as f64)))
        }
        StdlibFn::RandomRandint => {
            no_kwargs("randint", &kwargs, path, line)?;
            expect_arity("randint", &args, 2, 2, path, line)?;
            let a = need_int("randint", &args[0], path, line)?;
            let b = need_int("randint", &args[1], path, line)?;
            if a > b {
                return Err(err(path, line, "ValueError", "empty range for randrange()"));
            }
            let span = (b as i128 - a as i128) as u128 + 1;
            let offset = rand_below(host, span);
            Ok(Value::Int((a as i128 + offset as i128) as i64))
        }
        StdlibFn::RandomChoice => {
            no_kwargs("choice", &kwargs, path, line)?;
            expect_arity("choice", &args, 1, 1, path, line)?;
            match &args[0] {
                Value::List(xs) => {
                    let list = xs.borrow();
                    if list.is_empty() {
                        return Err(err(path, line, "IndexError", "Cannot choose from an empty sequence"));
                    }
                    let idx = rand_below(host, list.len() as u128) as usize;
                    Ok(list[idx].clone())
                }
                Value::Tuple(xs) => {
                    if xs.is_empty() {
                        return Err(err(path, line, "IndexError", "Cannot choose from an empty sequence"));
                    }
                    let idx = rand_below(host, xs.len() as u128) as usize;
                    Ok(xs[idx].clone())
                }
                Value::Str(s) => {
                    let len = s.chars().count();
                    if len == 0 {
                        return Err(err(path, line, "IndexError", "Cannot choose from an empty sequence"));
                    }
                    let idx = rand_below(host, len as u128) as usize;
                    Ok(Value::Str(s.chars().nth(idx).unwrap().to_string()))
                }
                other => Err(err(
                    path,
                    line,
                    "TypeError",
                    format!("choice() argument must be a list, tuple, or str, not {}", other.type_name()),
                )),
            }
        }
        StdlibFn::RandomShuffle => {
            no_kwargs("shuffle", &kwargs, path, line)?;
            expect_arity("shuffle", &args, 1, 1, path, line)?;
            match &args[0] {
                Value::List(xs) => {
                    let mut list = xs.borrow_mut();
                    let len = list.len();
                    if len > 1 {
                        for i in (1..len).rev() {
                            let j = rand_below(host, (i + 1) as u128) as usize;
                            list.swap(i, j);
                        }
                    }
                    Ok(Value::None)
                }
                other => Err(err(
                    path,
                    line,
                    "TypeError",
                    format!("shuffle() argument must be a list, not {}", other.type_name()),
                )),
            }
        }
        StdlibFn::UiWindow => {
            no_kwargs("window", &kwargs, path, line)?;
            expect_arity("window", &args, 3, 3, path, line)?;
            let title = need_str("window", &args[0], path, line)?;
            let width = need_i32("window", &args[1], path, line)?;
            let height = need_i32("window", &args[2], path, line)?;
            let id = host
                .ui_open(title, width, height)
                .map_err(|e| err(path, line, "RuntimeError", e))?;
            Ok(Value::Window(Rc::new(RefCell::new(WindowObj {
                id,
                title: title.to_string(),
                width,
                height,
                closed: false,
            }))))
        }
        StdlibFn::DatetimeNow => {
            no_kwargs("now", &kwargs, path, line)?;
            expect_arity("now", &args, 0, 0, path, line)?;
            Ok(date_dict(host))
        }
        StdlibFn::DatetimeToday => {
            no_kwargs("today", &kwargs, path, line)?;
            expect_arity("today", &args, 0, 0, path, line)?;
            let (year, month, day, _, _, _) = host.local_date();
            Ok(Value::Str(format!("{year:04}-{month:02}-{day:02}")))
        }
        StdlibFn::VibeosDate => {
            no_kwargs("date", &kwargs, path, line)?;
            expect_arity("date", &args, 0, 0, path, line)?;
            Ok(date_dict(host))
        }
        StdlibFn::VibeosMemory => {
            no_kwargs("memory", &kwargs, path, line)?;
            expect_arity("memory", &args, 0, 0, path, line)?;
            let free = i64::try_from(host.memory_free()).unwrap_or(i64::MAX);
            Ok(Value::Int(free))
        }
        StdlibFn::VibeosClipboard => {
            no_kwargs("clipboard", &kwargs, path, line)?;
            expect_arity("clipboard", &args, 0, 0, path, line)?;
            Ok(Value::Str(host.clipboard_get()))
        }
        StdlibFn::VibeosCopy => {
            no_kwargs("copy", &kwargs, path, line)?;
            expect_arity("copy", &args, 1, 1, path, line)?;
            let text = need_str("copy", &args[0], path, line)?;
            host.clipboard_set(text);
            Ok(Value::None)
        }
        StdlibFn::HashlibSha256 => {
            no_kwargs("sha256", &kwargs, path, line)?;
            expect_arity("sha256", &args, 1, 1, path, line)?;
            let data = need_str("sha256", &args[0], path, line)?;
            let digest = crate::hash::sha256(data.as_bytes());
            Ok(Value::Str(hex_encode(&digest)))
        }
        StdlibFn::Base64B64Encode => {
            no_kwargs("b64encode", &kwargs, path, line)?;
            expect_arity("b64encode", &args, 1, 1, path, line)?;
            let data = need_str("b64encode", &args[0], path, line)?;
            Ok(Value::Str(base64_encode(data.as_bytes())))
        }
        StdlibFn::Base64B64Decode => {
            no_kwargs("b64decode", &kwargs, path, line)?;
            expect_arity("b64decode", &args, 1, 1, path, line)?;
            let text = need_str("b64decode", &args[0], path, line)?;
            let bytes = base64_decode(text.as_bytes())
                .map_err(|msg| err(path, line, "ValueError", msg))?;
            let s = String::from_utf8(bytes)
                .map_err(|_| err(path, line, "ValueError", "invalid UTF-8 in decoded Base64 data"))?;
            Ok(Value::Str(s))
        }
        StdlibFn::UrllibParseQuote => {
            no_kwargs("quote", &kwargs, path, line)?;
            expect_arity("quote", &args, 1, 1, path, line)?;
            let text = need_str("quote", &args[0], path, line)?;
            Ok(Value::Str(url_quote(text)))
        }
        StdlibFn::UrllibParseUnquote => {
            no_kwargs("unquote", &kwargs, path, line)?;
            expect_arity("unquote", &args, 1, 1, path, line)?;
            let text = need_str("unquote", &args[0], path, line)?;
            Ok(Value::Str(url_unquote(text)))
        }
        StdlibFn::UrllibParseUrlencode => {
            no_kwargs("urlencode", &kwargs, path, line)?;
            expect_arity("urlencode", &args, 1, 1, path, line)?;
            let Value::Dict(d) = &args[0] else {
                return Err(err(
                    path,
                    line,
                    "TypeError",
                    format!("urlencode() argument must be dict, not {}", args[0].type_name()),
                ));
            };
            let entries = d.borrow().clone();
            let mut out = String::new();
            for (i, (k, v)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push('&');
                }
                let ks = crate::eval::value_to_str(k);
                let vs = crate::eval::value_to_str(v);
                out.push_str(&url_quote(&ks));
                out.push('=');
                out.push_str(&url_quote(&vs));
            }
            Ok(Value::Str(out))
        }
        StdlibFn::CollectionsCounter => {
            no_kwargs("Counter", &kwargs, path, line)?;
            expect_arity("Counter", &args, 0, 1, path, line)?;
            let mut entries: Vec<(Value, Value)> = Vec::new();
            match args.first() {
                None | Some(Value::None) => {}
                Some(Value::Dict(d)) => {
                    for (k, v) in d.borrow().iter() {
                        ensure_hashable(k, path, line)?;
                        dict_set(&mut entries, k.clone(), v.clone());
                    }
                }
                Some(iterable) => {
                    let items = interp.to_iter_vec(iterable, host, line)?;
                    for item in items {
                        ensure_hashable(&item, path, line)?;
                        if let Some((_, count)) = entries.iter_mut().find(|(k, _)| values_equal(k, &item)) {
                            let cur = as_int_or_bool(count).ok_or_else(|| {
                                err(path, line, "TypeError", "Counter count must be an integer")
                            })?;
                            *count = Value::Int(cur + 1);
                        } else {
                            entries.push((item, Value::Int(1)));
                        }
                    }
                }
            }
            Ok(Value::Dict(Rc::new(RefCell::new(entries))))
        }
        StdlibFn::CollectionsMostCommon => {
            no_kwargs("most_common", &kwargs, path, line)?;
            expect_arity("most_common", &args, 1, 2, path, line)?;
            let Value::Dict(d) = &args[0] else {
                return Err(err(
                    path,
                    line,
                    "TypeError",
                    format!("most_common() argument must be dict, not {}", args[0].type_name()),
                ));
            };
            let limit = match args.get(1) {
                None | Some(Value::None) => None,
                Some(v) => Some(need_int("most_common", v, path, line)?),
            };
            let mut entries = d.borrow().clone();
            let mut cmp_err: Option<Signal> = None;
            entries.sort_by(|a, b| {
                if cmp_err.is_some() {
                    return core::cmp::Ordering::Equal;
                }
                match compare_values(&b.1, &a.1, path, line) {
                    Ok(Some(ord)) => ord,
                    Ok(None) => core::cmp::Ordering::Equal,
                    Err(s) => {
                        cmp_err = Some(s);
                        core::cmp::Ordering::Equal
                    }
                }
            });
            if let Some(s) = cmp_err {
                return Err(s);
            }
            if let Some(n) = limit {
                let keep = if n <= 0 {
                    0
                } else {
                    usize::try_from(n).unwrap_or(entries.len()).min(entries.len())
                };
                entries.truncate(keep);
            }
            let out = entries
                .into_iter()
                .map(|(k, v)| Value::Tuple(vec![k, v]))
                .collect();
            Ok(Value::List(Rc::new(RefCell::new(out))))
        }
        StdlibFn::ItertoolsChain => {
            no_kwargs("chain", &kwargs, path, line)?;
            let mut out = Vec::new();
            for arg in &args {
                out.extend(interp.to_iter_vec(arg, host, line)?);
            }
            Ok(Value::List(Rc::new(RefCell::new(out))))
        }
        StdlibFn::ItertoolsIslice => {
            no_kwargs("islice", &kwargs, path, line)?;
            expect_arity("islice", &args, 2, 4, path, line)?;
            let (start, stop, step) = if args.len() == 2 {
                (0usize, opt_nonneg_usize("islice", &args[1], path, line)?, 1usize)
            } else {
                let s = opt_nonneg_usize("islice", &args[1], path, line)?.unwrap_or(0);
                let e = opt_nonneg_usize("islice", &args[2], path, line)?;
                let st = match args.get(3) {
                    None | Some(Value::None) => 1usize,
                    Some(v) => {
                        let raw = need_int("islice", v, path, line)?;
                        if raw <= 0 {
                            return Err(err(
                                path,
                                line,
                                "ValueError",
                                "Step for islice() must be a positive integer or None.",
                            ));
                        }
                        usize::try_from(raw).map_err(|_| {
                            err(path, line, "ValueError", "Step for islice() out of range.")
                        })?
                    }
                };
                (s, e, st)
            };
            let items = interp.to_iter_vec(&args[0], host, line)?;
            let end = stop.map_or(items.len(), |s| s.min(items.len()));
            let mut out = Vec::new();
            let mut i = start;
            while i < end {
                out.push(items[i].clone());
                match i.checked_add(step) {
                    Some(next) => i = next,
                    None => break,
                }
            }
            Ok(Value::List(Rc::new(RefCell::new(out))))
        }
        StdlibFn::ItertoolsRepeat => {
            no_kwargs("repeat", &kwargs, path, line)?;
            expect_arity("repeat", &args, 2, 2, path, line)?;
            let n = need_int("repeat", &args[1], path, line)?;
            let out = if n <= 0 {
                Vec::new()
            } else {
                let count = usize::try_from(n).map_err(|_| {
                    err(path, line, "OverflowError", "repeat() count out of range")
                })?;
                vec![args[0].clone(); count]
            };
            Ok(Value::List(Rc::new(RefCell::new(out))))
        }
        StdlibFn::ItertoolsProduct => {
            no_kwargs("product", &kwargs, path, line)?;
            let mut pools = Vec::with_capacity(args.len());
            for arg in &args {
                pools.push(interp.to_iter_vec(arg, host, line)?);
            }
            let mut result: Vec<Vec<Value>> = vec![Vec::new()];
            for pool in pools {
                if pool.is_empty() {
                    result.clear();
                    break;
                }
                let mut next = Vec::with_capacity(result.len().saturating_mul(pool.len()));
                for prefix in &result {
                    for item in &pool {
                        let mut row = prefix.clone();
                        row.push(item.clone());
                        next.push(row);
                    }
                }
                result = next;
            }
            let out = result.into_iter().map(Value::Tuple).collect();
            Ok(Value::List(Rc::new(RefCell::new(out))))
        }
        StdlibFn::DbCreateTable => db_create_table(path, args, kwargs, host, line),
        StdlibFn::DbInsert => db_insert(path, args, kwargs, host, line),
        StdlibFn::DbSelect => db_select(path, args, kwargs, host, line),
        StdlibFn::DbUpdate => db_update(path, args, kwargs, host, line),
        StdlibFn::DbDelete => db_delete(path, args, kwargs, host, line),
        StdlibFn::DbTables => db_tables(path, args, kwargs, host, line),
    }
}

fn opt_nonneg_usize(fn_name: &str, v: &Value, path: &str, line: usize) -> EvalResult<Option<usize>> {
    if matches!(v, Value::None) {
        return Ok(None);
    }
    let n = need_int(fn_name, v, path, line)?;
    if n < 0 {
        return Err(err(
            path,
            line,
            "ValueError",
            "Indices for islice() must be None or an integer: 0 <= x <= sys.maxsize.",
        ));
    }
    usize::try_from(n)
        .map(Some)
        .map_err(|_| err(path, line, "ValueError", "Indices for islice() out of range."))
}

fn date_dict(host: &mut dyn Host) -> Value {
    let (year, month, day, hour, minute, second) = host.local_date();
    let iso = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}");
    Value::Dict(Rc::new(RefCell::new(vec![
        (Value::Str("year".to_string()), Value::Int(year as i64)),
        (Value::Str("month".to_string()), Value::Int(month as i64)),
        (Value::Str("day".to_string()), Value::Int(day as i64)),
        (Value::Str("hour".to_string()), Value::Int(hour as i64)),
        (Value::Str("minute".to_string()), Value::Int(minute as i64)),
        (Value::Str("second".to_string()), Value::Int(second as i64)),
        (Value::Str("iso".to_string()), Value::Str(iso)),
    ])))
}

fn rand_below(host: &mut dyn Host, bound: u128) -> u128 {
    if bound <= 1 {
        return 0;
    }
    if bound <= (1u128 << 63) {
        (host.random_u64() as u128) % bound
    } else {
        let hi = (host.random_u64() as u128) << 63;
        let lo = host.random_u64() as u128;
        (hi ^ lo) % bound
    }
}

fn need_int(fn_name: &str, v: &Value, path: &str, line: usize) -> EvalResult<i64> {
    as_int_or_bool(v).ok_or_else(|| {
        err(
            path,
            line,
            "TypeError",
            format!("{fn_name}() argument must be int, not {}", v.type_name()),
        )
    })
}

fn need_i32(fn_name: &str, v: &Value, path: &str, line: usize) -> EvalResult<i32> {
    let n = need_int(fn_name, v, path, line)?;
    i32::try_from(n).map_err(|_| err(path, line, "OverflowError", format!("{fn_name}() integer out of range")))
}

fn need_color(fn_name: &str, v: &Value, path: &str, line: usize) -> EvalResult<u32> {
    Ok((need_int(fn_name, v, path, line)? as u32) & 0xFF_FFFF)
}

pub fn call_window_method(
    interp: &mut Interpreter,
    w: &Rc<RefCell<WindowObj>>,
    name: &str,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    host: &mut dyn Host,
    line: usize,
) -> EvalResult<Value> {
    let path = interp.current_path();
    let ensure_open = |win: &WindowObj| -> EvalResult<(u64, i32, i32)> {
        if win.closed {
            Err(err(path, line, "ValueError", "operation on closed window"))
        } else {
            Ok((win.id, win.width, win.height))
        }
    };
    match name {
        "clear" => {
            no_kwargs(name, &kwargs, path, line)?;
            expect_arity(name, &args, 1, 1, path, line)?;
            let color = need_color(name, &args[0], path, line)?;
            let (id, width, height) = ensure_open(&w.borrow())?;
            host.ui_fill(id, 0, 0, width, height, color);
            Ok(Value::None)
        }
        "rect" => {
            no_kwargs(name, &kwargs, path, line)?;
            expect_arity(name, &args, 5, 5, path, line)?;
            let x = need_i32(name, &args[0], path, line)?;
            let y = need_i32(name, &args[1], path, line)?;
            let rw = need_i32(name, &args[2], path, line)?;
            let rh = need_i32(name, &args[3], path, line)?;
            let color = need_color(name, &args[4], path, line)?;
            let (id, _, _) = ensure_open(&w.borrow())?;
            host.ui_fill(id, x, y, rw, rh, color);
            Ok(Value::None)
        }
        "circle" => {
            no_kwargs(name, &kwargs, path, line)?;
            expect_arity(name, &args, 4, 4, path, line)?;
            let x = need_i32(name, &args[0], path, line)?;
            let y = need_i32(name, &args[1], path, line)?;
            let r = need_i32(name, &args[2], path, line)?;
            let color = need_color(name, &args[3], path, line)?;
            let (id, _, _) = ensure_open(&w.borrow())?;
            host.ui_circle(id, x, y, r, color);
            Ok(Value::None)
        }
        "line" => {
            no_kwargs(name, &kwargs, path, line)?;
            expect_arity(name, &args, 5, 5, path, line)?;
            let x1 = need_i32(name, &args[0], path, line)?;
            let y1 = need_i32(name, &args[1], path, line)?;
            let x2 = need_i32(name, &args[2], path, line)?;
            let y2 = need_i32(name, &args[3], path, line)?;
            let color = need_color(name, &args[4], path, line)?;
            let (id, _, _) = ensure_open(&w.borrow())?;
            host.ui_line(id, x1, y1, x2, y2, color);
            Ok(Value::None)
        }
        "text" => {
            let mut size_kw: Option<Value> = None;
            for (k, v) in kwargs {
                if k == "size" {
                    size_kw = Some(v);
                } else {
                    return Err(err(
                        path,
                        line,
                        "TypeError",
                        format!("'{k}' is an invalid keyword argument for text()"),
                    ));
                }
            }
            expect_arity(name, &args, 4, 5, path, line)?;
            let x = need_i32(name, &args[0], path, line)?;
            let y = need_i32(name, &args[1], path, line)?;
            let text = need_str(name, &args[2], path, line)?;
            let color = need_color(name, &args[3], path, line)?;
            let size = match (args.get(4), size_kw.as_ref()) {
                (Some(_), Some(_)) => {
                    return Err(err(
                        path,
                        line,
                        "TypeError",
                        "text() got multiple values for argument 'size'",
                    ));
                }
                (Some(v), None) | (None, Some(v)) => need_i32(name, v, path, line)?,
                (None, None) => 16,
            };
            let (id, _, _) = ensure_open(&w.borrow())?;
            host.ui_text(id, x, y, size, color, text);
            Ok(Value::None)
        }
        "show" => {
            no_kwargs(name, &kwargs, path, line)?;
            expect_arity(name, &args, 0, 0, path, line)?;
            let (id, _, _) = ensure_open(&w.borrow())?;
            host.ui_show(id);
            Ok(Value::None)
        }
        "wait" => {
            let mut timeout_kw: Option<Value> = None;
            for (k, v) in kwargs {
                if k == "timeout_ms" {
                    timeout_kw = Some(v);
                } else {
                    return Err(err(
                        path,
                        line,
                        "TypeError",
                        format!("'{k}' is an invalid keyword argument for wait()"),
                    ));
                }
            }
            expect_arity(name, &args, 0, 1, path, line)?;
            let timeout_i = match (args.get(0), timeout_kw.as_ref()) {
                (Some(_), Some(_)) => {
                    return Err(err(
                        path,
                        line,
                        "TypeError",
                        "wait() got multiple values for argument 'timeout_ms'",
                    ));
                }
                (Some(v), None) | (None, Some(v)) => need_int(name, v, path, line)?,
                (None, None) => 0,
            };
            if timeout_i < 0 {
                return Err(err(path, line, "ValueError", "wait() timeout_ms must be non-negative"));
            }
            let (id, _, _) = ensure_open(&w.borrow())?;
            let ev = host.ui_wait(id, timeout_i as u64);
            let entries = match ev {
                UiEvent::Timeout => vec![(Value::Str("type".to_string()), Value::Str("timeout".to_string()))],
                UiEvent::Close => vec![(Value::Str("type".to_string()), Value::Str("close".to_string()))],
                UiEvent::Click { x, y } => vec![
                    (Value::Str("type".to_string()), Value::Str("click".to_string())),
                    (Value::Str("x".to_string()), Value::Int(x as i64)),
                    (Value::Str("y".to_string()), Value::Int(y as i64)),
                ],
                UiEvent::Key(key) => vec![
                    (Value::Str("type".to_string()), Value::Str("key".to_string())),
                    (Value::Str("key".to_string()), Value::Str(key)),
                ],
                UiEvent::Resized { width, height } => {
                    let mut win = w.borrow_mut();
                    win.width = width;
                    win.height = height;
                    vec![
                        (Value::Str("type".to_string()), Value::Str("resized".to_string())),
                        (Value::Str("width".to_string()), Value::Int(width as i64)),
                        (Value::Str("height".to_string()), Value::Int(height as i64)),
                    ]
                }
            };
            Ok(Value::Dict(Rc::new(RefCell::new(entries))))
        }
        "close" => {
            no_kwargs(name, &kwargs, path, line)?;
            expect_arity(name, &args, 0, 0, path, line)?;
            let mut win = w.borrow_mut();
            if !win.closed {
                win.closed = true;
                host.ui_close(win.id);
            }
            Ok(Value::None)
        }
        _ => Err(err(
            path,
            line,
            "AttributeError",
            format!("'Window' object has no attribute '{name}'"),
        )),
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
// CSV parser and formatter
// ---------------------------------------------------------------------------

fn parse_csv_line(line: &str) -> Vec<String> {
    if line.is_empty() {
        return Vec::new();
    }
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else if ch == ',' {
            fields.push(core::mem::take(&mut field));
        } else if ch == '"' && field.is_empty() {
            in_quotes = true;
        } else {
            field.push(ch);
        }
    }
    fields.push(field);
    fields
}

fn format_csv_row(
    interp: &mut Interpreter,
    row: &[Value],
    host: &mut dyn Host,
    line: usize,
) -> EvalResult<String> {
    let mut parts = Vec::with_capacity(row.len());
    for item in row {
        let s = interp.value_to_str_eval(item, host, line)?;
        if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
            let mut quoted = String::with_capacity(s.len() + 2);
            quoted.push('"');
            for ch in s.chars() {
                if ch == '"' {
                    quoted.push('"');
                }
                quoted.push(ch);
            }
            quoted.push('"');
            parts.push(quoted);
        } else {
            parts.push(s);
        }
    }
    Ok(parts.join(","))
}

// ---------------------------------------------------------------------------
// Regex engine (`no_std` backtracking matcher)
// ---------------------------------------------------------------------------

const MAX_REGEX_STEPS: usize = 200_000;

enum ClassItem {
    Single(char),
    Range(char, char),
    Digit,
    NonDigit,
    Word,
    NonWord,
    Space,
    NonSpace,
}

impl ClassItem {
    fn matches(&self, ch: char) -> bool {
        match *self {
            ClassItem::Single(c) => ch == c,
            ClassItem::Range(lo, hi) => ch >= lo && ch <= hi,
            ClassItem::Digit => ch.is_ascii_digit(),
            ClassItem::NonDigit => !ch.is_ascii_digit(),
            ClassItem::Word => is_word_char(ch),
            ClassItem::NonWord => !is_word_char(ch),
            ClassItem::Space => ch.is_whitespace(),
            ClassItem::NonSpace => !ch.is_whitespace(),
        }
    }
}

enum RegexAtom {
    Any,
    Literal(char),
    Digit,
    NonDigit,
    Word,
    NonWord,
    Space,
    NonSpace,
    Class { negated: bool, items: Vec<ClassItem> },
    Start,
    End,
    Group(Vec<RegexSeq>),
}

#[derive(Clone, Copy)]
enum Quant {
    One,
    ZeroOrMore,
    OneOrMore,
    ZeroOrOne,
}

struct RegexPiece {
    atom: RegexAtom,
    quant: Quant,
}

type RegexSeq = Vec<RegexPiece>;

struct Regex {
    alts: Vec<RegexSeq>,
}

#[derive(Clone, Copy)]
enum RegexCont<'a> {
    Seq(&'a [RegexPiece], usize),
    Repeat {
        alts: &'a [RegexSeq],
        after_seq: &'a [RegexPiece],
        after_idx: usize,
        prev_pos: usize,
    },
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn atom_matches_char(atom: &RegexAtom, ch: char) -> bool {
    match atom {
        RegexAtom::Any => ch != '\n',
        RegexAtom::Literal(c) => ch == *c,
        RegexAtom::Digit => ch.is_ascii_digit(),
        RegexAtom::NonDigit => !ch.is_ascii_digit(),
        RegexAtom::Word => is_word_char(ch),
        RegexAtom::NonWord => !is_word_char(ch),
        RegexAtom::Space => ch.is_whitespace(),
        RegexAtom::NonSpace => !ch.is_whitespace(),
        RegexAtom::Class { negated, items } => {
            let hit = items.iter().any(|it| it.matches(ch));
            if *negated { !hit } else { hit }
        }
        RegexAtom::Start | RegexAtom::End | RegexAtom::Group(_) => false,
    }
}

fn anchor_matches(atom: &RegexAtom, chars: &[char], pos: usize) -> bool {
    match atom {
        RegexAtom::Start => pos == 0,
        RegexAtom::End => pos == chars.len(),
        _ => false,
    }
}

impl Regex {
    fn compile(pattern: &str) -> Result<Self, String> {
        let chars: Vec<char> = pattern.chars().collect();
        let mut pos = 0usize;
        let alts = parse_regex_alts(&chars, &mut pos, false)?;
        if pos != chars.len() {
            return Err("unbalanced ')' in regex".to_string());
        }
        Ok(Self { alts })
    }

    fn match_at(&self, chars: &[char], start: usize) -> Option<usize> {
        let mut steps = 0usize;
        let cont = Vec::new();
        match_alts(&self.alts, &cont, chars, start, &mut steps)
    }
}

fn parse_regex_alts(chars: &[char], pos: &mut usize, in_group: bool) -> Result<Vec<RegexSeq>, String> {
    let mut alts = Vec::new();
    let mut seq = Vec::new();
    while *pos < chars.len() {
        let ch = chars[*pos];
        match ch {
            '|' => {
                *pos += 1;
                alts.push(core::mem::take(&mut seq));
            }
            ')' => {
                if in_group {
                    *pos += 1;
                    alts.push(seq);
                    return Ok(alts);
                }
                return Err("unmatched ')' in regex".to_string());
            }
            '*' | '+' | '?' => {
                return Err("nothing to repeat in regex".to_string());
            }
            _ => {
                let atom = parse_regex_atom(chars, pos)?;
                let quant = match chars.get(*pos) {
                    Some('*') => {
                        *pos += 1;
                        Quant::ZeroOrMore
                    }
                    Some('+') => {
                        *pos += 1;
                        Quant::OneOrMore
                    }
                    Some('?') => {
                        *pos += 1;
                        Quant::ZeroOrOne
                    }
                    _ => Quant::One,
                };
                seq.push(RegexPiece { atom, quant });
            }
        }
    }
    if in_group {
        return Err("missing ')', unterminated subpattern in regex".to_string());
    }
    alts.push(seq);
    Ok(alts)
}

fn parse_regex_atom(chars: &[char], pos: &mut usize) -> Result<RegexAtom, String> {
    let ch = chars[*pos];
    *pos += 1;
    match ch {
        '.' => Ok(RegexAtom::Any),
        '^' => Ok(RegexAtom::Start),
        '$' => Ok(RegexAtom::End),
        '(' => {
            let inner = parse_regex_alts(chars, pos, true)?;
            Ok(RegexAtom::Group(inner))
        }
        '[' => parse_regex_class(chars, pos),
        '\\' => {
            let Some(&esc) = chars.get(*pos) else {
                return Err("bad escape (end of pattern)".to_string());
            };
            *pos += 1;
            Ok(match esc {
                'd' => RegexAtom::Digit,
                'D' => RegexAtom::NonDigit,
                'w' => RegexAtom::Word,
                'W' => RegexAtom::NonWord,
                's' => RegexAtom::Space,
                'S' => RegexAtom::NonSpace,
                'n' => RegexAtom::Literal('\n'),
                'r' => RegexAtom::Literal('\r'),
                't' => RegexAtom::Literal('\t'),
                other => RegexAtom::Literal(other),
            })
        }
        other => Ok(RegexAtom::Literal(other)),
    }
}

fn parse_class_escape(chars: &[char], pos: &mut usize) -> Result<ClassItem, String> {
    let Some(&esc) = chars.get(*pos) else {
        return Err("bad escape in character class".to_string());
    };
    *pos += 1;
    Ok(match esc {
        'd' => ClassItem::Digit,
        'D' => ClassItem::NonDigit,
        'w' => ClassItem::Word,
        'W' => ClassItem::NonWord,
        's' => ClassItem::Space,
        'S' => ClassItem::NonSpace,
        'n' => ClassItem::Single('\n'),
        'r' => ClassItem::Single('\r'),
        't' => ClassItem::Single('\t'),
        other => ClassItem::Single(other),
    })
}

fn parse_regex_class(chars: &[char], pos: &mut usize) -> Result<RegexAtom, String> {
    let negated = if chars.get(*pos) == Some(&'^') {
        *pos += 1;
        true
    } else {
        false
    };
    let mut items = Vec::new();
    let mut first = true;
    while *pos < chars.len() {
        let ch = chars[*pos];
        if ch == ']' && !first {
            *pos += 1;
            return Ok(RegexAtom::Class { negated, items });
        }
        first = false;
        let item = if ch == '\\' {
            *pos += 1;
            parse_class_escape(chars, pos)?
        } else {
            *pos += 1;
            ClassItem::Single(ch)
        };
        if let ClassItem::Single(lo) = item {
            if chars.get(*pos) == Some(&'-')
                && chars.get(*pos + 1).is_some_and(|&c| c != ']')
            {
                *pos += 1; // '-'
                let end_item = if chars[*pos] == '\\' {
                    *pos += 1;
                    parse_class_escape(chars, pos)?
                } else {
                    let c = chars[*pos];
                    *pos += 1;
                    ClassItem::Single(c)
                };
                if let ClassItem::Single(hi) = end_item {
                    if lo > hi {
                        return Err(format!("bad character range {lo}-{hi}"));
                    }
                    items.push(ClassItem::Range(lo, hi));
                    continue;
                }
                items.push(ClassItem::Single(lo));
                items.push(ClassItem::Single('-'));
                items.push(end_item);
                continue;
            }
        }
        items.push(item);
    }
    Err("unterminated character set in regex".to_string())
}

fn match_alts<'a>(
    alts: &'a [RegexSeq],
    cont: &[RegexCont<'a>],
    chars: &[char],
    pos: usize,
    steps: &mut usize,
) -> Option<usize> {
    for alt in alts {
        if let Some(end) = match_seq(alt, 0, cont, chars, pos, steps) {
            return Some(end);
        }
        if *steps > MAX_REGEX_STEPS {
            return None;
        }
    }
    None
}

fn match_cont<'a>(
    cont: &[RegexCont<'a>],
    chars: &[char],
    pos: usize,
    steps: &mut usize,
) -> Option<usize> {
    let Some((top, rest)) = cont.split_last() else {
        return Some(pos);
    };
    match *top {
        RegexCont::Seq(seq, idx) => match_seq(seq, idx, rest, chars, pos, steps),
        RegexCont::Repeat {
            alts,
            after_seq,
            after_idx,
            prev_pos,
        } => {
            if pos > prev_pos {
                let mut next_cont = Vec::with_capacity(rest.len() + 1);
                next_cont.extend_from_slice(rest);
                next_cont.push(RegexCont::Repeat {
                    alts,
                    after_seq,
                    after_idx,
                    prev_pos: pos,
                });
                if let Some(end) = match_alts(alts, &next_cont, chars, pos, steps) {
                    return Some(end);
                }
                if *steps > MAX_REGEX_STEPS {
                    return None;
                }
            }
            match_seq(after_seq, after_idx, rest, chars, pos, steps)
        }
    }
}

fn match_seq<'a>(
    seq: &'a [RegexPiece],
    idx: usize,
    cont: &[RegexCont<'a>],
    chars: &[char],
    pos: usize,
    steps: &mut usize,
) -> Option<usize> {
    *steps += 1;
    if *steps > MAX_REGEX_STEPS {
        return None;
    }
    let Some(piece) = seq.get(idx) else {
        return match_cont(cont, chars, pos, steps);
    };
    match &piece.atom {
        RegexAtom::Start | RegexAtom::End => match piece.quant {
            Quant::One | Quant::OneOrMore => {
                if anchor_matches(&piece.atom, chars, pos) {
                    match_seq(seq, idx + 1, cont, chars, pos, steps)
                } else {
                    None
                }
            }
            Quant::ZeroOrOne | Quant::ZeroOrMore => {
                match_seq(seq, idx + 1, cont, chars, pos, steps)
            }
        },
        RegexAtom::Group(alts) => match piece.quant {
            Quant::One => {
                let mut next_cont = Vec::with_capacity(cont.len() + 1);
                next_cont.extend_from_slice(cont);
                next_cont.push(RegexCont::Seq(seq, idx + 1));
                match_alts(alts, &next_cont, chars, pos, steps)
            }
            Quant::ZeroOrOne => {
                let mut next_cont = Vec::with_capacity(cont.len() + 1);
                next_cont.extend_from_slice(cont);
                next_cont.push(RegexCont::Seq(seq, idx + 1));
                if let Some(end) = match_alts(alts, &next_cont, chars, pos, steps) {
                    return Some(end);
                }
                match_seq(seq, idx + 1, cont, chars, pos, steps)
            }
            Quant::OneOrMore => {
                let mut next_cont = Vec::with_capacity(cont.len() + 1);
                next_cont.extend_from_slice(cont);
                next_cont.push(RegexCont::Repeat {
                    alts,
                    after_seq: seq,
                    after_idx: idx + 1,
                    prev_pos: pos,
                });
                match_alts(alts, &next_cont, chars, pos, steps)
            }
            Quant::ZeroOrMore => {
                let mut next_cont = Vec::with_capacity(cont.len() + 1);
                next_cont.extend_from_slice(cont);
                next_cont.push(RegexCont::Repeat {
                    alts,
                    after_seq: seq,
                    after_idx: idx + 1,
                    prev_pos: pos,
                });
                if let Some(end) = match_alts(alts, &next_cont, chars, pos, steps) {
                    return Some(end);
                }
                match_seq(seq, idx + 1, cont, chars, pos, steps)
            }
        },
        atom => match piece.quant {
            Quant::One => {
                if let Some(&ch) = chars.get(pos) {
                    if atom_matches_char(atom, ch) {
                        return match_seq(seq, idx + 1, cont, chars, pos + 1, steps);
                    }
                }
                None
            }
            Quant::ZeroOrOne => {
                if let Some(&ch) = chars.get(pos) {
                    if atom_matches_char(atom, ch) {
                        if let Some(end) = match_seq(seq, idx + 1, cont, chars, pos + 1, steps) {
                            return Some(end);
                        }
                    }
                }
                match_seq(seq, idx + 1, cont, chars, pos, steps)
            }
            Quant::ZeroOrMore | Quant::OneOrMore => {
                let mut max_pos = pos;
                while let Some(&ch) = chars.get(max_pos) {
                    if atom_matches_char(atom, ch) {
                        max_pos += 1;
                    } else {
                        break;
                    }
                }
                let min_pos = if matches!(piece.quant, Quant::OneOrMore) {
                    pos + 1
                } else {
                    pos
                };
                if max_pos < min_pos {
                    return None;
                }
                let mut cur = max_pos;
                loop {
                    if let Some(end) = match_seq(seq, idx + 1, cont, chars, cur, steps) {
                        return Some(end);
                    }
                    if *steps > MAX_REGEX_STEPS || cur == min_pos {
                        return None;
                    }
                    cur -= 1;
                }
            }
        },
    }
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

fn read_http_head(host: &mut dyn Host, conn: u64) -> Vec<u8> {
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
    data
}

fn write_http_response(
    host: &mut dyn Host,
    conn: u64,
    status: u16,
    content_type: &str,
    body: &[u8],
    head_only: bool,
) {
    let reason = status_reason(status);
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = host.net_write(conn, head.as_bytes()).and_then(|()| {
        if head_only || body.is_empty() {
            Ok(())
        } else {
            host.net_write(conn, body)
        }
    });
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = (bytes.get(i + 1).copied()? as char).to_digit(16)?;
            let lo = (bytes.get(i + 2).copied()? as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn is_safe_http_path(path: &str) -> bool {
    !path.contains('\\')
        && !path.contains('\0')
        && !path.split('/').any(|seg| seg == "..")
}

fn content_type_for_path(path: &str) -> &'static str {
    let name = match path.rfind('/') {
        Some(i) => &path[i + 1..],
        None => path,
    };
    let ext = match name.rfind('.') {
        Some(i) => &name[i + 1..],
        None => return "application/octet-stream",
    };
    if ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm") {
        "text/html; charset=utf-8"
    } else if ext.eq_ignore_ascii_case("css") {
        "text/css; charset=utf-8"
    } else if ext.eq_ignore_ascii_case("js") || ext.eq_ignore_ascii_case("mjs") {
        "application/javascript; charset=utf-8"
    } else if ext.eq_ignore_ascii_case("json") {
        "application/json; charset=utf-8"
    } else if ext.eq_ignore_ascii_case("txt")
        || ext.eq_ignore_ascii_case("md")
        || ext.eq_ignore_ascii_case("csv")
        || ext.eq_ignore_ascii_case("py")
    {
        "text/plain; charset=utf-8"
    } else if ext.eq_ignore_ascii_case("svg") {
        "image/svg+xml"
    } else if ext.eq_ignore_ascii_case("png") {
        "image/png"
    } else if ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg") {
        "image/jpeg"
    } else if ext.eq_ignore_ascii_case("gif") {
        "image/gif"
    } else if ext.eq_ignore_ascii_case("webp") {
        "image/webp"
    } else if ext.eq_ignore_ascii_case("woff2") {
        "font/woff2"
    } else if ext.eq_ignore_ascii_case("pdf") {
        "application/pdf"
    } else {
        "application/octet-stream"
    }
}

pub fn run_http_server(host: &mut dyn Host, port: u16, once: bool) -> Result<(), String> {
    host.write(&format!("Serving HTTP on 0.0.0.0 port {port} ...\n"));
    host.net_listen(port)
        .map_err(|e| format!("cannot listen on port {port}: {e}"))?;

    loop {
        let Some(conn) = host.net_accept(HTTP_ACCEPT_TIMEOUT_MS) else {
            continue;
        };
        let data = read_http_head(host, conn);
        let Some((method, raw_path)) = parse_request_line(&data) else {
            host.net_close(conn);
            continue;
        };
        let head_only = match method.as_str() {
            "GET" => false,
            "HEAD" => true,
            _ => {
                write_http_response(
                    host,
                    conn,
                    405,
                    "text/plain; charset=utf-8",
                    b"405 Method Not Allowed\n",
                    false,
                );
                host.net_close(conn);
                if once {
                    break;
                }
                continue;
            }
        };

        let clean = raw_path.split(['?', '#']).next().unwrap_or("/");
        if !is_safe_http_path(clean) {
            write_http_response(
                host,
                conn,
                403,
                "text/plain; charset=utf-8",
                b"403 Forbidden\n",
                head_only,
            );
        } else if let Some(decoded) = percent_decode(clean) {
            if !is_safe_http_path(&decoded) {
                write_http_response(
                    host,
                    conn,
                    403,
                    "text/plain; charset=utf-8",
                    b"403 Forbidden\n",
                    head_only,
                );
            } else {
                let rel = decoded.trim_start_matches('/');
                if rel.is_empty() {
                    match host.read_file("index.html") {
                        Ok(bytes) => write_http_response(
                            host,
                            conn,
                            200,
                            "text/html; charset=utf-8",
                            &bytes,
                            head_only,
                        ),
                        Err(_) => {
                            let html = format!(
                                "<!doctype html><html><head><meta charset=\"utf-8\"><title>vibeOS HTTP Server</title></head><body><h1>Serving HTTP on 0.0.0.0 port {port}</h1><p>No index.html found in the current directory.</p></body></html>\n"
                            );
                            write_http_response(
                                host,
                                conn,
                                200,
                                "text/html; charset=utf-8",
                                html.as_bytes(),
                                head_only,
                            );
                        }
                    }
                } else {
                    let target = if rel.ends_with('/') {
                        format!("{rel}index.html")
                    } else {
                        rel.to_string()
                    };
                    match host.read_file(&target) {
                        Ok(bytes) => write_http_response(
                            host,
                            conn,
                            200,
                            content_type_for_path(&target),
                            &bytes,
                            head_only,
                        ),
                        Err(e) if e == "Permission denied" => write_http_response(
                            host,
                            conn,
                            403,
                            "text/plain; charset=utf-8",
                            b"403 Forbidden\n",
                            head_only,
                        ),
                        Err(_) => write_http_response(
                            host,
                            conn,
                            404,
                            "text/plain; charset=utf-8",
                            b"404 Not Found\n",
                            head_only,
                        ),
                    }
                }
            }
        } else {
            write_http_response(
                host,
                conn,
                400,
                "text/plain; charset=utf-8",
                b"400 Bad Request\n",
                head_only,
            );
        }

        host.net_close(conn);
        if once {
            break;
        }
    }
    Ok(())
}

fn parse_content_length(headers: &[u8]) -> Option<usize> {
    let text = core::str::from_utf8(headers).ok()?;
    for hline in text.lines().skip(1) {
        let hline = hline.trim_end_matches('\r');
        if let Some((k, v)) = hline.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                return v.trim().parse::<usize>().ok();
            }
        }
    }
    None
}

fn read_http_request(host: &mut dyn Host, conn: u64) -> Option<(String, String, String)> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let mut header_end: Option<(usize, usize)> = None;
    let mut content_length: Option<usize> = None;

    loop {
        match host.net_read(conn, &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if header_end.is_none() {
                    if let Some((hend, bstart)) = find_header_end(&raw) {
                        if hend > MAX_HTTP_HEADER_BYTES {
                            return None;
                        }
                        header_end = Some((hend, bstart));
                        content_length = parse_content_length(&raw[..hend]);
                        match content_length {
                            Some(cl) if cl > MAX_HTTP_BODY_BYTES => return None,
                            Some(0) | None => break,
                            Some(_) => {}
                        }
                    } else if raw.len() >= MAX_HTTP_HEADER_BYTES {
                        return None;
                    }
                }
                if let (Some((_, bstart)), Some(cl)) = (header_end, content_length) {
                    if raw.len().saturating_sub(bstart) >= cl {
                        break;
                    }
                }
            }
        }
    }

    let (hend, bstart) = header_end?;
    let (method, req_path) = parse_request_line(&raw[..hend])?;
    let body = match content_length {
        Some(cl) if cl > 0 => {
            let raw_body = &raw[bstart..];
            let end = cl.min(raw_body.len());
            String::from_utf8_lossy(&raw_body[..end]).into_owned()
        }
        _ => String::new(),
    };
    Some((method, req_path, body))
}

fn handler_accepts_body(handler: &Value) -> bool {
    match handler {
        Value::Function(func) => func.params.len() >= 3,
        Value::BoundMethod { func, .. } => func.params.len().saturating_sub(1) >= 3,
        Value::Class(cls) => match cls.lookup("__init__") {
            Some(Value::Function(func)) => func.params.len().saturating_sub(1) >= 3,
            _ => false,
        },
        _ => false,
    }
}

fn parse_http_status_arg(
    fn_name: &str,
    args: &[Value],
    kwargs: Vec<(String, Value)>,
    err_path: &str,
    line: usize,
) -> EvalResult<i64> {
    let mut status_kw: Option<Value> = None;
    for (k, v) in kwargs {
        if k == "status" {
            status_kw = Some(v);
        } else {
            return Err(err(
                err_path,
                line,
                "TypeError",
                format!("'{k}' is an invalid keyword argument for {fn_name}()"),
            ));
        }
    }
    expect_arity(fn_name, args, 1, 2, err_path, line)?;
    let status_val = match (args.get(1), status_kw) {
        (Some(_), Some(_)) => {
            return Err(err(
                err_path,
                line,
                "TypeError",
                format!("{fn_name}() got multiple values for argument 'status'"),
            ));
        }
        (Some(v), None) => Some(v.clone()),
        (None, Some(v)) => Some(v),
        (None, None) => None,
    };
    match status_val {
        None => Ok(200),
        Some(v) => {
            let n = as_int_or_bool(&v).ok_or_else(|| {
                err(err_path, line, "TypeError", "HTTP status code must be an integer")
            })?;
            if !(100..=599).contains(&n) {
                return Err(err(
                    err_path,
                    line,
                    "ValueError",
                    "HTTP status code must be between 100 and 599",
                ));
            }
            Ok(n)
        }
    }
}

fn http_json_response(
    interp: &Interpreter,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    line: usize,
) -> EvalResult<Value> {
    let err_path = interp.current_path();
    let status = parse_http_status_arg("json_response", &args, kwargs, err_path, line)?;
    let mut out = String::new();
    json_dumps(&args[0], &mut out, 0, err_path, line)?;
    Ok(Value::Tuple(vec![
        Value::Int(status),
        Value::Str("application/json; charset=utf-8".to_string()),
        Value::Str(out),
    ]))
}

fn http_html_response(
    interp: &Interpreter,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    line: usize,
) -> EvalResult<Value> {
    let err_path = interp.current_path();
    let status = parse_http_status_arg("html_response", &args, kwargs, err_path, line)?;
    let html = need_str("html_response", &args[0], err_path, line)?;
    Ok(Value::Tuple(vec![
        Value::Int(status),
        Value::Str("text/html; charset=utf-8".to_string()),
        Value::Str(html.to_string()),
    ]))
}

fn http_parse_query(
    interp: &Interpreter,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    line: usize,
) -> EvalResult<Value> {
    let err_path = interp.current_path();
    no_kwargs("parse_query", &kwargs, err_path, line)?;
    expect_arity("parse_query", &args, 1, 1, err_path, line)?;
    let raw = need_str("parse_query", &args[0], err_path, line)?;
    let without_frag = raw.split('#').next().unwrap_or("");
    let query = match without_frag.split_once('?') {
        Some((_, q)) => q,
        None => "",
    };
    let mut entries: Vec<(Value, Value)> = Vec::new();
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let (raw_k, raw_v) = match part.split_once('=') {
            Some((k, v)) => (k, v),
            None => (part, ""),
        };
        if raw_k.is_empty() {
            continue;
        }
        let key = url_unquote(raw_k);
        let val = url_unquote(raw_v);
        dict_set(&mut entries, Value::Str(key), Value::Str(val));
    }
    Ok(Value::Dict(Rc::new(RefCell::new(entries))))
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
        Value::Function(_)
            | Value::Builtin(_)
            | Value::BuiltinMethod { .. }
            | Value::BoundMethod { .. }
            | Value::Class(_)
            | Value::TypeObj(_)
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

    let accepts_body = handler_accepts_body(&handler);
    let mut served = 0usize;
    loop {
        let Some(conn) = host.net_accept(HTTP_ACCEPT_TIMEOUT_MS) else {
            continue;
        };
        let Some((method, req_path, req_body)) = read_http_request(host, conn) else {
            host.net_close(conn);
            continue;
        };
        let call_args = if accepts_body {
            vec![Value::Str(method), Value::Str(req_path), Value::Str(req_body)]
        } else {
            vec![Value::Str(method), Value::Str(req_path)]
        };
        let resp_val = match interp.call_value(
            handler.clone(),
            call_args,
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
        write_http_response(host, conn, status, &content_type, body.as_bytes(), false);
        host.net_close(conn);
        served += 1;
        if max_requests > 0 && served >= max_requests {
            break;
        }
    }
    Ok(Value::None)
}

// ---------------------------------------------------------------------------
// HTTP/1.1 client
// ---------------------------------------------------------------------------

struct ParsedUrl {
    secure: bool,
    host: String,
    port: u16,
    path: String,
    host_header: String,
}

fn parse_url(raw: &str, err_path: &str, line: usize) -> EvalResult<ParsedUrl> {
    let trimmed = raw.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(err(err_path, line, "ValueError", format!("invalid URL '{raw}': missing scheme")));
    };
    let (secure, default_port) = if scheme.eq_ignore_ascii_case("http") {
        (false, 80u16)
    } else if scheme.eq_ignore_ascii_case("https") {
        (true, 443u16)
    } else {
        return Err(err(
            err_path,
            line,
            "ValueError",
            format!("unsupported URL scheme '{scheme}'"),
        ));
    };
    let rest = rest.split('#').next().unwrap_or("");
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, raw_path) = rest.split_at(end);
    if authority.is_empty() {
        return Err(err(err_path, line, "ValueError", format!("invalid URL '{raw}': missing host")));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => {
            let parsed = p.parse::<u16>().ok().filter(|&n| n >= 1).ok_or_else(|| {
                err(err_path, line, "ValueError", format!("invalid port in URL '{raw}'"))
            })?;
            (h, parsed)
        }
        None => (authority, default_port),
    };
    if host.is_empty() {
        return Err(err(err_path, line, "ValueError", format!("invalid URL '{raw}': missing host")));
    }
    let mut path = String::from(if raw_path.starts_with('/') { "" } else { "/" });
    for byte in raw_path.bytes() {
        if byte.is_ascii_graphic() {
            path.push(byte as char);
        } else {
            path.push_str(&format!("%{byte:02X}"));
        }
    }
    let host_header = if port == default_port {
        host.to_string()
    } else {
        format!("{host}:{port}")
    };
    Ok(ParsedUrl {
        secure,
        host: host.to_string(),
        port,
        path,
        host_header,
    })
}

fn find_header_end(data: &[u8]) -> Option<(usize, usize)> {
    for i in 0..data.len() {
        if data.get(i..i + 4) == Some(b"\r\n\r\n") {
            return Some((i, i + 4));
        }
        if data.get(i..i + 2) == Some(b"\n\n") {
            return Some((i, i + 2));
        }
    }
    None
}

fn decode_chunked(mut data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = data.windows(2).position(|w| w == b"\r\n")
            .or_else(|| data.iter().position(|&b| b == b'\n'))?;
        let sep_len = if data.get(line_end..line_end + 2) == Some(b"\r\n") { 2 } else { 1 };
        let size_line = core::str::from_utf8(&data[..line_end]).ok()?;
        let size_hex = size_line.split(';').next()?.trim();
        let size = usize::from_str_radix(size_hex, 16).ok()?;
        data = &data[line_end + sep_len..];
        if size == 0 {
            break;
        }
        if data.len() < size {
            out.extend_from_slice(data);
            break;
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        } else if data.starts_with(b"\n") {
            data = &data[1..];
        }
    }
    Some(out)
}

fn http_request(
    url_str: &str,
    method: &str,
    body: Option<(&str, &str)>,
    host: &mut dyn Host,
    err_path: &str,
    line: usize,
) -> EvalResult<Value> {
    let url = parse_url(url_str, err_path, line)?;
    let conn = host
        .net_open(&url.host, url.port, url.secure)
        .map_err(|e| err(err_path, line, "OSError", format!("cannot connect to {}: {}", url.host_header, e)))?
        as u64;

    let head = match body {
        None => format!(
            "{method} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            url.path, url.host_header
        ),
        Some((payload, content_type)) => format!(
            "{method} {} HTTP/1.1\r\nHost: {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            url.path,
            url.host_header,
            payload.len()
        ),
    };

    let write_res = host.net_write(conn, head.as_bytes()).and_then(|()| {
        if let Some((payload, _)) = body {
            host.net_write(conn, payload.as_bytes())
        } else {
            Ok(())
        }
    });
    if let Err(e) = write_res {
        host.net_close(conn);
        return Err(err(err_path, line, "OSError", format!("HTTP send failed: {e}")));
    }

    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let mut header_end: Option<(usize, usize)> = None;
    let mut content_length: Option<usize> = None;

    loop {
        if raw.len() >= MAX_HTTP_BODY_BYTES + MAX_HTTP_HEADER_BYTES {
            host.net_close(conn);
            return Err(err(err_path, line, "OSError", "HTTP response too large"));
        }
        match host.net_read(conn, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if header_end.is_none() {
                    if let Some((hend, bstart)) = find_header_end(&raw) {
                        header_end = Some((hend, bstart));
                        if let Ok(htext) = core::str::from_utf8(&raw[..hend]) {
                            for hline in htext.lines().skip(1) {
                                if let Some((k, v)) = hline.split_once(':') {
                                    if k.trim().eq_ignore_ascii_case("content-length") {
                                        content_length = v.trim().parse::<usize>().ok();
                                    }
                                }
                            }
                        }
                    }
                }
                if let (Some((_, bstart)), Some(cl)) = (header_end, content_length) {
                    if raw.len().saturating_sub(bstart) >= cl {
                        break;
                    }
                }
            }
            Err(e) => {
                if header_end.is_some() {
                    break;
                }
                host.net_close(conn);
                return Err(err(err_path, line, "OSError", format!("HTTP read failed: {e}")));
            }
        }
    }
    host.net_close(conn);

    let Some((hend, bstart)) = header_end.or_else(|| find_header_end(&raw)) else {
        return Err(err(err_path, line, "ValueError", "invalid HTTP response: missing headers"));
    };
    let head_text = core::str::from_utf8(&raw[..hend])
        .map_err(|_| err(err_path, line, "ValueError", "invalid HTTP response headers"))?;
    let mut lines = head_text.lines();
    let status_line = lines
        .next()
        .ok_or_else(|| err(err_path, line, "ValueError", "invalid HTTP response: empty status line"))?;
    let status = status_line
        .split_ascii_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| err(err_path, line, "ValueError", format!("invalid HTTP status line: '{status_line}'")))?;

    let mut headers: Vec<(Value, Value)> = Vec::new();
    let mut is_chunked = false;
    for hline in lines {
        let hline = hline.trim_end_matches('\r');
        if let Some((k, v)) = hline.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
                is_chunked = true;
            }
            dict_set(&mut headers, Value::Str(key), Value::Str(val));
        }
    }

    let raw_body = &raw[bstart..];
    let body_bytes = if is_chunked {
        decode_chunked(raw_body).unwrap_or_else(|| raw_body.to_vec())
    } else if let Some(cl) = content_length {
        raw_body[..cl.min(raw_body.len())].to_vec()
    } else {
        raw_body.to_vec()
    };
    let body_str = String::from_utf8_lossy(&body_bytes).into_owned();

    let resp = vec![
        (Value::Str("status".to_string()), Value::Int(status)),
        (Value::Str("body".to_string()), Value::Str(body_str)),
        (
            Value::Str("headers".to_string()),
            Value::Dict(Rc::new(RefCell::new(headers))),
        ),
    ];
    Ok(Value::Dict(Rc::new(RefCell::new(resp))))
}

fn http_get(
    interp: &mut Interpreter,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    host: &mut dyn Host,
    line: usize,
) -> EvalResult<Value> {
    let err_path = interp.current_path();
    no_kwargs("get", &kwargs, err_path, line)?;
    expect_arity("get", &args, 1, 1, err_path, line)?;
    let url = need_str("get", &args[0], err_path, line)?;
    http_request(url, "GET", None, host, err_path, line)
}

fn http_post(
    interp: &mut Interpreter,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    host: &mut dyn Host,
    line: usize,
) -> EvalResult<Value> {
    let err_path = interp.current_path();
    let mut ct_kw: Option<Value> = None;
    for (k, v) in kwargs {
        if k == "content_type" {
            ct_kw = Some(v);
        } else {
            return Err(err(
                err_path,
                line,
                "TypeError",
                format!("'{k}' is an invalid keyword argument for post()"),
            ));
        }
    }
    expect_arity("post", &args, 2, 3, err_path, line)?;
    let url = need_str("post", &args[0], err_path, line)?;
    let body = need_str("post", &args[1], err_path, line)?;
    let ct_val = match (args.get(2), ct_kw.as_ref()) {
        (Some(_), Some(_)) => {
            return Err(err(
                err_path,
                line,
                "TypeError",
                "post() got multiple values for argument 'content_type'",
            ));
        }
        (Some(v), None) => Some(v),
        (None, Some(v)) => Some(v),
        (None, None) => None,
    };
    let content_type = match ct_val {
        Some(v) => need_str("post", v, err_path, line)?,
        None => "application/json",
    };
    http_request(url, "POST", Some((body, content_type)), host, err_path, line)
}

// ---------------------------------------------------------------------------
// Persistent JSON-backed database (`import db`)
// ---------------------------------------------------------------------------

fn db_load(
    host: &mut dyn Host,
    db_path: &str,
    err_path: &str,
    line: usize,
) -> EvalResult<Vec<(Value, Value)>> {
    if !host.file_exists(db_path) {
        return Ok(Vec::new());
    }
    let bytes = host
        .read_file(db_path)
        .map_err(|e| err(err_path, line, "OSError", format!("{db_path}: {e}")))?;
    let text = core::str::from_utf8(&bytes).map_err(|_| {
        err(
            err_path,
            line,
            "ValueError",
            format!("{db_path}: invalid UTF-8 in database file"),
        )
    })?;
    let root = json_loads(text, err_path, line)?;
    let Value::Dict(d) = root else {
        return Err(err(
            err_path,
            line,
            "ValueError",
            format!("{db_path}: database root must be a JSON object"),
        ));
    };
    let entries = d.borrow().clone();
    Ok(entries)
}

fn db_save(
    host: &mut dyn Host,
    db_path: &str,
    entries: Vec<(Value, Value)>,
    err_path: &str,
    line: usize,
) -> EvalResult<()> {
    let mut out = String::new();
    let root = Value::Dict(Rc::new(RefCell::new(entries)));
    json_dumps(&root, &mut out, 0, err_path, line)?;
    host.write_file(db_path, out.as_bytes())
        .map_err(|e| err(err_path, line, "OSError", format!("{db_path}: {e}")))
}

fn db_empty_table() -> Value {
    Value::Dict(Rc::new(RefCell::new(vec![
        (Value::Str("next_id".to_string()), Value::Int(1)),
        (
            Value::Str("rows".to_string()),
            Value::List(Rc::new(RefCell::new(Vec::new()))),
        ),
    ])))
}

fn db_find_table(db: &[(Value, Value)], table: &str) -> Option<Value> {
    db.iter()
        .find(|(k, _)| matches!(k, Value::Str(s) if s == table))
        .map(|(_, v)| v.clone())
}

fn db_extract_rows(
    table_val: &Value,
    table: &str,
    err_path: &str,
    line: usize,
) -> EvalResult<Rc<RefCell<Vec<Value>>>> {
    let Value::Dict(tbl_rc) = table_val else {
        return Err(err(
            err_path,
            line,
            "ValueError",
            format!("invalid table '{table}': expected object"),
        ));
    };
    let tbl = tbl_rc.borrow();
    match tbl
        .iter()
        .find(|(k, _)| matches!(k, Value::Str(s) if s == "rows"))
        .map(|(_, v)| v)
    {
        Some(Value::List(rows_rc)) => Ok(rows_rc.clone()),
        _ => Err(err(
            err_path,
            line,
            "ValueError",
            format!("invalid table '{table}': missing or non-list 'rows'"),
        )),
    }
}

fn db_row_has_id(row_val: &Value, target_id: &Value) -> bool {
    let Value::Dict(row_rc) = row_val else {
        return false;
    };
    let row = row_rc.borrow();
    row.iter()
        .find(|(k, _)| matches!(k, Value::Str(s) if s == "id"))
        .is_some_and(|(_, v)| values_equal(v, target_id))
}

fn db_create_table(
    err_path: &str,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    host: &mut dyn Host,
    line: usize,
) -> EvalResult<Value> {
    no_kwargs("create_table", &kwargs, err_path, line)?;
    expect_arity("create_table", &args, 2, 2, err_path, line)?;
    let db_path = need_str("create_table", &args[0], err_path, line)?;
    let table = need_str("create_table", &args[1], err_path, line)?;
    let mut db = db_load(host, db_path, err_path, line)?;
    if db_find_table(&db, table).is_none() {
        db.push((Value::Str(table.to_string()), db_empty_table()));
    }
    db_save(host, db_path, db, err_path, line)?;
    Ok(Value::None)
}

fn db_insert(
    err_path: &str,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    host: &mut dyn Host,
    line: usize,
) -> EvalResult<Value> {
    no_kwargs("insert", &kwargs, err_path, line)?;
    expect_arity("insert", &args, 3, 3, err_path, line)?;
    let db_path = need_str("insert", &args[0], err_path, line)?;
    let table = need_str("insert", &args[1], err_path, line)?;
    let Value::Dict(record_rc) = &args[2] else {
        return Err(err(
            err_path,
            line,
            "TypeError",
            format!("insert() record must be a dict, not {}", args[2].type_name()),
        ));
    };
    let mut row = record_rc.borrow().clone();
    let mut db = db_load(host, db_path, err_path, line)?;
    let table_val = match db_find_table(&db, table) {
        Some(v) => v,
        None => {
            let t = db_empty_table();
            db.push((Value::Str(table.to_string()), t.clone()));
            t
        }
    };
    let Value::Dict(tbl_rc) = table_val else {
        return Err(err(
            err_path,
            line,
            "ValueError",
            format!("invalid table '{table}': expected object"),
        ));
    };
    let (id, rows_rc) = {
        let mut tbl = tbl_rc.borrow_mut();
        let id = match tbl
            .iter()
            .find(|(k, _)| matches!(k, Value::Str(s) if s == "next_id"))
            .map(|(_, v)| v)
        {
            Some(Value::Int(n)) => *n,
            _ => {
                return Err(err(
                    err_path,
                    line,
                    "ValueError",
                    format!("invalid table '{table}': missing or non-integer 'next_id'"),
                ));
            }
        };
        let next_id = id.checked_add(1).ok_or_else(|| {
            err(
                err_path,
                line,
                "OverflowError",
                format!("table '{table}' next_id overflow"),
            )
        })?;
        let rows_rc = match tbl
            .iter()
            .find(|(k, _)| matches!(k, Value::Str(s) if s == "rows"))
            .map(|(_, v)| v)
        {
            Some(Value::List(r)) => r.clone(),
            _ => {
                return Err(err(
                    err_path,
                    line,
                    "ValueError",
                    format!("invalid table '{table}': missing or non-list 'rows'"),
                ));
            }
        };
        dict_set(&mut tbl, Value::Str("next_id".to_string()), Value::Int(next_id));
        (id, rows_rc)
    };
    dict_set(&mut row, Value::Str("id".to_string()), Value::Int(id));
    rows_rc
        .borrow_mut()
        .push(Value::Dict(Rc::new(RefCell::new(row))));
    db_save(host, db_path, db, err_path, line)?;
    Ok(Value::Int(id))
}

fn db_select(
    err_path: &str,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    host: &mut dyn Host,
    line: usize,
) -> EvalResult<Value> {
    let mut where_kw: Option<Value> = None;
    for (k, v) in kwargs {
        if k == "where" {
            where_kw = Some(v);
        } else {
            return Err(err(
                err_path,
                line,
                "TypeError",
                format!("'{k}' is an invalid keyword argument for select()"),
            ));
        }
    }
    expect_arity("select", &args, 2, 3, err_path, line)?;
    let db_path = need_str("select", &args[0], err_path, line)?;
    let table = need_str("select", &args[1], err_path, line)?;
    let where_val = match (args.get(2), where_kw.as_ref()) {
        (Some(_), Some(_)) => {
            return Err(err(
                err_path,
                line,
                "TypeError",
                "select() got multiple values for argument 'where'",
            ));
        }
        (Some(v), None) | (None, Some(v)) => Some(v),
        (None, None) => None,
    };
    let filter_rc = match where_val {
        None | Some(Value::None) => None,
        Some(Value::Dict(d)) => Some(d),
        Some(other) => {
            return Err(err(
                err_path,
                line,
                "TypeError",
                format!(
                    "select() where argument must be a dict or None, not {}",
                    other.type_name()
                ),
            ));
        }
    };
    let db = db_load(host, db_path, err_path, line)?;
    let Some(table_val) = db_find_table(&db, table) else {
        return Ok(Value::List(Rc::new(RefCell::new(Vec::new()))));
    };
    let rows_rc = db_extract_rows(&table_val, table, err_path, line)?;
    let Some(filter_rc) = filter_rc else {
        return Ok(Value::List(rows_rc));
    };
    let filter = filter_rc.borrow();
    let mut matched = Vec::new();
    for row_val in rows_rc.borrow().iter() {
        let Value::Dict(row_rc) = row_val else {
            continue;
        };
        let row = row_rc.borrow();
        let ok = filter.iter().all(|(fk, fv)| {
            let rv = row
                .iter()
                .find(|(rk, _)| values_equal(rk, fk))
                .map(|(_, v)| v)
                .unwrap_or(&Value::None);
            values_equal(rv, fv)
        });
        if ok {
            matched.push(row_val.clone());
        }
    }
    Ok(Value::List(Rc::new(RefCell::new(matched))))
}

fn db_update(
    err_path: &str,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    host: &mut dyn Host,
    line: usize,
) -> EvalResult<Value> {
    no_kwargs("update", &kwargs, err_path, line)?;
    expect_arity("update", &args, 4, 4, err_path, line)?;
    let db_path = need_str("update", &args[0], err_path, line)?;
    let table = need_str("update", &args[1], err_path, line)?;
    let target_id = &args[2];
    let Value::Dict(patch_rc) = &args[3] else {
        return Err(err(
            err_path,
            line,
            "TypeError",
            format!("update() patch must be a dict, not {}", args[3].type_name()),
        ));
    };
    let db = db_load(host, db_path, err_path, line)?;
    let Some(table_val) = db_find_table(&db, table) else {
        return Ok(Value::Bool(false));
    };
    let rows_rc = db_extract_rows(&table_val, table, err_path, line)?;
    let mut found = false;
    {
        let patch = patch_rc.borrow();
        for row_val in rows_rc.borrow().iter() {
            if db_row_has_id(row_val, target_id) {
                let Value::Dict(row_rc) = row_val else {
                    continue;
                };
                let mut row = row_rc.borrow_mut();
                for (pk, pv) in patch.iter() {
                    if matches!(pk, Value::Str(s) if s == "id") {
                        continue;
                    }
                    dict_set(&mut row, pk.clone(), pv.clone());
                }
                found = true;
                break;
            }
        }
    }
    if !found {
        return Ok(Value::Bool(false));
    }
    db_save(host, db_path, db, err_path, line)?;
    Ok(Value::Bool(true))
}

fn db_delete(
    err_path: &str,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    host: &mut dyn Host,
    line: usize,
) -> EvalResult<Value> {
    no_kwargs("delete", &kwargs, err_path, line)?;
    expect_arity("delete", &args, 3, 3, err_path, line)?;
    let db_path = need_str("delete", &args[0], err_path, line)?;
    let table = need_str("delete", &args[1], err_path, line)?;
    let target_id = &args[2];
    let db = db_load(host, db_path, err_path, line)?;
    let Some(table_val) = db_find_table(&db, table) else {
        return Ok(Value::Bool(false));
    };
    let rows_rc = db_extract_rows(&table_val, table, err_path, line)?;
    let idx = rows_rc
        .borrow()
        .iter()
        .position(|row_val| db_row_has_id(row_val, target_id));
    let Some(i) = idx else {
        return Ok(Value::Bool(false));
    };
    rows_rc.borrow_mut().remove(i);
    db_save(host, db_path, db, err_path, line)?;
    Ok(Value::Bool(true))
}

fn db_tables(
    err_path: &str,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    host: &mut dyn Host,
    line: usize,
) -> EvalResult<Value> {
    no_kwargs("tables", &kwargs, err_path, line)?;
    expect_arity("tables", &args, 1, 1, err_path, line)?;
    let db_path = need_str("tables", &args[0], err_path, line)?;
    let db = db_load(host, db_path, err_path, line)?;
    let mut names: Vec<String> = db
        .into_iter()
        .filter_map(|(k, _)| match k {
            Value::Str(s) => Some(s),
            _ => None,
        })
        .collect();
    names.sort();
    let out = names.into_iter().map(Value::Str).collect();
    Ok(Value::List(Rc::new(RefCell::new(out))))
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().saturating_add(2) / 3 * 4);
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i] as u32;
        let has_b1 = i + 1 < bytes.len();
        let has_b2 = i + 2 < bytes.len();
        let b1 = if has_b1 { bytes[i + 1] as u32 } else { 0 };
        let b2 = if has_b2 { bytes[i + 2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if has_b1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if has_b2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

fn base64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn base64_decode(bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if bytes.len() % 4 != 0 {
        return Err("invalid Base64 length");
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    let last_chunk = bytes.len() - 4;
    let mut i = 0;
    while i < bytes.len() {
        let (c0, c1, c2, c3) = (bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]);
        let v0 = base64_val(c0).ok_or("invalid Base64 character")?;
        let v1 = base64_val(c1).ok_or("invalid Base64 character")?;
        let pad2 = c2 == b'=';
        let pad3 = c3 == b'=';
        if (pad2 || pad3) && i != last_chunk {
            return Err("invalid Base64 padding");
        }
        if pad2 && !pad3 {
            return Err("invalid Base64 padding");
        }
        let v2 = if pad2 {
            0
        } else {
            base64_val(c2).ok_or("invalid Base64 character")?
        };
        let v3 = if pad3 {
            0
        } else {
            base64_val(c3).ok_or("invalid Base64 character")?
        };
        if pad2 && (v1 & 0x0f) != 0 {
            return Err("invalid Base64 padding bits");
        }
        if pad3 && !pad2 && (v2 & 0x03) != 0 {
            return Err("invalid Base64 padding bits");
        }
        out.push((v0 << 2) | (v1 >> 4));
        if !pad2 {
            out.push(((v1 & 0x0f) << 4) | (v2 >> 2));
        }
        if !pad3 {
            out.push(((v2 & 0x03) << 6) | v3);
        }
        i += 4;
    }
    Ok(out)
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn url_quote(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for &b in text.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

fn url_unquote(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn run_new_project(host: &mut dyn Host, kind: &str, folder: &str) -> Result<(), String> {
    let (app_src, readme_src) = match kind {
        "cli" => (NEW_CLI_APP, NEW_CLI_README),
        "api" => (NEW_API_APP, NEW_API_README),
        "gui" => (NEW_GUI_APP, NEW_GUI_README),
        _ => {
            return Err(format!(
                "unknown template '{kind}' (expected api, gui, or cli)"
            ));
        }
    };
    if folder.is_empty() {
        return Err("project folder cannot be empty".to_string());
    }
    let trimmed = folder.trim_end_matches('/');
    let base = if trimmed.is_empty() { "/" } else { trimmed };
    let (app_path, readme_path) = if base == "/" {
        ("/app.py".to_string(), "/README.md".to_string())
    } else {
        (format!("{base}/app.py"), format!("{base}/README.md"))
    };
    host.make_folder(base)
        .map_err(|e| format!("cannot create folder '{folder}': {e}"))?;
    host.write_file(&app_path, app_src.as_bytes())
        .map_err(|e| format!("cannot write '{app_path}': {e}"))?;
    host.write_file(&readme_path, readme_src.as_bytes())
        .map_err(|e| format!("cannot write '{readme_path}': {e}"))?;
    host.write(&format!(
        "Projeto '{kind}' criado em {folder} (app.py, README.md)\n"
    ));
    Ok(())
}

const NEW_CLI_APP: &str = "\
# Aplicacao CLI em Python no vibeOS.
# Uso: python app.py [argumentos...]
import json
import sys


def main():
    args = sys.argv[1:]
    resultado = {
        \"ok\": True,
        \"programa\": sys.argv[0],
        \"argumentos\": args,
    }
    print(json.dumps(resultado))


if __name__ == \"__main__\":
    main()
";

const NEW_CLI_README: &str = "\
# Projeto CLI (vibeOS Python)

Modelo inicial de linha de comandos usando `sys.argv` e `json`.

## Como executar

```sh
python app.py
python app.py ola mundo
```
";

const NEW_API_APP: &str = "\
# API HTTP JSON em Python no vibeOS.
# Uso: python app.py
import db
import http
import json

DB_PATH = \"dados.db\"
TABELA = \"itens\"


def resposta_json(status, dados):
    return (status, \"application/json\", json.dumps(dados))


def atender(metodo, caminho):
    if caminho == \"/\":
        return resposta_json(200, {\"ok\": True, \"rotas\": [\"/\", \"/saude\", \"/itens\"]})
    if caminho == \"/saude\":
        return resposta_json(200, {\"ok\": True})
    if caminho == \"/itens\":
        return resposta_json(200, {\"itens\": db.select(DB_PATH, TABELA)})
    return resposta_json(404, {\"erro\": \"Rota nao encontrada\", \"caminho\": caminho})


def main():
    db.create_table(DB_PATH, TABELA)
    print(\"API Python na porta 8000. Ctrl+C para parar.\")
    http.serve(8000, atender)


if __name__ == \"__main__\":
    main()
";

const NEW_API_README: &str = "\
# Projeto API HTTP (vibeOS Python)

Modelo inicial de API HTTP JSON usando `http.serve`, `json` e `db`.

## Como executar

```sh
python app.py
```

Rotas iniciais:
- `GET /`
- `GET /saude`
- `GET /itens`
";

const NEW_GUI_APP: &str = "\
# Aplicacao grafica nativa em Python no vibeOS.
# Uso (no ambiente grafico): python app.py
import ui
import vibeos

LARGURA, ALTURA = 380, 220


def desenhar(win, cliques):
    agora = vibeos.date()[\"iso\"]
    mem_mb = vibeos.memory() // (1024 * 1024)
    win.clear(0x0F172A)
    win.rect(0, 0, LARGURA, 56, 0x1E293B)
    win.rect(0, 56, LARGURA, 3, 0x38BDF8)
    win.text(20, 16, \"App GUI vibeOS\", 0xF8FAFC, size=20)
    win.text(20, 76, f\"Data: {agora}\", 0xE2E8F0, size=14)
    win.text(20, 104, f\"RAM livre: {mem_mb} MiB\", 0x94A3B8, size=14)
    win.text(20, 140, f\"Cliques: {cliques}\", 0x4FD18B, size=16)
    win.text(20, 182, \"Clique na janela ou prima Esc para sair.\", 0x64748B, size=12)
    win.show()


def main():
    win = ui.window(\"App GUI vibeOS\", LARGURA, ALTURA)
    cliques = 0
    desenhar(win, cliques)
    while True:
        ev = win.wait(1000)
        if ev[\"type\"] == \"close\":
            break
        if ev[\"type\"] == \"key\" and ev[\"key\"] == \"Escape\":
            break
        if ev[\"type\"] == \"click\":
            cliques += 1
            desenhar(win, cliques)
        elif ev[\"type\"] == \"timeout\":
            desenhar(win, cliques)
    win.close()


if __name__ == \"__main__\":
    main()
";

const NEW_GUI_README: &str = "\
# Projeto GUI (vibeOS Python)

Modelo inicial de janela nativa usando `ui` e `vibeos`.

## Como executar

No ambiente grafico do vibeOS:

```sh
python app.py
```
";
