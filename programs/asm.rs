//! O assembler do vibeOS: lê um ficheiro .s, monta-o na memória e corre-o logo. Também o
//! pode guardar, e então é um programa como os outros.
#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod system;
#[path = "asm/assembler.rs"]
mod assembler;
#[path = "asm/constants.rs"]
mod constants;
#[path = "asm/encode.rs"]
mod encode;
#[path = "asm/image.rs"]
mod image;
#[path = "asm/syntax.rs"]
mod syntax;

use alloc::string::String;
use alloc::vec::Vec;
use assembler::{Assembled, Mistake};
use core::arch::asm;
use system::abi;

/// Onde ficam os programas guardados: o mesmo sítio dos que vêm com o sistema.
const ALONE: u64 = 0x40_0010_0000;

fn assemble(source: &str, base: u64) -> Result<Assembled, Mistake> {
    assembler::assemble(source, constants::CONSTANTS, base)
}

/// A primeira palavra, que entre aspas pode ter espaços, e o resto.
fn first(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    let (word, rest) = text.strip_prefix('"').and_then(|text| text.split_once('"')).unwrap_or_else(|| text.split_once(' ').unwrap_or((text, "")));
    (word, rest.trim())
}

#[no_mangle]
fn main() {
    let arguments = system::arguments();
    if let Some(request) = arguments.strip_prefix(abi::CHECK) {
        let source = request.split_once('\n').map_or("", |(_, source)| source);
        if let Err(Mistake { line, text }) = assemble(source, abi::LOADED) {
            system::report(&alloc::format!("{line}\n{text}"));
        }
        return;
    }
    let (word, rest) = first(&arguments);
    let (target, (name, rest)) = if word == "-o" {
        let (target, rest) = first(rest);
        (Some(target), first(rest))
    } else {
        (None, (word, rest))
    };
    if name.is_empty() {
        stop("escreve asm jogo.s para o correr, ou asm -o jogo jogo.s para fazer dele um programa");
    }
    let source = system::read_file(name).unwrap_or_else(|error| {
        let reason = match error {
            abi::NOT_FOUND => "não existe",
            abi::DENIED => "não deste autorização",
            _ => "não é um ficheiro",
        };
        stop(&alloc::format!("não consegui ler {name}: {reason}"))
    });
    let source = String::from_utf8(source).unwrap_or_else(|_| stop(&alloc::format!("não consegui ler {name}: não é texto")));
    let base = if target.is_some() { ALONE } else { abi::LOADED };
    let program = assemble(&source, base).unwrap_or_else(|Mistake { line, text }| stop(&alloc::format!("{name}, linha {line}: {text}")));
    let file = image::build(&program);
    let Some(target) = target else { run(name, rest, &program, &file) };
    match system::write_file(target, &file) {
        Ok(()) => println!("{target}: {} bytes. Corre-se com {}{target}", file.len(), if target.contains('/') { "" } else { "./" }),
        Err(abi::DENIED) => stop("não deste autorização para o guardar"),
        Err(_) => stop(&alloc::format!("não consegui guardar {target}")),
    }
}

fn run(name: &str, arguments: &str, program: &Assembled, file: &[u8]) -> ! {
    let entry = system::call(abi::LOAD, [file.as_ptr() as u64, file.len() as u64, arguments.as_ptr() as u64, arguments.len() as u64, 0, 0]);
    if entry < 0 {
        stop("o programa não cabe na memória");
    }
    // Para se saber em que linha está. Um .s não vai dizendo onde vai, por isso fica a zero.
    static LINE: u64 = 0;
    let places: Vec<u64> = program.places.iter().map(|(at, line)| u64::from(*at) | u64::from(*line) << 32).collect();
    system::call(abi::WATCH, [name.as_ptr() as u64, name.len() as u64, places.as_ptr() as u64, places.len() as u64, program.base, &raw const LINE as u64]);
    // Começa como qualquer programa: tudo a zeros.
    unsafe {
        asm!(
            ".irp n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,17,18,19,20,21,22,23,24,25,26,27,28,29,30",
            "mov x\\n, xzr",
            ".endr",
            ".irp n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31",
            "movi v\\n\\().2d, #0",
            ".endr",
            "br x16",
            in("x16") entry,
            options(noreturn),
        )
    }
}

fn stop(reason: &str) -> ! {
    println!("{reason}");
    system::exit(1)
}
