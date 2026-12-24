//! Consola série PL011 da máquina QEMU virt usada nesta fase.
//! O endereço do dispositivo será obtido do DTB quando existir um driver geral.

use core::fmt;
use core::hint::spin_loop;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::arch::{self, IrqGuard};
use crate::{interrupts, scheduler};

const UART_BASE: usize = 0x0900_0000;
const UART_DR: usize = UART_BASE;
const UART_FR: usize = UART_BASE + 0x18;
const UART_CR: usize = UART_BASE + 0x30;
const UART_IMSC: usize = UART_BASE + 0x38;
const UART_ICR: usize = UART_BASE + 0x44;
const UART_IRQ: u32 = 33;
const RX_EMPTY: u32 = 1 << 4;
const TX_FULL: u32 = 1 << 5;
/// Avisar quando chega um byte, e quando um ficou à espera sem companhia.
const RX_EVENTS: u32 = 1 << 4 | 1 << 6;

/// O que já foi escrito no teclado e ainda ninguém leu.
struct Input {
    bytes: [u8; 256],
    first: usize,
    len: usize,
}

static mut INPUT: Input = Input { bytes: [0; 256], first: 0, len: 0 };
/// Tarefa à espera de um byte.
static READER: AtomicU32 = AtomicU32::new(0);

fn with_input<T>(action: impl FnOnce(&mut Input) -> T) -> T {
    let _guard = IrqGuard::new();
    action(unsafe { &mut *(&raw mut INPUT) })
}

fn read(address: usize) -> u32 {
    unsafe { arch::read32(address) }
}

fn write(address: usize, value: u32) {
    unsafe { arch::write32(address, value) };
}

pub fn init() {
    // Ativar UART, transmissão e receção, mantendo os restantes bits do QEMU.
    write(UART_CR, read(UART_CR) | 0x301);
}

/// A partir daqui cada tecla acorda quem a espera, em vez de alguém ter de
/// perguntar à UART se já chegou alguma coisa.
pub fn listen() {
    interrupts::listen(UART_IRQ, receive);
    collect();
}

fn receive() {
    write(UART_ICR, RX_EVENTS);
    collect();
    scheduler::unpark(READER.load(Ordering::Relaxed));
}

/// Traz da UART tudo o que couber.
fn collect() {
    with_input(|input| {
        while input.len < input.bytes.len() && read(UART_FR) & RX_EMPTY == 0 {
            input.bytes[(input.first + input.len) % input.bytes.len()] = read(UART_DR) as u8;
            input.len += 1;
        }
        // Se já não couber mais, o resto espera na UART até alguém ler.
        let full = input.len == input.bytes.len();
        write(UART_IMSC, if full { 0 } else { RX_EVENTS });
    });
}

fn write_byte(byte: u8) {
    while read(UART_FR) & TX_FULL != 0 {
        spin_loop();
    }
    write(UART_DR, u32::from(byte));
}

pub fn read_byte() -> u8 {
    loop {
        READER.store(scheduler::current_id(), Ordering::Relaxed);
        collect();
        let byte = with_input(|input| {
            if input.len == 0 {
                return None;
            }
            let byte = input.bytes[input.first];
            input.first = (input.first + 1) % input.bytes.len();
            input.len -= 1;
            Some(byte)
        });
        if let Some(byte) = byte {
            return byte;
        }
        scheduler::park();
    }
}

/// O texto sai inteiro: nenhuma outra tarefa consegue escrever a meio.
pub fn write_str(text: &str) {
    let _guard = IrqGuard::new();
    for byte in text.bytes() {
        if byte == b'\n' {
            write_byte(b'\r');
        }
        write_byte(byte);
    }
}

struct Console;

impl fmt::Write for Console {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        write_str(text);
        Ok(())
    }
}

pub fn write_fmt(content: fmt::Arguments<'_>) {
    let _guard = IrqGuard::new();
    // Escrever na consola nunca falha.
    let _ = fmt::Write::write_fmt(&mut Console, content);
}

pub fn read_line(buffer: &mut [u8]) -> usize {
    let mut len = 0;
    loop {
        match read_byte() {
            b'\r' | b'\n' => {
                write_str("\n");
                return len;
            }
            8 | 127 if len > 0 => {
                len -= 1;
                write_str("\u{8} \u{8}");
            }
            byte if byte >= 32 && byte != 127 && len < buffer.len() => {
                buffer[len] = byte;
                len += 1;
                write_byte(byte);
            }
            _ => {}
        }
    }
}
