//! Pergunta ao utilizador se um programa pode fazer algo, e guarda as respostas. As
//! regras estão em `rights.rs`.

use alloc::string::String;
use alloc::vec::Vec;

use crate::apps::question::{self, Answer};
use crate::fs::Error;
use crate::keys::Key;
use crate::program::Program;
use crate::rights::{self, Verdict, Wish, PATH};
use crate::terminal::{self, Keyboard};
use crate::{abi, files, scheduler};

pub fn saved() -> String {
    files::with(|fs| fs.read(PATH)).map(|data| String::from_utf8_lossy(&data).into_owned()).unwrap_or_default()
}

fn save(lines: &[&str]) -> Result<(), Error> {
    let text: String = lines.iter().flat_map(|line| [line, "\n"]).collect();
    files::with(|fs| fs.write(PATH, text.as_bytes()))
}

fn add(line: &str) -> Result<(), Error> {
    let old = saved();
    let mut lines: Vec<&str> = old.lines().filter(|old| *old != line).collect();
    lines.push(line);
    save(&lines)
}

/// Deixa um programa fazer tudo daqui em diante. Falso se o nome dele não der para guardar.
pub fn allow_all(who: &str) -> Result<bool, Error> {
    rights::line(who, rights::ALL).map_or(Ok(false), |line| add(&line).map(|()| true))
}

/// Esquece só uma resposta, tal como `saved` a mostra.
pub fn forget_line(line: &str) -> Result<(), Error> {
    let old = saved();
    save(&old.lines().filter(|other| *other != line).collect::<Vec<&str>>())
}

/// Esquece o que se respondeu sobre um programa. Devolve quantas respostas eram.
pub fn forget(who: &str) -> Result<usize, Error> {
    let old = saved();
    let lines: Vec<&str> = old.lines().filter(|line| line.split_once(" = ").is_none_or(|(name, _)| name != who)).collect();
    let count = old.lines().count() - lines.len();
    if count > 0 {
        save(&lines)?;
    }
    Ok(count)
}

/// O programa pode fazer isto? Se não se souber, pergunta e espera pela resposta.
pub fn check(program: &mut Program, wish: Wish<'_>) -> Result<(), i64> {
    match program.rights.judge(wish, saved) {
        Verdict::Yes => return Ok(()),
        Verdict::No => return Err(abi::DENIED),
        Verdict::Ask => {}
    }
    let who = shorten(program.rights.who());
    let what = match wish {
        Wish::Read(path) => alloc::format!("ler {}", shorten(path)),
        Wish::Write(path) if path.ends_with(".vibe") => alloc::format!("mudar o programa {}", shorten(path)),
        Wish::Write(path) => alloc::format!("mudar {}", shorten(path)),
        Wish::Connect(host) => alloc::format!("ligar-se a {}", shorten(host)),
        Wish::Listen(port) => alloc::format!("atender quem ligar para a porta {port}"),
    };
    let line = program.rights.line(wish);
    // Pergunta-se onde o utilizador está a olhar.
    let in_window = program.window.is_some() || scheduler::terminal() != terminal::SERIAL;
    let answer = if in_window { question::ask(&who, &what, line.is_some()) } else { ask_in_terminal(&who, &what, line.is_some()) };
    if scheduler::is_doomed() {
        return Err(abi::INTERRUPTED);
    }
    program.rights.remember(wish, answer != Answer::No);
    if let (Answer::Always, Some(line)) = (answer, line) {
        // Sem disco, ou com ele cheio, fica só para esta vez.
        let _ = add(&line);
    }
    if answer == Answer::No { Err(abi::DENIED) } else { Ok(()) }
}

/// Um nome que caiba na pergunta. O fim é o que melhor o distingue.
fn shorten(name: &str) -> String {
    const MOST: usize = 56;
    let clean: Vec<char> = name.chars().map(|letter| if letter.is_control() { '?' } else { letter }).collect();
    match clean.len().checked_sub(MOST) {
        None | Some(0) => clean.into_iter().collect(),
        Some(extra) => core::iter::once('…').chain(clean.into_iter().skip(extra + 1)).collect(),
    }
}

fn ask_in_terminal(who: &str, what: &str, can_save: bool) -> Answer {
    // O que já estava escrito era para outra coisa.
    terminal::forget_typed();
    let always = if can_save { ", [t]odas as vezes" } else { "" };
    terminal::write_past_pipes(&alloc::format!("\x1b[0m\r\n{who} quer {what}.\r\n[s]im, desta vez{always}, ou [n]ao? "));
    let mut keyboard = Keyboard::default();
    let (answer, shown) = loop {
        match keyboard.read() {
            Key::Char('s' | 'S') => break (Answer::Once, "sim"),
            Key::Char('t' | 'T') if can_save => break (Answer::Always, "todas as vezes"),
            Key::Char('n' | 'N') | Key::Escape | Key::Ctrl('c') => break (Answer::No, "nao"),
            _ => {}
        }
    };
    terminal::write_past_pipes(&alloc::format!("{shown}\r\n"));
    answer
}
