//! O número de uma linha leva também o do ficheiro, nos bits de cima, para um erro saber
//! dizer onde está. Serve à linguagem e ao Assembly.

use alloc::string::String;
use alloc::vec::Vec;

use super::abi::LINE_BITS;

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
