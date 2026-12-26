//! Porta série PL011 da máquina QEMU virt: por onde o terminal fala com o
//! computador. O endereço está fixo porque também é preciso num crash.

use core::hint::spin_loop;

use crate::arch::{self, IrqGuard};
use crate::{interrupts, terminal};

const BASE: usize = 0x0900_0000;
const DATA: usize = BASE;
const FLAGS: usize = BASE + 0x18;
const CONTROL: usize = BASE + 0x30;
const IRQ_MASK: usize = BASE + 0x38;
const IRQ_CLEAR: usize = BASE + 0x44;
const IRQ: u32 = 33;
const RX_EMPTY: u32 = 1 << 4;
const TX_FULL: u32 = 1 << 5;
/// Avisar quando chega um byte, e quando um ficou à espera sem companhia.
const RX_EVENTS: u32 = 1 << 4 | 1 << 6;

fn read(address: usize) -> u32 {
    unsafe { arch::read32(address) }
}

fn write(address: usize, value: u32) {
    unsafe { arch::write32(address, value) };
}

pub fn init() {
    // Ativar UART, transmissão e receção, mantendo os restantes bits do QEMU.
    write(CONTROL, read(CONTROL) | 0x301);
}

/// A partir daqui cada tecla acorda quem a espera, em vez de alguém ter de
/// perguntar à UART se já chegou alguma coisa.
pub fn listen() {
    let on_interrupt = |_| {
        write(IRQ_CLEAR, RX_EVENTS);
        collect();
    };
    interrupts::listen(IRQ, on_interrupt, 0);
    collect();
}

/// Entrega ao terminal o que chegou, enquanto lá couber. O resto espera na UART
/// até ele voltar a chamar isto.
pub fn collect() {
    let _guard = IrqGuard::new();
    while terminal::has_room(terminal::SERIAL) {
        if read(FLAGS) & RX_EMPTY != 0 {
            write(IRQ_MASK, RX_EVENTS);
            return;
        }
        terminal::receive(terminal::SERIAL, read(DATA) as u8);
    }
    write(IRQ_MASK, 0);
}

fn write_byte(byte: u8) {
    while read(FLAGS) & TX_FULL != 0 {
        spin_loop();
    }
    write(DATA, u32::from(byte));
}

pub fn write_str(text: &str) {
    for byte in text.bytes() {
        if byte == b'\n' {
            write_byte(b'\r');
        }
        write_byte(byte);
    }
}
