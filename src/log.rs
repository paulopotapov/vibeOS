//! Registo do que acabou de acontecer: o que correu, se deu certo e porquê não.
//! Guarda os últimos 64 acontecimentos em memória fixa; o mais antigo sai
//! quando entra um novo. Só o kernel escreve aqui.

use core::fmt::{self, Write};

use crate::{clock, terminal};

pub const CAPACITY: usize = 64;
const WHAT_SIZE: usize = 128; // Uma linha completa do terminal.
const REASON_SIZE: usize = 160;

#[derive(Clone, Copy)]
pub enum Error {
    UnknownCommand,
    InvalidValue,
    InvalidText,
    BootFailed,
    CpuException,
    KernelPanic,
}

impl Error {
    pub fn name(self) -> &'static str {
        match self {
            Error::UnknownCommand => "comando_desconhecido",
            Error::InvalidValue => "valor_invalido",
            Error::InvalidText => "texto_invalido",
            Error::BootFailed => "arranque_falhou",
            Error::CpuException => "excecao_cpu",
            Error::KernelPanic => "kernel_panic",
        }
    }
}

#[derive(Clone, Copy)]
enum Outcome {
    /// Começou e ainda não acabou. Num crash, aponta o comando que o apanhou.
    Running,
    Ok,
    Failed(Error),
}

/// Texto de tamanho fixo. O que não cabe é cortado e assinalado com "...".
#[derive(Clone, Copy)]
struct Text<const N: usize> {
    bytes: [u8; N],
    len: usize,
    cut: bool,
}

impl<const N: usize> Text<N> {
    const EMPTY: Self = Self { bytes: [0; N], len: 0, cut: false };

    fn new(content: fmt::Arguments<'_>) -> Self {
        let mut text = Self::EMPTY;
        let _ = text.write_fmt(content);
        text
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("?")
    }
}

impl<const N: usize> Write for Text<N> {
    fn write_str(&mut self, content: &str) -> fmt::Result {
        for character in content.chars() {
            let size = character.len_utf8();
            if self.cut || self.len + size > N {
                self.cut = true;
                break;
            }
            character.encode_utf8(&mut self.bytes[self.len..self.len + size]);
            self.len += size;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Entry {
    milliseconds: u64,
    what: Text<WHAT_SIZE>,
    outcome: Outcome,
    reason: Text<REASON_SIZE>,
}

struct Log {
    entries: [Entry; CAPACITY],
    total: usize,
}

const EMPTY: Entry = Entry {
    milliseconds: 0,
    what: Text::EMPTY,
    outcome: Outcome::Running,
    reason: Text::EMPTY,
};

static mut LOG: Log = Log { entries: [EMPTY; CAPACITY], total: 0 };

/// Acontecimento em curso, devolvido por `begin` e fechado por `finish`.
pub struct Event(usize);

fn log() -> *mut Log {
    // Só o CPU 0 executa Rust, a IRQ não escreve no registo e nenhuma função
    // deste módulo cede a vez a outra tarefa. Um crash pode interromper uma
    // escrita, mas daí o kernel já não volta à tarefa interrompida.
    &raw mut LOG
}

pub fn begin(what: fmt::Arguments<'_>) -> Event {
    let entry = Entry { milliseconds: clock::milliseconds(), what: Text::new(what), ..EMPTY };
    unsafe {
        let id = (*log()).total;
        (*log()).entries[id % CAPACITY] = entry;
        (*log()).total = id + 1;
        Event(id)
    }
}

pub fn finish(event: Event, result: Result<(), (Error, fmt::Arguments<'_>)>) {
    let (outcome, reason) = match result {
        Ok(()) => (Outcome::Ok, Text::EMPTY),
        Err((error, reason)) => (Outcome::Failed(error), Text::new(reason)),
    };
    unsafe {
        // Se entretanto o registo deu a volta, este lugar já é de outro.
        if (*log()).total - event.0 <= CAPACITY {
            let entry = &mut (*log()).entries[event.0 % CAPACITY];
            entry.outcome = outcome;
            entry.reason = reason;
        }
    }
}

/// Mostra os últimos `count` acontecimentos, do mais antigo para o mais recente.
pub fn show(count: usize) {
    let total = unsafe { (*log()).total };
    if total == 0 {
        terminal::write_str("log vazio\n");
    }
    for id in total - total.min(count).min(CAPACITY)..total {
        let entry = unsafe { &(*log()).entries[id % CAPACITY] };
        show_entry(entry);
    }
}

fn show_entry(entry: &Entry) {
    let cut = |cut: bool| if cut { "..." } else { "" };
    terminal::write_fmt(format_args!(
        "{:>5}.{:03}  {:<20}{}  ",
        entry.milliseconds / 1_000,
        entry.milliseconds % 1_000,
        entry.what.as_str(),
        cut(entry.what.cut),
    ));
    match entry.outcome {
        Outcome::Running => terminal::write_str("NAO ACABOU"),
        Outcome::Ok => terminal::write_str("OK"),
        Outcome::Failed(error) => {
            terminal::write_fmt(format_args!("ERRO {}", error.name()));
            if entry.reason.len > 0 {
                terminal::write_fmt(format_args!(": {}{}", entry.reason.as_str(), cut(entry.reason.cut)));
            }
        }
    }
    terminal::write_str("\n");
}
