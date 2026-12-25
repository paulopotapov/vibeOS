//! A linguagem escrita linha a linha no terminal: cada uma corre logo, e o que se
//! guardou numa fica para as seguintes.

use super::compiler::Compiler;
use super::lexer::{self, Mistake, Placed, Token};
use super::sources::{self, Sources};
use super::{runtime, system};

/// Quantas chavetas e parênteses ainda faltam fechar. Num texto com três aspas por
/// fechar também falta algo.
fn is_unfinished(source: &str) -> bool {
    fn open(tokens: &[Placed]) -> i32 {
        let one = |token: &Token| match token {
            Token::Symbol("{" | "(" | "[") => 1,
            Token::Symbol("}" | ")" | "]") => -1,
            _ => 0,
        };
        tokens.iter().map(|placed| one(&placed.token)).sum()
    }
    match lexer::split_from(source, 1) {
        Ok(tokens) => open(&tokens) > 0,
        Err(_) => source.matches("\"\"\"").count() % 2 == 1,
    }
}

pub fn run() {
    println!("Escreve uma linha e vê logo o resultado, por exemplo 2 + 3. exit() sai.");
    let mut compiler = Compiler::new(true);
    let mut sources = Sources::default();
    runtime::prepare(alloc::vec::Vec::new());
    loop {
        let Ok(mut text) = system::read_line("vibe> ") else { return };
        while is_unfinished(&text) {
            match system::read_line("  ... ") {
                // Uma linha vazia mostra o erro, para não se ficar preso.
                Ok(line) if !line.trim().is_empty() => {
                    text.push('\n');
                    text.push_str(&line);
                }
                _ => break,
            }
        }
        // Se a linha tiver um erro, fica tudo como estava.
        let (mut next, mut files) = (compiler.clone(), sources.clone());
        let compiled = files.gather("", &text, &mut super::read).and_then(|program| next.add(&program));
        match compiled {
            Ok(compiled) => {
                (compiler, sources) = (next, files);
                runtime::run_part(sources.names.clone(), compiled);
            }
            Err(Mistake { line, text }) => println!("{}{text}", sources::whereabouts(&files.names, line)),
        }
    }
}
