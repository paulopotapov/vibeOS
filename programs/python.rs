//! Interpretador nativo de Python 3 para o vibeOS.
#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod system;
#[path = "../src/crypto/hash.rs"]
#[allow(dead_code)]
mod hash;
#[path = "python/lexer.rs"]
mod lexer;
#[path = "python/parser.rs"]
mod parser;
#[path = "python/eval.rs"]
mod eval;
#[path = "python/stdlib.rs"]
mod stdlib;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use eval::{Host, Interpreter, UiEvent};
use parser::StmtKind;
use system::{abi, Connection, Window};

struct VibeHost {
    listening_port: Option<u16>,
    conns: Vec<Option<Connection>>,
    windows: Vec<Option<Window>>,
}

impl VibeHost {
    fn new() -> Self {
        Self {
            listening_port: None,
            conns: Vec::new(),
            windows: Vec::new(),
        }
    }
}

impl Host for VibeHost {
    fn write(&mut self, s: &str) {
        system::write(s);
    }

    fn read_file(&mut self, path: &str) -> Result<Vec<u8>, String> {
        system::read_file(path).map_err(|code| describe_fs_error(code).to_string())
    }

    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
        system::write_file(path, data).map_err(|code| describe_fs_error(code).to_string())
    }

    fn read_line(&mut self, prompt: &str) -> Option<String> {
        system::read_line(prompt).ok()
    }

    fn time_ms(&self) -> u64 {
        system::time()
    }

    fn sleep_ms(&mut self, ms: u64) {
        system::sleep(ms);
    }

    fn random_u64(&mut self) -> u64 {
        system::random(u64::MAX)
    }

    fn make_folder(&mut self, path: &str) -> Result<(), String> {
        system::make_folder(path).map_err(|code| describe_fs_error(code).to_string())
    }

    fn file_exists(&mut self, path: &str) -> bool {
        system::file_revision(path).is_some()
    }

    fn net_listen(&mut self, port: u16) -> Result<(), String> {
        if self.listening_port == Some(port) {
            return Ok(());
        }
        system::listen(port).map_err(|code| describe_net_error(code).to_string())?;
        self.listening_port = Some(port);
        Ok(())
    }

    fn net_accept(&mut self, timeout_ms: u64) -> Option<u64> {
        let conn = Connection::accept(timeout_ms)?;
        if let Some(pos) = self.conns.iter().position(Option::is_none) {
            self.conns[pos] = Some(conn);
            Some(pos as u64)
        } else {
            let id = self.conns.len() as u64;
            self.conns.push(Some(conn));
            Some(id)
        }
    }

    fn net_read(&mut self, conn: u64, buf: &mut [u8]) -> Result<usize, String> {
        let Some(Some(c)) = self.conns.get_mut(conn as usize) else {
            return Err("invalid connection".to_string());
        };
        c.read(buf).map_err(|code| describe_net_error(code).to_string())
    }

    fn net_write(&mut self, conn: u64, data: &[u8]) -> Result<(), String> {
        let Some(Some(c)) = self.conns.get_mut(conn as usize) else {
            return Err("invalid connection".to_string());
        };
        c.write(data).map_err(|code| describe_net_error(code).to_string())
    }

    fn net_close(&mut self, conn: u64) {
        if let Some(slot) = self.conns.get_mut(conn as usize) {
            *slot = None;
        }
    }

    fn net_open(&mut self, host: &str, port: u16, secure: bool) -> Result<u32, String> {
        let conn = Connection::open(host, port, secure)
            .map_err(|code| describe_net_error(code).to_string())?;
        if let Some(pos) = self.conns.iter().position(Option::is_none) {
            self.conns[pos] = Some(conn);
            Ok(pos as u32)
        } else {
            let id = self.conns.len() as u32;
            self.conns.push(Some(conn));
            Ok(id)
        }
    }

    fn ui_open(&mut self, title: &str, width: i32, height: i32) -> Result<u64, String> {
        let win = Window::open(title, width, height)
            .map_err(|code| describe_ui_error(code).to_string())?;
        if let Some(pos) = self.windows.iter().position(Option::is_none) {
            self.windows[pos] = Some(win);
            Ok(pos as u64)
        } else {
            let id = self.windows.len() as u64;
            self.windows.push(Some(win));
            Ok(id)
        }
    }

    fn ui_fill(&mut self, win: u64, x: i32, y: i32, w: i32, h: i32, color: u32) {
        if let Some(Some(window)) = self.windows.get(win as usize) {
            window.fill(x, y, w, h, color);
        }
    }

    fn ui_circle(&mut self, win: u64, x: i32, y: i32, r: i32, color: u32) {
        if let Some(Some(window)) = self.windows.get(win as usize) {
            window.circle(x, y, r, color);
        }
    }

    fn ui_line(&mut self, win: u64, x1: i32, y1: i32, x2: i32, y2: i32, color: u32) {
        if let Some(Some(window)) = self.windows.get(win as usize) {
            window.line((x1, y1), (x2, y2), color);
        }
    }

    fn ui_text(&mut self, win: u64, x: i32, y: i32, size: i32, color: u32, text: &str) {
        if let Some(Some(window)) = self.windows.get(win as usize) {
            window.text(x, y, size, color, text);
        }
    }

    fn ui_show(&mut self, win: u64) {
        if let Some(Some(window)) = self.windows.get(win as usize) {
            window.show();
        }
    }

    fn ui_wait(&mut self, win: u64, timeout_ms: u64) -> UiEvent {
        let Some(Some(window)) = self.windows.get_mut(win as usize) else {
            return UiEvent::Close;
        };
        match window.wait(timeout_ms) {
            None => UiEvent::Timeout,
            Some((abi::EVENT_CLOSE, _, _)) => UiEvent::Close,
            Some((abi::EVENT_PRESS, x, y)) => UiEvent::Click { x, y },
            Some((abi::EVENT_KEY, code, _)) => UiEvent::Key(key_name(code as u32)),
            Some((abi::EVENT_RESIZED, width, height)) => UiEvent::Resized { width, height },
            Some(_) => UiEvent::Timeout,
        }
    }

    fn ui_close(&mut self, win: u64) {
        if let Some(slot) = self.windows.get_mut(win as usize) {
            *slot = None;
        }
    }

    fn local_date(&mut self) -> (i32, u8, u8, u8, u8, u8) {
        seconds_to_datetime(system::local(system::date()))
    }

    fn memory_free(&mut self) -> u64 {
        system::memory_free() as u64
    }

    fn clipboard_get(&mut self) -> String {
        system::clipboard()
    }

    fn clipboard_set(&mut self, text: &str) {
        let _ = system::copy(text);
    }
}

fn seconds_to_datetime(secs: u64) -> (i32, u8, u8, u8, u8, u8) {
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = era * 400 + year + u64::from(month <= 2);
    let hour = rem / 3_600;
    let minute = (rem / 60) % 60;
    let second = rem % 60;
    (year as i32, month as u8, day as u8, hour as u8, minute as u8, second as u8)
}

fn describe_ui_error(code: i64) -> &'static str {
    match code {
        abi::BAD_ARGUMENT => "Invalid window dimensions or arguments",
        abi::REFUSED => "Window refused (desktop not running or window already open)",
        _ => "Window error",
    }
}

fn key_name(code: u32) -> String {
    match code {
        abi::KEY_ENTER => "Enter".to_string(),
        abi::KEY_TAB => "Tab".to_string(),
        abi::KEY_BACKSPACE => "Backspace".to_string(),
        abi::KEY_DELETE => "Delete".to_string(),
        abi::KEY_ESCAPE => "Escape".to_string(),
        abi::KEY_UP => "Up".to_string(),
        abi::KEY_DOWN => "Down".to_string(),
        abi::KEY_LEFT => "Left".to_string(),
        abi::KEY_RIGHT => "Right".to_string(),
        abi::KEY_HOME => "Home".to_string(),
        abi::KEY_END => "End".to_string(),
        abi::KEY_PAGE_UP => "PageUp".to_string(),
        abi::KEY_PAGE_DOWN => "PageDown".to_string(),
        c if c >= abi::KEY_CTRL => char::from_u32(c - abi::KEY_CTRL)
            .map(|ch| format!("Ctrl+{ch}"))
            .unwrap_or_default(),
        c => char::from_u32(c).map(|ch| ch.to_string()).unwrap_or_default(),
    }
}

fn describe_fs_error(code: i64) -> &'static str {
    match code {
        abi::NOT_FOUND => "No such file or directory",
        abi::DENIED => "Permission denied",
        abi::NO_ROOM => "No space left on device",
        _ => "I/O error",
    }
}

fn describe_net_error(code: i64) -> &'static str {
    match code {
        abi::DENIED => "Permission denied",
        abi::INTERRUPTED => "Interrupted",
        abi::NO_NETWORK => "Network is unreachable",
        abi::NO_SUCH_NAME => "Name or service not known",
        abi::NO_ROOM => "No buffer space available",
        abi::NO_ANSWER => "Timed out",
        abi::NOBODY_THERE => "Connection refused",
        abi::CUT => "Connection reset by peer",
        abi::NOT_SECURE => "TLS handshake failed",
        abi::DAMAGED => "Corrupted TLS record",
        abi::UNTRUSTED => "Untrusted TLS certificate",
        abi::WRONG_NAME => "TLS certificate hostname mismatch",
        abi::EXPIRED => "TLS certificate expired",
        abi::BAD_ARGUMENT => "Invalid argument or port already in use",
        _ => "Network error",
    }
}

fn check(request: &str) {
    let (_path, source) = request.split_once('\n').unwrap_or((request, ""));
    if let Err(err) = parser::parse_source(source) {
        system::report(&format!("{}\nSyntaxError: {}", err.line, err.msg));
    }
}

fn parse_args(arguments: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut chars = arguments.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_ascii_whitespace()) {
            chars.next();
        }
        if chars.peek().is_none() {
            break;
        }
        let mut arg = String::new();
        if chars.peek() == Some(&'"') {
            chars.next();
            while let Some(ch) = chars.next() {
                if ch == '"' {
                    break;
                }
                if ch == '\\' {
                    if let Some(&next) = chars.peek() {
                        if next == '"' || next == '\\' {
                            arg.push(next);
                            chars.next();
                            continue;
                        }
                    }
                }
                arg.push(ch);
            }
        } else if chars.peek() == Some(&'\'') {
            chars.next();
            while let Some(ch) = chars.next() {
                if ch == '\'' {
                    break;
                }
                arg.push(ch);
            }
        } else {
            while let Some(&ch) = chars.peek() {
                if ch.is_ascii_whitespace() {
                    break;
                }
                arg.push(ch);
                chars.next();
            }
        }
        args.push(arg);
    }
    args
}

fn repl() {
    let mut interp = Interpreter::new("<stdin>");
    interp.set_argv(alloc::vec![String::new()]);
    let mut host = VibeHost::new();
    loop {
        let Ok(first) = system::read_line(">>> ") else {
            break;
        };
        if first.trim().is_empty() {
            continue;
        }
        let mut buf = first.clone();
        buf.push('\n');
        if needs_continuation(&first) {
            loop {
                let Ok(next) = system::read_line("... ") else {
                    break;
                };
                if next.is_empty() {
                    break;
                }
                buf.push_str(&next);
                buf.push('\n');
            }
        }
        let stmts = match parser::parse_source(&buf) {
            Ok(s) => s,
            Err(err) => {
                system::write(&format!(
                    "{}\n",
                    eval::format_syntax_error("<stdin>", err.line, &err.msg)
                ));
                continue;
            }
        };
        let last_is_expr = matches!(stmts.last().map(|s| &s.kind), Some(StmtKind::Expr(_)));
        match interp.eval_module(&stmts, &mut host) {
            Ok(val) if last_is_expr && !matches!(val, eval::Value::None) => {
                match interp.format_repl_value(&val, &mut host) {
                    Ok(repr) => system::write(&format!("{repr}\n")),
                    Err(err) => system::write(&format!("{}\n", err.format())),
                }
            }
            Ok(_) => {}
            Err(err) => {
                if let Some(code) = err.exit_code {
                    if !err.msg.is_empty() {
                        system::write(&format!("{}\n", err.msg));
                    }
                    system::exit(code);
                }
                system::write(&format!("{}\n", err.format()));
            }
        }
    }
}

fn needs_continuation(line: &str) -> bool {
    let trimmed = line.trim_end();
    if trimmed.ends_with(':') || trimmed.ends_with('\\') {
        return true;
    }
    let mut depth = 0i32;
    let mut in_str: Option<u8> = None;
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_str {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                in_str = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'#' => break,
            b'\'' | b'"' => in_str = Some(b),
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    depth > 0
}

fn fail_syntax(path: &str, line: usize, msg: &str) -> ! {
    let full = format!("{}\n", eval::format_syntax_error(path, line, msg));
    system::write(&full);
    system::report(&format!("{line}\nSyntaxError: {msg}"));
    system::exit(1)
}

fn run_source(path: &str, source: &str, argv: Vec<String>) -> ! {
    let stmts = match parser::parse_source(source) {
        Ok(s) => s,
        Err(err) => fail_syntax(path, err.line, &err.msg),
    };
    let mut interp = Interpreter::new(path);
    interp.set_argv(argv);
    let mut host = VibeHost::new();
    if let Err(err) = interp.eval_module(&stmts, &mut host) {
        if let Some(code) = err.exit_code {
            if !err.msg.is_empty() {
                system::write(&format!("{}\n", err.msg));
            }
            system::exit(code);
        }
        system::write(&format!("{}\n", err.format()));
        system::report(&format!("{}\n{}", err.line, err.short_msg()));
        system::exit(1);
    }
    system::exit(0);
}

#[no_mangle]
fn main() {
    let arguments = system::arguments();
    if let Some(request) = arguments.strip_prefix(abi::CHECK) {
        return check(request);
    }
    let args = parse_args(&arguments);
    let Some(first) = args.first().map(String::as_str) else {
        return repl();
    };
    if first.is_empty() {
        return repl();
    }
    if first == "--version" || first == "-V" {
        system::write("Python 3.12.0 (vibeOS native)\n");
        system::exit(0);
    }
    if first == "-c" {
        let Some(code) = args.get(1) else {
            system::write("python: Argument expected for the -c option\n");
            system::exit(1);
        };
        let mut py_argv = alloc::vec![String::from("-c")];
        py_argv.extend_from_slice(&args[2..]);
        run_source("<string>", code, py_argv);
    }
    if first == "-m" {
        let Some(module) = args.get(1) else {
            system::write("python: Argument expected for the -m option\n");
            system::exit(1);
        };
        if module == "http.server" {
            let mut port: u16 = 8000;
            let mut port_set = false;
            let mut once = false;
            for opt in &args[2..] {
                if opt == "--once" {
                    once = true;
                } else if !port_set {
                    match opt.parse::<u16>() {
                        Ok(p) if p >= 1 => {
                            port = p;
                            port_set = true;
                        }
                        _ => {
                            system::write(&format!(
                                "python: invalid port or argument for http.server: '{opt}'\n"
                            ));
                            system::exit(1);
                        }
                    }
                } else {
                    system::write(&format!(
                        "python: unexpected argument for http.server: '{opt}'\n"
                    ));
                    system::exit(1);
                }
            }
            let mut host = VibeHost::new();
            if let Err(msg) = stdlib::run_http_server(&mut host, port, once) {
                system::write(&format!("python: {msg}\n"));
                system::report(&format!("0\n{msg}"));
                system::exit(1);
            }
            system::exit(0);
        }
        if module == "new" {
            if args.len() != 4 {
                let msg = "usage: python -m new <api|gui|cli> <folder>";
                system::write(&format!("python: {msg}\n"));
                system::report(&format!("0\n{msg}"));
                system::exit(1);
            }
            let mut host = VibeHost::new();
            if let Err(msg) = stdlib::run_new_project(&mut host, &args[2], &args[3]) {
                system::write(&format!("python: {msg}\n"));
                system::report(&format!("0\n{msg}"));
                system::exit(1);
            }
            system::exit(0);
        }
        let rel = format!("{}.py", module.replace('.', "/"));
        let bytes = match system::read_file(&rel) {
            Ok(data) => data,
            Err(code) => {
                let msg = if code == abi::NOT_FOUND {
                    format!("No module named {module}")
                } else {
                    format!("can't open module '{module}': {}", describe_fs_error(code))
                };
                system::write(&format!("python: {msg}\n"));
                system::report(&format!("0\n{msg}"));
                system::exit(1);
            }
        };
        let source = match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(_) => {
                let msg = format!("file '{rel}' is not valid UTF-8");
                system::write(&format!("python: {msg}\n"));
                system::report(&format!("0\n{msg}"));
                system::exit(1);
            }
        };
        let mut py_argv = alloc::vec![rel.clone()];
        py_argv.extend_from_slice(&args[2..]);
        run_source(&rel, &source, py_argv);
    }
    if first == "-" {
        let bytes = system::given();
        let source = match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(_) => {
                let msg = "stdin is not valid UTF-8";
                system::write(&format!("python: {msg}\n"));
                system::report(&format!("0\n{msg}"));
                system::exit(1);
            }
        };
        run_source("<stdin>", &source, args.clone());
    }
    let path = first;
    let bytes = match system::read_file(path) {
        Ok(data) => data,
        Err(code) => {
            let reason = describe_fs_error(code);
            let msg = format!("can't open file '{path}': {reason}");
            system::write(&format!("python: {msg}\n"));
            system::report(&format!("0\n{msg}"));
            system::exit(1);
        }
    };
    let source = match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(_) => {
            let msg = format!("file '{path}' is not valid UTF-8");
            system::write(&format!("python: {msg}\n"));
            system::report(&format!("0\n{msg}"));
            system::exit(1);
        }
    };
    run_source(path, &source, args.clone());
}
