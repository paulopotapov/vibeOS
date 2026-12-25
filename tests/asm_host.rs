//! O assembler do vibeOS num programa deste computador: `tests/asm_random.py` compara o
//! que ele faz com o que faz o clang.

extern crate alloc;

#[path = "../programs/asm/assembler.rs"]
mod assembler;
#[path = "../programs/asm/encode.rs"]
mod encode;
#[path = "../programs/asm/syntax.rs"]
mod syntax;

use std::io::Read;

fn main() {
    let mut source = String::new();
    std::io::stdin().read_to_string(&mut source).unwrap();
    // Com --linhas, cada linha é um programa: diz-se o número da instrução ou o erro.
    if std::env::args().any(|argument| argument == "--linhas") {
        for line in source.lines() {
            match assembler::assemble(&format!("{line}\nsitio:"), &[], 0) {
                Ok(made) => println!("{}", made.text.chunks(4).map(|word| format!("{:08x}", word.iter().rev().fold(0u32, |all, byte| all << 8 | u32::from(*byte)))).collect::<Vec<_>>().join(" ")),
                Err(mistake) => println!("! {}", mistake.text),
            }
        }
        return;
    }
    match assembler::assemble(&source, &[], 0) {
        Ok(made) => println!("{}\n{}\n{}", hex(&made.text), hex(&made.data), made.empty),
        Err(mistake) => println!("! {}: {}", mistake.line, mistake.text),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
