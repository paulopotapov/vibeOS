//! Interpretador nativo de Python 3 para o vibeOS.
#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod system;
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
use eval::{Host, Interpreter};
use parser::StmtKind;
use system::{abi, Connection};

struct VibeHost {
    listening_port: Option<u16>,
    conns: Vec<Option<Connection>>,
}

impl VibeHost {
    fn new() -> Self {
        Self {
            listening_port: None,
            conns: Vec::new(),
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
                    if let Some(next) = chars.next() {
                        arg.push(next);
                        continue;
                    }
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

#[no_mangle]
fn main() {
    let arguments = system::arguments();
    if let Some(request) = arguments.strip_prefix(abi::CHECK) {
        return check(request);
    }
    let args = parse_args(&arguments);
    let Some(path) = args.first().map(String::as_str) else {
        return repl();
    };
    if path.is_empty() {
        return repl();
    }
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
    let stmts = match parser::parse_source(&source) {
        Ok(s) => s,
        Err(err) => fail_syntax(path, err.line, &err.msg),
    };
    let mut interp = Interpreter::new(path);
    interp.set_argv(args.clone());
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
}
