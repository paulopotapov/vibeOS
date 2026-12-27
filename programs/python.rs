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

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use eval::{Host, Interpreter};
use parser::StmtKind;
use system::abi;

struct VibeHost;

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
}

fn describe_fs_error(code: i64) -> &'static str {
    match code {
        abi::NOT_FOUND => "No such file or directory",
        abi::DENIED => "Permission denied",
        abi::NO_ROOM => "No space left on device",
        _ => "I/O error",
    }
}

fn check(request: &str) {
    let (_path, source) = request.split_once('\n').unwrap_or((request, ""));
    if let Err(err) = parser::parse_source(source) {
        system::report(&format!("{}\nSyntaxError: {}", err.line, err.msg));
    }
}

fn parse_path(arguments: &str) -> &str {
    match arguments.strip_prefix('"').and_then(|rest| rest.split_once('"')) {
        Some((path, _)) => path,
        None => arguments.split_once(' ').map_or(arguments, |(path, _)| path),
    }
}

fn repl() {
    let mut interp = Interpreter::new("<stdin>");
    let mut host = VibeHost;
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
                system::write(&format!("{}\n", eval::value_repr(&val)));
            }
            Ok(_) => {}
            Err(err) => {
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
    let path = parse_path(&arguments);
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
    let mut host = VibeHost;
    if let Err(err) = interp.eval_module(&stmts, &mut host) {
        system::write(&format!("{}\n", err.format()));
        system::report(&format!("{}\n{}", err.line, err.short_msg()));
        system::exit(1);
    }
}
