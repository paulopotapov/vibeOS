//! As preferências do utilizador: um ficheiro de texto no disco, com uma linha
//! `nome = valor` por cada uma. Pode ser mudado à mão no editor.

use alloc::string::String;

use crate::files;
use crate::fs::Error;

pub const PATH: &str = "/definicoes.txt";

fn read() -> Result<String, Error> {
    match files::with(|fs| fs.read(PATH)) {
        Ok(data) => Ok(String::from_utf8_lossy(&data).into_owned()),
        Err(Error::NotFound) => Ok(String::new()),
        Err(error) => Err(error),
    }
}

/// O valor de uma linha, se for a deste nome.
fn value<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let (found, value) = line.split_once('=')?;
    (found.trim() == name).then(|| value.trim())
}

pub fn get(name: &str) -> Option<String> {
    read().ok()?.lines().rev().find_map(|line| value(line, name)).map(String::from)
}

/// Muda uma preferência sem mexer nas outras linhas.
pub fn set(name: &str, new: &str) -> Result<(), Error> {
    let mut text = String::new();
    for line in read()?.lines().filter(|line| value(line, name).is_none()) {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(&alloc::format!("{name} = {new}\n"));
    files::with(|fs| fs.write(PATH, text.as_bytes()))
}
