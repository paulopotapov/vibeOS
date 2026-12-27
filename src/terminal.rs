//! Terminais: por onde as tarefas mostram texto e recebem teclas. Cada tarefa
//! usa o terminal de quem a criou.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::arch::IrqGuard;
use crate::keys::{Decoder, Key};
use crate::line::{Change, History, Line};
use crate::desktop::{self, WindowId};
use crate::scheduler::{self, Id};
use crate::screen::Screen;
use crate::text::Text;
use crate::{show, uart};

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
    /// O comando quer receber o Ctrl+C como uma tecla qualquer.
    raw: bool,
    /// O ecrã, se for um terminal numa janela, e a janela que o mostra.
    screen: Option<Box<Screen>>,
    viewer: WindowId,
    /// O que se mostra fica aqui em vez de aparecer, para dar ao comando seguinte.
    capture: Option<String>,
    /// O que o comando anterior mostrou, e até onde já foi lido.
    given: Option<(String, usize)>,
}

/// O que um comando pode mostrar para outro ler.
const MAX_CAPTURE: usize = 8 << 20;

/// O kernel parou: tudo o que se mostrar vai para a porta série.
static CRASHED: AtomicBool = AtomicBool::new(false);

static mut TERMINALS: [Terminal; MAX_TERMINALS] =
    [const { Terminal { bytes: [0; 256], first: 0, len: 0, command: None, raw: false, screen: None, viewer: 0, capture: None, given: None } }; MAX_TERMINALS];

/// O nome daquilo que se espera, para o escalonador: uma tecla neste terminal.
fn address(number: Number) -> usize {
    unsafe { (&raw const TERMINALS).cast::<Terminal>().add(number) as usize }
}

fn with<T>(number: Number, action: impl FnOnce(&mut Terminal) -> T) -> T {
    let _guard = IrqGuard::new();
    action(unsafe { &mut (*(&raw mut TERMINALS))[number] })
}

/// Cria um terminal com ecrã, para a janela `viewer` mostrar.
pub fn open(columns: usize, rows: usize, viewer: WindowId) -> Option<Number> {
    let _guard = IrqGuard::new();
    let number = (1..MAX_TERMINALS).find(|number| with(*number, |terminal| terminal.screen.is_none()))?;
    let screen = Box::new(Screen::new(columns, rows));
    with(number, |terminal| {
        (terminal.first, terminal.len, terminal.command) = (0, 0, None);
        (terminal.screen, terminal.viewer) = (Some(screen), viewer);
    });
    Some(number)
}

/// O terminal deixa de existir. Já ninguém o pode estar a usar.
pub fn close(number: Number) {
    with(number, |terminal| terminal.screen = None);
}

/// Usa o ecrã deste terminal, se tiver um.
pub fn with_screen<T>(number: Number, action: impl FnOnce(&mut Screen) -> T) -> Option<T> {
    with(number, |terminal| terminal.screen.as_deref_mut().map(action))
}

/// A janela deste terminal, se ele estiver numa.
pub fn viewer(number: Number) -> Option<WindowId> {
    with(number, |terminal| terminal.screen.is_some().then_some(terminal.viewer))
}

/// O comando que está a correr neste terminal.
pub fn command(number: Number) -> Option<Id> {
    with(number, |terminal| terminal.command)
}

/// Daqui em diante não se depende de janelas nem de tarefas.
pub fn crash_mode() {
    CRASHED.store(true, Ordering::Relaxed);
}

pub fn has_crashed() -> bool {
    CRASHED.load(Ordering::Relaxed)
}

/// O que se mostrou desde que o kernel parou, para o repetir no ecrã.
static mut LAST_WORDS: Text<4096> = Text::EMPTY;

pub fn last_words() -> &'static str {
    unsafe { (*(&raw const LAST_WORDS)).as_str() }
}

pub fn has_room(number: Number) -> bool {
    with(number, |terminal| terminal.len < terminal.bytes.len())
}

/// Chegou um byte do teclado deste terminal. Pode ser chamado numa IRQ.
pub fn receive(number: Number, byte: u8) {
    let command = with(number, |terminal| terminal.command.filter(|_| !terminal.raw));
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
        terminal.raw = false;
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

/// Prepara o terminal desta tarefa para um comando que está junto com outros por `|`.
pub fn join_up(given: Option<String>, capture: bool) {
    let old = with(scheduler::terminal(), |terminal| {
        let capture = capture.then(String::new);
        (core::mem::replace(&mut terminal.given, given.map(|text| (text, 0))), core::mem::replace(&mut terminal.capture, capture))
    });
    drop(old);
}

/// Esconde temporariamente o que estava a ser lido ou capturado, corre `action`, e
/// volta a pôr como estava. Assim uma captura dentro de outra não estraga a de fora.
pub fn preserving<T>(action: impl FnOnce() -> T) -> T {
    let saved = with(scheduler::terminal(), |terminal| {
        (core::mem::replace(&mut terminal.given, None), terminal.capture.take())
    });
    let result = action();
    with(scheduler::terminal(), |terminal| {
        (terminal.given, terminal.capture) = saved;
    });
    result
}

/// O que se mostrou desde `join_up`. `None` se foi demais, e ficou cortado.
pub fn take_capture() -> Option<String> {
    let text = with(scheduler::terminal(), |terminal| terminal.capture.take()).unwrap_or_default();
    (text.len() < MAX_CAPTURE).then_some(text)
}

/// Tudo o que veio do comando anterior e ainda não foi lido. `None` se não houver
/// comando anterior.
pub fn given() -> Option<String> {
    with(scheduler::terminal(), |terminal| {
        let (text, at) = terminal.given.as_mut()?;
        let rest = String::from(&text[*at..]);
        *at = text.len();
        Some(rest)
    })
}

/// Um bocado do que veio do comando anterior, até este tamanho. Vazio é o fim.
pub fn given_part(room: usize) -> Option<Vec<u8>> {
    with(scheduler::terminal(), |terminal| {
        let (text, at) = terminal.given.as_mut()?;
        // Nunca se corta uma letra ao meio.
        let end = (*at..=text.len().min(at.saturating_add(room))).rev().find(|end| text.is_char_boundary(*end))?;
        let part = Vec::from(&text.as_bytes()[*at..end]);
        *at = end;
        Some(part)
    })
}

/// A linha seguinte do que veio do comando anterior: `Some(None)` se já acabou.
pub fn given_line() -> Option<Option<String>> {
    with(scheduler::terminal(), |terminal| {
        let (text, at) = terminal.given.as_mut()?;
        let line = text[*at..].split_inclusive('\n').next();
        *at += line.map_or(0, str::len);
        Some(line.map(|line| String::from(line.trim_end_matches('\n'))))
    })
}

/// O comando deste terminal trata ele próprio do Ctrl+C, até acabar.
pub fn set_raw() {
    with(scheduler::terminal(), |terminal| terminal.raw = true);
}

/// Colunas e linhas do ecrã deste terminal. Na porta série pergunta-se a quem
/// está do outro lado; se ninguém responder, o tamanho do costume.
pub fn size() -> (usize, usize) {
    let number = scheduler::terminal();
    if let Some(size) = with_screen(number, |screen| (screen.columns, screen.rows)) {
        return size;
    }
    // Leva o cursor ao canto, pergunta onde ele está e trá-lo de volta.
    write_str("\x1b7\x1b[999;999H\x1b[6n\x1b8");
    let mut answer: Vec<u8> = Vec::new();
    while answer.last() != Some(&b'R') && answer.len() < 16 {
        match read_byte(Some(300)) {
            Some(byte) => answer.push(byte),
            None => break,
        }
    }
    let numbers = answer.strip_prefix(b"\x1b[").and_then(|rest| core::str::from_utf8(rest.strip_suffix(b"R")?).ok());
    let parsed = numbers.and_then(|text| {
        let (rows, columns) = text.split_once(';')?;
        Some((columns.parse().ok()?, rows.parse().ok()?))
    });
    if parsed.is_none() {
        // Não era a resposta: eram teclas, e alguém as vai querer ler.
        with(number, |terminal| {
            for byte in answer.into_iter().rev() {
                if terminal.len < terminal.bytes.len() {
                    terminal.first = (terminal.first + terminal.bytes.len() - 1) % terminal.bytes.len();
                    terminal.bytes[terminal.first] = byte;
                    terminal.len += 1;
                }
            }
        });
    }
    parsed.filter(|(columns, rows)| *columns >= 20 && *rows >= 5).unwrap_or((80, 24))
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
        if scheduler::is_doomed() || !scheduler::wait_on(address(number), deadline) {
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
    /// A última tecla lida vinha com shift. Só se sabe nas teclas especiais.
    pub fn shift(&self) -> bool {
        self.decoder.shift
    }

    pub fn read(&mut self) -> Key {
        loop {
            if scheduler::is_doomed() {
                return Key::Ctrl('c');
            }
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
    pub fn read_line(
        &mut self,
        prompt: &str,
        history: &History,
        complete: Option<&dyn Fn(&str, bool) -> Vec<String>>,
    ) -> Option<String> {
        let mut line = Line::new(history);
        // Quantas letras cabem numa linha do ecrã; na porta série não se sabe.
        let columns = with_screen(scheduler::terminal(), |screen| screen.columns).unwrap_or(usize::MAX);
        let mut row = 0;
        write_str(prompt);
        loop {
            let key = self.read();
            let change = if matches!(key, Key::Tab) && !line.searching() {
                match complete {
                    Some(complete) => {
                        let candidates = {
                            let (_, word, first) = line.word();
                            complete(word, first)
                        };
                        line.complete(&candidates)
                    }
                    None => line.press(key),
                }
            } else {
                line.press(key)
            };
            let prefix = match line.search_query() {
                Some(query) => alloc::format!("(pesquisa '{query}') "),
                None => String::from(prompt),
            };
            let start = prefix.chars().count();
            let total = start + line.text().chars().count();
            let last_row = total.max(1).div_ceil(columns) - 1;
            match change {
                Change::Nothing => {}
                Change::Append(letter) => {
                    show!("{letter}");
                    row = last_row;
                }
                Change::Redraw => {
                    // Voltar ao início, escrever tudo, apagar o que sobrar da
                    // versão anterior e ir pôr o cursor no sítio.
                    if row > 0 {
                        show!("\x1b[{row}A");
                    }
                    show!("\r{prefix}{}\x1b[J", line.text());
                    row = last_row;
                    if line.after_cursor() > 0 {
                        let place = total - line.after_cursor();
                        row = place / columns;
                        if last_row > row {
                            show!("\x1b[{}A", last_row - row);
                        }
                        show!("\r\x1b[{}C", place % columns);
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

fn capture_text(capture: &mut String, text: &str) {
    if capture.len() + text.len() <= MAX_CAPTURE && capture.try_reserve(text.len()).is_ok() {
        capture.push_str(text);
    } else {
        // Cheio de propósito: `take_capture` nota que não coube tudo.
        capture.extend((capture.len()..MAX_CAPTURE).map(|_| ' '));
    }
}

/// Deita fora o que se escreveu e ainda ninguém leu.
pub fn forget_typed() {
    let number = scheduler::terminal();
    if number == SERIAL {
        uart::collect();
    }
    with(number, |terminal| terminal.len = 0);
}

/// Mostra mesmo que o comando esteja a seguir a outro por `|`: é uma pergunta.
pub fn write_past_pipes(text: &str) {
    let number = scheduler::terminal();
    let capture = with(number, |terminal| terminal.capture.take());
    write_str(text);
    with(number, |terminal| terminal.capture = capture);
}

/// O texto sai inteiro: nenhuma outra tarefa consegue escrever a meio.
pub fn write_str(text: &str) {
    let _guard = IrqGuard::new();
    let number = scheduler::terminal();
    if has_crashed() {
        uart::write_str(text);
        // Só resta uma tarefa, com as IRQs bloqueadas.
        let _ = fmt::Write::write_str(unsafe { &mut *(&raw mut LAST_WORDS) }, text);
    } else if with(number, |terminal| terminal.capture.as_mut().map(|capture| capture_text(capture, text))).is_some() {
        // Vai para o comando seguinte.
    } else if number == SERIAL {
        uart::write_str(text);
    } else if with_screen(number, |screen| screen.write(text)).is_some() {
        desktop::wake_window(with(number, |terminal| terminal.viewer));
    }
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
