//! Registo do que acabou de acontecer: o que correu, se deu certo e porquê não.
//! Guarda os últimos 64 acontecimentos em memória fixa; o mais antigo sai
//! quando entra um novo. Só o kernel escreve aqui.

use core::fmt;

use crate::arch::IrqGuard;
use crate::text::Text;
use crate::{clock, terminal};

pub const CAPACITY: usize = 64;
const WHAT_SIZE: usize = 128; // Uma linha completa do terminal.
const REASON_SIZE: usize = 160;

#[derive(Clone, Copy)]
pub enum Error {
    UnknownCommand,
    InvalidValue,
    InvalidText,
    NoRoom,
    Interrupted,
    Files,
    Network,
    Refused,
    BootFailed,
    CpuException,
    ProgramFailed,
    StackOverflow,
    KernelPanic,
}

impl Error {
    pub fn name(self) -> &'static str {
        match self {
            Error::UnknownCommand => "comando_desconhecido",
            Error::InvalidValue => "valor_invalido",
            Error::InvalidText => "texto_invalido",
            Error::NoRoom => "sem_espaco",
            Error::Interrupted => "interrompido",
            Error::Files => "ficheiros",
            Error::Network => "rede",
            Error::Refused => "falhou",
            Error::BootFailed => "arranque_falhou",
            Error::CpuException => "excecao_cpu",
            Error::ProgramFailed => "programa_falhou",
            Error::StackOverflow => "pilha_cheia",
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
    // Quem mexe no registo tem um `IrqGuard`, por isso nenhuma outra tarefa entra a meio. Um crash pode interromper uma escrita,
    // mas daí o kernel já não volta à tarefa interrompida.
    &raw mut LOG
}

pub fn begin(what: fmt::Arguments<'_>) -> Event {
    let entry = Entry { milliseconds: clock::milliseconds(), what: Text::new(what), ..EMPTY };
    let _guard = IrqGuard::new();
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
    let _guard = IrqGuard::new();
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
        let entry = {
            let _guard = IrqGuard::new();
            unsafe { (*log()).entries[id % CAPACITY] }
        };
        show_entry(&entry);
    }
}

fn show_entry(entry: &Entry) {
    terminal::write_fmt(format_args!(
        "{:>5}.{:03}  {:<20}{}  ",
        entry.milliseconds / 1_000,
        entry.milliseconds % 1_000,
        entry.what.as_str(),
        entry.what.ellipsis(),
    ));
    match entry.outcome {
        Outcome::Running => terminal::write_str("NAO ACABOU"),
        Outcome::Ok => terminal::write_str("OK"),
        Outcome::Failed(error) => {
            terminal::write_fmt(format_args!("ERRO {}", error.name()));
            if !entry.reason.is_empty() {
                terminal::write_fmt(format_args!(": {}{}", entry.reason.as_str(), entry.reason.ellipsis()));
            }
        }
    }
    terminal::write_str("\n");
}
