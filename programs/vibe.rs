//! A linguagem do vibeOS: compila um ficheiro .vibe para código de máquina, na
//! memória, e corre-o logo.
#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod system;
#[path = "vibe/arm.rs"]
mod arm;
#[path = "vibe/autopsy.rs"]
mod autopsy;
#[path = "vibe/builtins.rs"]
mod builtins;
#[path = "vibe/compiler.rs"]
mod compiler;
#[path = "vibe/gui.rs"]
mod gui;
#[path = "../src/http.rs"]
#[allow(dead_code)]
mod http;
#[path = "vibe/lexer.rs"]
mod lexer;
#[path = "../src/picture/mod.rs"]
#[allow(dead_code)] // Cada programa usa só uma parte.
mod picture;
#[path = "vibe/sprites.rs"]
mod sprites;
#[path = "vibe/live.rs"]
mod live;
#[path = "../src/maths.rs"]
#[allow(dead_code)]
mod maths;
mod music;
#[path = "vibe/parser.rs"]
mod parser;
#[path = "vibe/places.rs"]
mod places;
#[path = "vibe/registers.rs"]
mod registers;
#[path = "vibe/reload.rs"]
mod reload;
#[path = "vibe/runtime.rs"]
mod runtime;
#[path = "vibe/sources.rs"]
mod sources;

use alloc::string::String;
use lexer::Mistake;
use sources::Sources;
use system::abi;

fn read(name: &str) -> Result<String, String> {
    match system::read_file(name).map(String::from_utf8) {
        Ok(Ok(source)) => Ok(source),
        Ok(Err(_)) => Err("não é texto".into()),
        Err(abi::NOT_FOUND) => Err("não existe".into()),
        Err(abi::DENIED) => Err("não deste autorização".into()),
        Err(_) => Err("não é um ficheiro".into()),
    }
}

fn compile(sources: &mut Sources, name: &str, source: &str) -> Result<(parser::Program, compiler::Compiled), Mistake> {
    let program = sources.gather(name, source, &mut read)?;
    let compiled = compiler::compile(&program)?;
    Ok((program, compiled))
}

/// Só confere o programa, sem o correr. O texto dele vem logo a seguir ao nome, porque
/// o do editor pode ainda não estar guardado, e a resposta é a linha e o erro.
fn check(request: &str) {
    let (name, source) = request.split_once('\n').unwrap_or((request, ""));
    let mut sources = Sources::default();
    let Err(Mistake { line, text }) = compile(&mut sources, name, source) else { return };
    let (file, line) = places::place(&sources.names, line);
    // Um erro noutro ficheiro não tem linha neste.
    system::report(&if file == name { alloc::format!("{line}\n{text}") } else { alloc::format!("0\n{file}, linha {line}: {text}") });
}

#[no_mangle]
fn main() {
    let arguments = system::arguments();
    if let Some(request) = arguments.strip_prefix(abi::CHECK) {
        return check(request);
    }
    // Entre aspas, o nome pode ter espaços.
    let (name, rest) = match arguments.strip_prefix('"').and_then(|text| text.split_once('"')) {
        Some(found) => found,
        None => arguments.split_once(' ').unwrap_or((&arguments, "")),
    };
    if name.is_empty() {
        return live::run();
    }
    let source = read(name).unwrap_or_else(|reason| stop(&alloc::format!("não consegui ler {name}: {reason}")));
    let mut sources = Sources::default();
    match compile(&mut sources, name, &source) {
        Ok((program, compiled)) => {
            drop(source);
            runtime::run(sources.names, program, compiled, rest.split_whitespace().map(String::from).collect());
        }
        Err(Mistake { line, text }) => {
            stop(&alloc::format!("{}{text}", places::whereabouts(&sources.names, line)))
        }
    }
}

fn stop(reason: &str) -> ! {
    println!("{reason}");
    system::exit(1)
}
