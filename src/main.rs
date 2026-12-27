#![no_std]

extern crate alloc;

mod abi;
mod apps;
mod arch;
mod archives;
mod bitmap;
mod built_in;
mod calc;
mod calendar;
mod canvas;
mod clipboard;
mod clock;
mod assembly;
mod completion;
mod cpus;
mod crc;
mod crypto;
#[cfg(crash_test)]
mod crash_test;
mod debug;
mod desktop;
mod diff;
mod disk;
mod dtb;
mod edit;
mod editor;
mod elf;
mod files;
mod film;
mod font;
mod fs;
mod gpu;
mod heap;
mod http;
mod input;
mod interrupts;
mod keyboard;
mod keys;
mod line;
mod literal;
mod log;
mod machine;
mod maths;
mod memory;
mod menu;
mod net;
mod network;
mod nic;
mod notes;
mod notifications;
mod orders;
mod paging;
mod permissions;
mod pipes;
mod profile;
mod program;
mod project;
mod random;
mod registers;
mod rights;
mod scheduler;
mod screen;
mod search;
mod settings;
mod share;
mod sheet;
mod shell;
mod sound;
mod step;
mod picture;
mod pins;
#[path = "picture/write.rs"]
mod picture_writer;
#[path = "picture/movie.rs"]
mod movie;
mod sync;
mod syscalls;
mod terminal;
mod text;
mod tidy;
mod tls;
mod trash;
mod uart;
mod virtio;
mod wallpaper;
mod zip;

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
    arch::start_sharing();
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
    cpus::start();
    terminal::write_fmt(format_args!("{} CPUS OK\n", cpus::count()));
    files::init();
    clock::remember_zone();
    random::init();
    if network::init() {
        terminal::write_str("REDE OK\n");
    }
    if share::init() {
        terminal::write_str("PARTILHA OK\n");
    }
    if sound::init() {
        terminal::write_str("SOM OK\n");
    }
    if desktop::init() {
        terminal::write_str("ECRA OK\n");
    }
    terminal::write_str("Escreve help para ver os comandos.\n");

    shell::run(None)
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
    let state: u64;
    unsafe { asm!("mrs {state}, spsr_el1", state = out(reg) state, options(nomem, nostack, preserves_flags)) };
    if vector == 4 && is_calm(state) {
        let stack = if paging::is_stack_guard(far as usize) { "a pilha encheu, " } else { "" };
        lose_task(Error::CpuException, format_args!("{stack}ESR={esr:#x} ELR={elr:#x} FAR={far:#x}"));
    }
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

/// Foi uma app que rebentou, com as interrupções abertas e sem nada em mãos? Então
/// não deixou nada do kernel a meio. `state` é o estado do processador na altura.
fn is_calm(state: u64) -> bool {
    const IRQ_MASKED: u64 = 1 << 7;
    state & IRQ_MASKED == 0 && !terminal::has_crashed() && scheduler::can_lose_current()
}

/// Acaba só com a tarefa atual e diz porquê. O resto continua.
fn lose_task(error: Error, reason: fmt::Arguments<'_>) -> ! {
    let name = scheduler::current_name();
    let event = log::begin(format_args!("{}", name.as_str()));
    log::finish(event, Err((error, reason)));
    desktop::notify(format_args!("A app {} rebentou. O resto continua.", name.as_str()));
    scheduler::task_exit()
}

/// Regista o erro, mostra os últimos acontecimentos e para o kernel. Depois
/// disto já não há terminal onde escrever `log`.
fn crash(error: Error, reason: fmt::Arguments<'_>) -> ! {
    unsafe { asm!("msr daifset, #0xf", options(nomem, nostack, preserves_flags)) };
    // Um segundo erro enquanto se mostra o primeiro não pode recomeçar tudo.
    if !CRASHING.swap(true, Ordering::Relaxed) {
        interrupts::stop_others();
        arch::seize();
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
    let state: u64;
    unsafe { asm!("mrs {state}, daif", state = out(reg) state, options(nomem, nostack, preserves_flags)) };
    if is_calm(state) {
        match info.location() {
            Some(place) => lose_task(Error::KernelPanic, format_args!("{}:{}: {}", place.file(), place.line(), info.message())),
            None => lose_task(Error::KernelPanic, format_args!("{}", info.message())),
        }
    }
    match info.location() {
        Some(place) => crash(
            Error::KernelPanic,
            format_args!("{}:{}: {}", place.file(), place.line(), info.message()),
        ),
        None => crash(Error::KernelPanic, format_args!("{}", info.message())),
    }
}
