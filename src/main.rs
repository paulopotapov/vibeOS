#![no_std]

extern crate alloc;

mod abi;
mod apps;
mod arch;
mod bitmap;
mod built_in;
mod calc;
mod calendar;
mod canvas;
mod clipboard;
mod clock;
#[cfg(crash_test)]
mod crash_test;
mod desktop;
mod disk;
mod dtb;
mod edit;
mod editor;
mod elf;
mod files;
mod font;
mod fs;
mod gpu;
mod heap;
mod input;
mod interrupts;
mod keyboard;
mod keys;
mod line;
mod log;
mod machine;
mod maths;
mod memory;
mod paging;
mod program;
mod scheduler;
mod screen;
mod settings;
mod shell;
mod sync;
mod syscalls;
mod terminal;
mod text;
mod uart;
mod virtio;

use core::arch::asm;
use core::fmt;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, Ordering};

use log::Error;

/// Quantos acontecimentos o kernel mostra sozinho antes de parar.
const CRASH_LINES: usize = 10;

static CRASHING: AtomicBool = AtomicBool::new(false);

#[no_mangle]
pub extern "C" fn kernel_main(dtb: usize) -> ! {
    uart::init();
    terminal::write_str("vibeOS Rust\n");

    let result: usize;
    unsafe { asm!("svc #0", out("x0") result, options(nostack)) };
    if result != 42 {
        boot_failed("SVC");
    }
    terminal::write_str("SVC OK\n");

    if start_memory(dtb).is_none() {
        boot_failed("memoria");
    }
    terminal::write_str("MEMORIA OK\n");
    if !clock::start() {
        boot_failed("relogio");
    }
    if !interrupts::init(clock::frequency()) {
        boot_failed("temporizador");
    }
    terminal::write_str("TIMER OK\n");
    if !scheduler::init() {
        boot_failed("escalonador");
    }
    uart::listen();
    scheduler::yield_now();
    terminal::write_str("SCHED OK\n");
    files::init();
    if desktop::init() {
        terminal::write_str("ECRA OK\n");
    }
    terminal::write_str("Escreve help para ver os comandos.\n");

    shell::run()
}

/// Pergunta à máquina quanta RAM tem, liga a memória virtual e entrega ao kernel
/// tudo o que ele próprio não ocupa.
fn start_memory(dtb: usize) -> Option<()> {
    machine::init(dtb);
    let (start, size) = machine::tree()?.memory()?;
    let end = start + size.min(paging::MAX_MEMORY);
    paging::init(start, end)?;
    unsafe { memory::init(paging::image_end(), end) };
    Some(())
}

#[no_mangle]
pub extern "C" fn exception_dispatch(esr: u64, elr: u64, _frame: *mut u64) -> u64 {
    // O Assembly só manda para aqui os SVC; o único que existe é o zero.
    if esr & 0xffff != 0 {
        crash(Error::CpuException, format_args!("SVC desconhecido ESR={esr:#018x} ELR={elr:#018x}"));
    }
    42
}

/// Chamado por `exceptions.s`, na pilha de crash, para tudo o que o kernel não
/// sabe resolver. `vector` é o número da entrada na tabela de exceções.
#[no_mangle]
pub extern "C" fn crash_dispatch(vector: usize, esr: u64, elr: u64, far: u64) -> ! {
    let kind = ["sincrona", "IRQ", "FIQ", "SError"][vector % 4];
    let origin = ["EL1 com SP0", "EL1", "EL0", "EL0 de 32 bits"][vector / 4 % 4];
    // Numa IRQ ou FIQ, ESR e FAR ainda têm os valores de uma exceção anterior.
    // FAR só diz algo quando falhou um acesso à memória ou o alinhamento do PC.
    let class = esr >> 26 & 0x3f;
    match (vector % 4, class) {
        (0, 0x24 | 0x25) if paging::is_stack_guard(far as usize) => crash(
            Error::StackOverflow,
            format_args!("ELR={elr:#018x} FAR={far:#018x}"),
        ),
        (0, 0x20..=0x22 | 0x24 | 0x25) => crash(
            Error::CpuException,
            format_args!("{kind} em {origin} ESR={esr:#018x} ELR={elr:#018x} FAR={far:#018x}"),
        ),
        (0 | 3, _) => crash(
            Error::CpuException,
            format_args!("{kind} em {origin} ESR={esr:#018x} ELR={elr:#018x}"),
        ),
        _ => crash(Error::CpuException, format_args!("{kind} em {origin} ELR={elr:#018x}")),
    }
}

fn boot_failed(part: &str) -> ! {
    crash(Error::BootFailed, format_args!("{part}"))
}

/// Regista o erro, mostra os últimos acontecimentos e para o kernel. Depois
/// disto já não há terminal onde escrever `log`.
fn crash(error: Error, reason: fmt::Arguments<'_>) -> ! {
    unsafe { asm!("msr daifset, #0xf", options(nomem, nostack, preserves_flags)) };
    // Um segundo erro enquanto se mostra o primeiro não pode recomeçar tudo.
    if !CRASHING.swap(true, Ordering::Relaxed) {
        terminal::crash_mode();
        uart::init(); // O crash pode ter vindo antes de o terminal existir.
        terminal::write_fmt(format_args!("\nO KERNEL PAROU: {}: {reason}\n", error.name()));
        let event = log::begin(format_args!("{}", scheduler::current_name().as_str()));
        log::finish(event, Err((error, reason)));
        terminal::write_str("Ultimos acontecimentos:\n");
        log::show(CRASH_LINES);
        terminal::write_str("Fim do log.\n");
        // Por último, porque isto já depende de mais peças: se uma delas for a que
        // avariou, o que importa já saiu pela porta série.
        desktop::show_crash(terminal::last_words());
    }
    loop {
        unsafe { asm!("wfe", options(nomem, nostack, preserves_flags)) };
    }
}

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    match info.location() {
        Some(place) => crash(
            Error::KernelPanic,
            format_args!("{}:{}: {}", place.file(), place.line(), info.message()),
        ),
        None => crash(Error::KernelPanic, format_args!("{}", info.message())),
    }
}
