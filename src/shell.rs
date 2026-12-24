//! Os comandos do terminal. Cada um acaba em bem ou com um erro com nome, e
//! fica no registo.

use core::hint::spin_loop;

use crate::log::{self, Error};
use crate::{clock, interrupts, memory, scheduler, terminal};

const HELP: &str = "\
help            mostra isto
log             ultimos acontecimentos
mem             memoria usada
uptime          ha quanto tempo arrancou
ticks           interrupcoes do relogio
tasks           tarefas e CPU que cada uma gastou
demo            duas tarefas que nunca largam o CPU, a revezar-se
loop            deixa uma tarefa presa num ciclo infinito
kill <id>       acaba com uma tarefa
sleep <ms>      espera
echo <texto>    repete o texto
";

/// Porque falhou um comando. A razão fica vazia quando o nome já diz tudo.
struct Failure {
    error: Error,
    reason: &'static str,
}

fn invalid(reason: &'static str) -> Failure {
    Failure { error: Error::InvalidValue, reason }
}

/// Lê e executa comandos para sempre.
pub fn run() -> ! {
    let mut line = [0; 128];
    loop {
        terminal::write_str("vibeOS> ");
        let len = terminal::read_line(&mut line);
        match core::str::from_utf8(&line[..len]) {
            Ok(text) => match text.trim() {
                "" => {}
                // Ver o registo não conta como acontecimento: assim, consultá-lo
                // muitas vezes não apaga o que interessa.
                "log" => log::show(log::CAPACITY),
                command => record(command, || execute(command)),
            },
            Err(_) => record("(linha ilegivel)", || {
                Err(Failure { error: Error::InvalidText, reason: "a linha nao e UTF-8" })
            }),
        }
    }
}

/// Corre um comando e regista-o: primeiro que começou, depois como acabou.
fn record(what: &str, action: impl FnOnce() -> Result<(), Failure>) {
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
    #[cfg(crash_test)]
    if let Some(kind) = command.strip_prefix("crash ") {
        crate::crash_test::provoke(kind);
        return Ok(());
    }
    let (name, argument) = command.split_once(' ').unwrap_or((command, ""));
    let argument = argument.trim();
    match name {
        "echo" => terminal::write_fmt(format_args!("{argument}\n")),
        "sleep" => match argument.parse() {
            Ok(milliseconds) if milliseconds <= 10_000 => {
                scheduler::sleep_ms(milliseconds);
                terminal::write_str("Acordei\n");
            }
            _ => return Err(invalid("usa sleep <ms> com 0 a 10000")),
        },
        "kill" => match argument.parse() {
            Ok(id) if scheduler::kill(id) => {}
            Ok(_) => return Err(invalid("essa tarefa nao existe ou o kernel precisa dela")),
            Err(_) => return Err(invalid("usa kill <id>; ve os numeros com tasks")),
        },
        // Os restantes não aceitam nada a seguir ao nome.
        _ if !argument.is_empty() => return Err(Failure { error: Error::UnknownCommand, reason: "" }),
        "help" => terminal::write_str(HELP),
        "mem" => show_memory(),
        "uptime" => {
            let elapsed = clock::milliseconds();
            terminal::write_fmt(format_args!("uptime: {}.{:03} s\n", elapsed / 1_000, elapsed % 1_000));
        }
        "ticks" => terminal::write_fmt(format_args!(
            "ticks: {}; outras IRQ: {}\n",
            interrupts::ticks(),
            interrupts::unexpected(),
        )),
        "tasks" => show_tasks(),
        "demo" => demo()?,
        "loop" => {
            let id = scheduler::spawn("presa", stuck, 0).ok_or(NO_ROOM)?;
            terminal::write_fmt(format_args!("A tarefa {id} ficou presa. O resto continua; kill {id} acaba com ela.\n"));
        }
        _ => return Err(Failure { error: Error::UnknownCommand, reason: "" }),
    }
    Ok(())
}

const NO_ROOM: Failure = Failure { error: Error::NoRoom, reason: "nao cabem mais tarefas" };

fn show_memory() {
    let usage = memory::usage();
    terminal::write_fmt(format_args!(
        "memoria: {} KiB usados de {} KiB, em {} pedacos; maximo ate agora: {} KiB\n",
        usage.used / 1024,
        usage.capacity / 1024,
        usage.blocks,
        usage.peak / 1024,
    ));
}

fn show_tasks() {
    terminal::write_str(" id  nome                  estado      CPU\n");
    for task in scheduler::list() {
        terminal::write_fmt(format_args!(
            "{:>3}  {:<20}  {:<9} {:>4}.{:03} s\n",
            task.id,
            task.name.as_str(),
            task.state,
            task.milliseconds / 1_000,
            task.milliseconds % 1_000,
        ));
    }
    terminal::write_fmt(format_args!("trocas: {}\n", scheduler::switches()));
}

/// Nenhuma das duas tarefas cede a vez. Se as letras saem misturadas, é o
/// relógio que as está a obrigar a trocar.
fn demo() -> Result<(), Failure> {
    let a = scheduler::spawn("tarefa A", letters, usize::from(b'A')).ok_or(NO_ROOM)?;
    let b = scheduler::spawn("tarefa B", letters, usize::from(b'B')).ok_or(NO_ROOM);
    scheduler::join(a);
    scheduler::join(b?);
    terminal::write_str("\n");
    Ok(())
}

extern "C" fn letters(letter: usize) {
    let letter = [letter as u8];
    for _ in 0..16 {
        let start = clock::milliseconds();
        while clock::milliseconds() - start < 8 {
            spin_loop();
        }
        terminal::write_str(core::str::from_utf8(&letter).unwrap_or("?"));
    }
}

extern "C" fn stuck(_: usize) {
    loop {
        spin_loop();
    }
}
