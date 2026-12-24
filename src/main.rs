#![no_std]

mod clock;
#[cfg(crash_test)]
mod crash_test;
mod interrupts;
mod log;
mod memory;
mod scheduler;
mod terminal;

use core::arch::asm;
use core::fmt;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, Ordering};

use log::Error;

/// Quantos acontecimentos o kernel mostra sozinho antes de parar.
const CRASH_LINES: usize = 10;

static CRASHING: AtomicBool = AtomicBool::new(false);

/// Porque falhou um comando. A razão fica vazia quando o nome já diz tudo.
struct Failure {
    error: Error,
    reason: &'static str,
}

#[no_mangle]
pub extern "C" fn kernel_main(_dtb: usize) -> ! {
    terminal::init();
    terminal::write_str("vibeOS Rust\n");

    let result: usize;
    unsafe { asm!("svc #0", out("x0") result, options(nostack)) };
    if result != 42 {
        boot_failed("SVC");
    }
    terminal::write_str("SVC OK\n");

    let word = memory::allocate(6, 8).unwrap_or_else(|| boot_failed("memoria"));
    word.copy_from_slice(b"vibeOS");
    let line = memory::allocate(128, 16).unwrap_or_else(|| boot_failed("memoria"));
    if word != b"vibeOS" || memory::allocate(memory::CAPACITY, 1).is_some() {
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
    scheduler::yield_now();
    terminal::write_str("SCHED OK\n");
    terminal::write_str("Escreve help para ver os comandos.\n");

    loop {
        terminal::write_str("vibeOS> ");
        let len = terminal::read_line(line);
        match core::str::from_utf8(&line[..len]) {
            Ok(text) => match text.trim() {
                "" => {}
                // Ver o registo não conta como acontecimento: assim, consultá-lo
                // muitas vezes não apaga o que interessa.
                "log" => log::show(log::CAPACITY),
                command => run(command, || execute(command)),
            },
            Err(_) => run("(linha ilegivel)", || {
                Err(Failure { error: Error::InvalidText, reason: "a linha nao e UTF-8" })
            }),
        }
    }
}

/// Corre um comando e regista-o: primeiro que começou, depois como acabou.
fn run(what: &str, action: impl FnOnce() -> Result<(), Failure>) {
    let event = log::begin(format_args!("{what}"));
    match action() {
        Ok(()) => log::finish(event, Ok(())),
        Err(Failure { error, reason }) => {
            log::finish(event, Err((error, format_args!("{reason}"))));
            if reason.is_empty() {
                terminal::write_fmt(format_args!("ERRO {}: \"{what}\"\n", error.name()));
            } else {
                terminal::write_fmt(format_args!("ERRO {}: {reason}\n", error.name()));
            }
        }
    }
}

fn execute(command: &str) -> Result<(), Failure> {
    match command {
        "help" => terminal::write_str("Comandos: help, log, mem, uptime, ticks, tasks, sleep <ms>, echo <texto>\n"),
        "mem" => terminal::write_fmt(format_args!(
            "memoria: {}/{} bytes usados\n",
            memory::used(),
            memory::CAPACITY,
        )),
        "uptime" => {
            let elapsed = clock::milliseconds();
            terminal::write_fmt(format_args!("uptime: {}.{:03} s\n", elapsed / 1_000, elapsed % 1_000));
        }
        "ticks" => terminal::write_fmt(format_args!(
            "ticks: {}; outras IRQ: {}\n",
            interrupts::ticks(),
            interrupts::unexpected(),
        )),
        "tasks" => {
            let (a, b, switches) = scheduler::stats();
            terminal::write_fmt(format_args!("tasks: A={a} B={b} switches={switches}\n"));
        }
        #[cfg(crash_test)]
        other if other.starts_with("crash ") => crash_test::provoke(&other[6..]),
        other => match other.split_once(' ').unwrap_or((other, "")) {
            ("sleep", value) => match value.parse::<u64>() {
                Ok(milliseconds) if milliseconds <= 10_000 => {
                    interrupts::sleep_ms(milliseconds);
                    terminal::write_str("Acordei\n");
                }
                _ => return Err(Failure { error: Error::InvalidValue, reason: "usa sleep <ms> com 0 a 10000" }),
            },
            ("echo", text) => terminal::write_fmt(format_args!("{text}\n")),
            _ => return Err(Failure { error: Error::UnknownCommand, reason: "" }),
        },
    }
    Ok(())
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
        terminal::init(); // O crash pode ter vindo antes de o terminal existir.
        terminal::write_fmt(format_args!("\nO KERNEL PAROU: {}: {reason}\n", error.name()));
        let event = log::begin(format_args!("{}", scheduler::current_name()));
        log::finish(event, Err((error, reason)));
        terminal::write_str("Ultimos acontecimentos:\n");
        log::show(CRASH_LINES);
        terminal::write_str("Fim do log.\n");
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
