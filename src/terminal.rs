//! Terminais: por onde as tarefas mostram texto e recebem teclas. Cada tarefa
//! usa o terminal de quem a criou.

use alloc::string::String;
use core::fmt;

use crate::arch::IrqGuard;
use crate::keys::{Decoder, Key};
use crate::line::{Change, History, Line};
use crate::scheduler::{self, Id};
use crate::uart;

/// Número de um terminal. O zero é a porta série.
pub type Number = usize;
pub const SERIAL: Number = 0;
const MAX_TERMINALS: usize = 8;

const CTRL_C: u8 = 3;
/// Depois de um ESC, quanto esperar pelo resto de uma tecla especial.
const ESCAPE_MS: u64 = 50;

struct Terminal {
    /// O que já foi escrito no teclado e ainda ninguém leu.
    bytes: [u8; 256],
    first: usize,
    len: usize,
    /// Comando que está a correr: é este que o Ctrl+C interrompe.
    command: Option<Id>,
}

static mut TERMINALS: [Terminal; MAX_TERMINALS] =
    [const { Terminal { bytes: [0; 256], first: 0, len: 0, command: None } }; MAX_TERMINALS];

/// O nome daquilo que se espera, para o escalonador: uma tecla neste terminal.
fn address(number: Number) -> usize {
    unsafe { (&raw const TERMINALS).cast::<Terminal>().add(number) as usize }
}

fn with<T>(number: Number, action: impl FnOnce(&mut Terminal) -> T) -> T {
    let _guard = IrqGuard::new();
    action(unsafe { &mut (*(&raw mut TERMINALS))[number] })
}

pub fn has_room(number: Number) -> bool {
    with(number, |terminal| terminal.len < terminal.bytes.len())
}

/// Chegou um byte do teclado deste terminal. Pode ser chamado numa IRQ.
pub fn receive(number: Number, byte: u8) {
    let command = with(number, |terminal| terminal.command);
    if let (CTRL_C, Some(command)) = (byte, command) {
        // O que já estava escrito era para o comando que vai acabar.
        with(number, |terminal| terminal.len = 0);
        scheduler::kill(command);
        return;
    }
    with(number, |terminal| {
        if terminal.len < terminal.bytes.len() {
            terminal.bytes[(terminal.first + terminal.len) % terminal.bytes.len()] = byte;
            terminal.len += 1;
        }
    });
    scheduler::wake(address(number));
}

/// Diz que comando está a correr no terminal desta tarefa, para o Ctrl+C.
pub fn set_command(command: Option<Id>) {
    let stopped = with(scheduler::terminal(), |terminal| {
        terminal.command = command;
        // Se o Ctrl+C chegou mesmo antes de o comando começar, também conta.
        let place = |index: usize| (terminal.first + index) % terminal.bytes.len();
        let found = (0..terminal.len).rfind(|index| terminal.bytes[place(*index)] == CTRL_C)?;
        let command = command?;
        terminal.first = place(found + 1);
        terminal.len -= found + 1;
        Some(command)
    });
    if let Some(command) = stopped {
        scheduler::kill(command);
    }
}

fn take_byte(number: Number) -> Option<u8> {
    with(number, |terminal| {
        if terminal.len == 0 {
            return None;
        }
        let byte = terminal.bytes[terminal.first];
        terminal.first = (terminal.first + 1) % terminal.bytes.len();
        terminal.len -= 1;
        Some(byte)
    })
}

/// Espera por um byte; `None` se passar do prazo.
fn read_byte(timeout_ms: Option<u64>) -> Option<u8> {
    let number = scheduler::terminal();
    let deadline = timeout_ms.map(scheduler::deadline);
    let _guard = IrqGuard::new();
    loop {
        if number == SERIAL {
            uart::collect();
        }
        if let Some(byte) = take_byte(number) {
            return Some(byte);
        }
        if !scheduler::wait_on(address(number), deadline) {
            return None;
        }
    }
}

/// Lê teclas do terminal desta tarefa.
#[derive(Default)]
pub struct Keyboard {
    decoder: Decoder,
}

impl Keyboard {
    pub fn read(&mut self) -> Key {
        loop {
            let timeout = self.decoder.is_waiting().then_some(ESCAPE_MS);
            let key = match read_byte(timeout) {
                Some(byte) => self.decoder.push(byte),
                None => self.decoder.give_up(),
            };
            if let Some(key) = key {
                return key;
            }
        }
    }

    /// Mostra `prompt` e deixa escrever uma linha. `None` se for cancelada.
    pub fn read_line(&mut self, prompt: &str, history: &History) -> Option<String> {
        let mut line = Line::new(history);
        write_str(prompt);
        loop {
            match line.press(self.read()) {
                Change::Nothing => {}
                Change::Append(letter) => write_fmt(format_args!("{letter}")),
                Change::Redraw => {
                    // Voltar ao início, escrever tudo, apagar o que sobrar da
                    // versão anterior e recuar até ao cursor.
                    write_fmt(format_args!("\r{prompt}{}\x1b[K", line.text()));
                    if line.after_cursor() > 0 {
                        write_fmt(format_args!("\x1b[{}D", line.after_cursor()));
                    }
                }
                Change::Done => {
                    write_str("\n");
                    return Some(line.finish());
                }
                Change::Cancel => {
                    write_str("^C\n");
                    return None;
                }
            }
        }
    }
}

/// O texto sai inteiro: nenhuma outra tarefa consegue escrever a meio.
pub fn write_str(text: &str) {
    let _guard = IrqGuard::new();
    uart::write_str(text);
}

struct Output;

impl fmt::Write for Output {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        write_str(text);
        Ok(())
    }
}

pub fn write_fmt(content: fmt::Arguments<'_>) {
    let _guard = IrqGuard::new();
    // Escrever no terminal nunca falha.
    let _ = fmt::Write::write_fmt(&mut Output, content);
}

/// Como `print!`, mas para o terminal desta tarefa.
#[macro_export]
macro_rules! show {
    ($($content:tt)*) => { $crate::terminal::write_fmt(format_args!($($content)*)) };
}
