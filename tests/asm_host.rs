//! O assembler do vibeOS num programa deste computador: `tests/asm_random.py` compara o
//! que ele faz com o que faz o clang.

extern crate alloc;

#[path = "../src/abi.rs"]
#[allow(dead_code)]
mod abi;
#[path = "../programs/asm/assembler.rs"]
#[allow(dead_code)]
mod assembler;
#[path = "../programs/asm/encode.rs"]
mod encode;
#[path = "../programs/asm/instructions.rs"]
mod instructions;
#[path = "../programs/asm/macros.rs"]
mod macros;
#[path = "../programs/vibe/places.rs"]
#[allow(dead_code)]
mod places;
#[path = "../programs/asm/syntax.rs"]
mod syntax;
#[path = "../programs/asm/vectors.rs"]
mod vectors;

use std::io::Read;

fn assemble(source: &str) -> Result<assembler::Assembled, assembler::Mistake> {
    let mut read = |name: &str| std::fs::read(name).map_err(|error| error.to_string());
    assembler::assemble("a.s", source, &[], 0, &mut Vec::new(), &mut read)
}

fn main() {
    let mut source = String::new();
    std::io::stdin().read_to_string(&mut source).unwrap();
    // Com --linhas, cada linha é um programa: diz-se o número da instrução ou o erro.
    if std::env::args().any(|argument| argument == "--linhas") {
        for line in source.lines() {
            match assemble(&format!("{line}\nsitio:")) {
                Ok(made) => println!("{}", made.text.chunks(4).map(|word| format!("{:08x}", word.iter().rev().fold(0u32, |all, byte| all << 8 | u32::from(*byte)))).collect::<Vec<_>>().join(" ")),
                Err(mistake) => println!("! {}", mistake.text),
            }
        }
        return;
    }
    match assemble(&source) {
        Ok(made) => println!("{}\n{}\n{}", hex(&made.text), hex(&made.data), made.empty),
        Err(mistake) => println!("! {}: {}", mistake.line, mistake.text),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
