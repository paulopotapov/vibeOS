//! A linguagem do vibeOS: compila um ficheiro .vibe para código de máquina, na
//! memória, e corre-o logo.
#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod system;
#[path = "vibe/arm.rs"]
mod arm;
#[path = "vibe/builtins.rs"]
mod builtins;
#[path = "vibe/compiler.rs"]
mod compiler;
#[path = "../src/http.rs"]
#[allow(dead_code)]
mod http;
#[path = "vibe/lexer.rs"]
mod lexer;
#[path = "../src/maths.rs"]
#[allow(dead_code)]
mod maths;
mod music;
#[path = "vibe/parser.rs"]
mod parser;
#[path = "vibe/runtime.rs"]
mod runtime;

use alloc::string::String;
use lexer::Mistake;
use system::abi;

fn compile(source: &str) -> Result<compiler::Compiled, Mistake> {
    let program = parser::parse(&lexer::split(source)?)?;
    compiler::compile(&program)
}

#[no_mangle]
fn main() {
    let arguments = system::arguments();
    // Entre aspas, o nome pode ter espaços.
    let (name, rest) = match arguments.strip_prefix('"').and_then(|text| text.split_once('"')) {
        Some(found) => found,
        None => arguments.split_once(' ').unwrap_or((&arguments, "")),
    };
    if name.is_empty() {
        println!("Diz que ficheiro queres correr, por exemplo: vibe jogo.vibe");
        println!("Em /exemplos há alguns, e linguagem.md explica como se escrevem.");
        return;
    }
    let source = match system::read_file(name).map(String::from_utf8) {
        Ok(Ok(source)) => source,
        Ok(Err(_)) => stop("este ficheiro não é texto"),
        Err(abi::NOT_FOUND) => stop("não encontro esse ficheiro"),
        Err(_) => stop("não consigo ler esse ficheiro"),
    };
    match compile(&source) {
        Ok(program) => {
            drop(source);
            runtime::run(name, program, rest.split_whitespace().map(String::from).collect());
        }
        Err(Mistake { line, text }) => stop(&alloc::format!("{name}, linha {line}: {text}")),
    }
}

fn stop(reason: &str) -> ! {
    println!("{reason}");
    system::exit(1)
}
