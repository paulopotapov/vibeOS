//! Consola série PL011 da máquina QEMU virt usada nesta fase.
//! O endereço do dispositivo será obtido do DTB quando existir um driver geral.

use core::hint::spin_loop;
use core::ptr::{read_volatile, write_volatile};

use crate::scheduler;

const UART_BASE: usize = 0x0900_0000;
const UART_DR: *mut u32 = UART_BASE as *mut u32;
const UART_FR: *const u32 = (UART_BASE + 0x18) as *const u32;
const UART_CR: *mut u32 = (UART_BASE + 0x30) as *mut u32;
const RX_EMPTY: u32 = 1 << 4;
const TX_FULL: u32 = 1 << 5;

pub fn init() {
    // Ativar UART, transmissão e receção, mantendo os restantes bits do QEMU.
    unsafe { write_volatile(UART_CR, read_volatile(UART_CR) | 0x301) };
}

fn write_byte(byte: u8) {
    while unsafe { read_volatile(UART_FR) } & TX_FULL != 0 {
        spin_loop();
    }
    unsafe { write_volatile(UART_DR, u32::from(byte)) };
}

fn read_byte() -> u8 {
    while unsafe { read_volatile(UART_FR) } & RX_EMPTY != 0 {
        scheduler::yield_now();
        unsafe { core::arch::asm!("wfi", options(nomem, nostack, preserves_flags)) };
    }
    unsafe { read_volatile(UART_DR) as u8 }
}

pub fn write_str(text: &str) {
    for byte in text.bytes() {
        if byte == b'\n' {
            write_byte(b'\r');
        }
        write_byte(byte);
    }
}

pub fn write_usize(mut value: usize) {
    let mut digits = [0u8; 20];
    let mut index = digits.len();
    loop {
        index -= 1;
        digits[index] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    for byte in &digits[index..] {
        write_byte(*byte);
    }
}

pub fn write_hex(value: u64) {
    write_str("0x");
    for shift in (0..16).rev() {
        let digit = ((value >> (shift * 4)) & 0xf) as u8;
        write_byte(if digit < 10 { b'0' + digit } else { b'a' + digit - 10 });
    }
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
