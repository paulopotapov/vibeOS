#![no_std]

mod clock;
mod memory;
mod terminal;

use core::arch::asm;
use core::panic::PanicInfo;

#[no_mangle]
pub extern "C" fn kernel_main(_dtb: usize) -> ! {
    terminal::init();
    terminal::write_str("vibeOS Rust\n");

    let result: usize;
    unsafe { asm!("svc #0", out("x0") result, options(nostack)) };
    if result != 42 {
        fail("SVC FALHOU\n");
    }
    terminal::write_str("SVC OK\n");

    let word = memory::allocate(6, 8).unwrap_or_else(|| fail("MEMORIA FALHOU\n"));
    word.copy_from_slice(b"vibeOS");
    let line = memory::allocate(128, 16).unwrap_or_else(|| fail("MEMORIA FALHOU\n"));
    if word != b"vibeOS" || memory::allocate(memory::CAPACITY, 1).is_some() {
        fail("MEMORIA FALHOU\n");
    }
    terminal::write_str("MEMORIA OK\n");
    let clock = clock::Clock::start().unwrap_or_else(|| fail("RELOGIO FALHOU\n"));
    terminal::write_str("Escreve help para ver os comandos.\n");

    loop {
        terminal::write_str("vibeOS> ");
        let len = terminal::read_line(line);
        let command = match core::str::from_utf8(&line[..len]) {
            Ok(value) => value.trim(),
            Err(_) => {
                terminal::write_str("Texto UTF-8 invalido\n");
                continue;
            }
        };
        match command {
            "" => {}
            "help" => terminal::write_str("Comandos: help, mem, uptime, echo <texto>\n"),
            "mem" => {
                terminal::write_str("memoria: ");
                terminal::write_usize(memory::used());
                terminal::write_str("/65536 bytes usados\n");
            }
            "uptime" => {
                let (seconds, milliseconds) = clock.elapsed();
                terminal::write_str("uptime: ");
                terminal::write_usize(seconds as usize);
                terminal::write_str(".");
                if milliseconds < 100 { terminal::write_str("0"); }
                if milliseconds < 10 { terminal::write_str("0"); }
                terminal::write_usize(milliseconds as usize);
                terminal::write_str(" s\n");
            }
            other if other.starts_with("echo ") => {
                terminal::write_str(&other[5..]);
                terminal::write_str("\n");
            }
            _ => terminal::write_str("Comando desconhecido\n"),
        }
    }
}

#[no_mangle]
pub extern "C" fn exception_dispatch(esr: u64, _elr: u64, _frame: *mut u64) -> u64 {
    if (esr >> 26) == 0x15 && (esr & 0xffff) == 0 {
        42
    } else {
        fail("EXCECAO INESPERADA\n")
    }
}

fn fail(message: &str) -> ! {
    terminal::write_str(message);
    loop {
        unsafe { asm!("wfe", options(nomem, nostack, preserves_flags)) };
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    fail("KERNEL PANIC\n")
}
