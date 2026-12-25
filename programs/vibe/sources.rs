//! Junta num só programa um ficheiro e os que ele usa com `use "outro.vibe"`.
//!
//! O número de uma linha leva também o do ficheiro, nos bits de cima, para um erro
//! saber dizer onde está.

use alloc::string::String;
use alloc::vec::Vec;

use super::lexer::{self, mistake, Mistake};
use super::parser::{self, Program, StatementKind};

const LINE_BITS: u32 = 20;
const MAX_FILES: usize = 200;

/// Os ficheiros já lidos, pela ordem dos números.
#[derive(Clone, Default)]
pub struct Sources {
    pub names: Vec<String>,
}

/// O nome do ficheiro e a linha dentro dele.
pub fn place(names: &[String], line: u32) -> (&str, u32) {
    let name = names.get((line >> LINE_BITS) as usize).map_or("", String::as_str);
    (name, line & ((1 << LINE_BITS) - 1))
}

/// Como começa um erro: "jogo.vibe, linha 3: ". Numa linha solta do terminal, nada.
pub fn whereabouts(names: &[String], line: u32) -> String {
    match place(names, line) {
        ("", 1) => String::new(),
        ("", line) => alloc::format!("linha {line}: "),
        (name, line) => alloc::format!("{name}, linha {line}: "),
    }
}

/// `name`, escrito num ficheiro chamado `from`, visto de onde este se vê.
pub fn beside(from: &str, name: &str) -> String {
    let folder = from.rfind('/').map_or("", |at| &from[..at]);
    let full = if name.starts_with('/') || folder.is_empty() && !from.starts_with('/') { String::from(name) } else { alloc::format!("{folder}/{name}") };
    // Dois caminhos para o mesmo sítio têm de ficar iguais, ou lia-se duas vezes.
    let mut parts: Vec<&str> = Vec::new();
    for part in full.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => drop(parts.pop()),
            _ => parts.push(part),
        }
    }
    alloc::format!("{}{}", if full.starts_with('/') { "/" } else { "" }, parts.join("/"))
}

impl Sources {
    /// `read` vai buscar o texto de um ficheiro, ou diz porque não consegue.
    pub fn gather(&mut self, name: &str, source: &str, read: &mut dyn FnMut(&str) -> Result<String, String>) -> Result<Program, Mistake> {
        let mut whole = Program::default();
        self.add(name, source, read, &mut whole)?;
        Ok(whole)
    }

    fn add(&mut self, name: &str, source: &str, read: &mut dyn FnMut(&str) -> Result<String, String>, whole: &mut Program) -> Result<(), Mistake> {
        let number = self.names.len();
        self.names.push(String::from(name));
        if source.len() >= 1 << LINE_BITS {
            return mistake((number as u32) << LINE_BITS | 1, "este ficheiro é grande demais");
        }
        let program = parser::parse(&lexer::split_from(source, (number as u32) << LINE_BITS | 1)?)?;
        whole.structures.extend(program.structures);
        whole.functions.extend(program.functions);
        for statement in program.main {
            let StatementKind::Use(other) = &statement.kind else {
                whole.main.push(statement);
                continue;
            };
            let path = beside(name, other);
            // Cada um só conta uma vez, mesmo que dois se usem um ao outro.
            if self.names.contains(&path) {
                continue;
            }
            if self.names.len() >= MAX_FILES {
                return mistake(statement.line, "são ficheiros a mais");
            }
            let text = read(&path).or_else(|reason| mistake(statement.line, alloc::format!("não consegui ler {other}: {reason}")))?;
            self.add(&path, &text, read, whole)?;
        }
        Ok(())
    }
}
