//! Os comandos do terminal. Cada um acaba em bem ou com um erro com nome, e
//! fica no registo.

use alloc::borrow::Cow;
use alloc::string::String;
use core::hint::spin_loop;

use crate::calc::{self, Calculator};
use crate::keys::UNREADABLE;
use crate::line::History;
use crate::log::{self, Error};
use crate::terminal::{self, Keyboard};
use crate::{clock, interrupts, memory, scheduler, show};

const HELP: &str = "\
help            mostra isto
log             ultimos acontecimentos
calc <conta>    calculadora; sem conta, fica a espera delas
mem             memoria usada
uptime          ha quanto tempo arrancou
ticks           interrupcoes do relogio
tasks           tarefas e CPU que cada uma gastou
demo            duas tarefas que nunca largam o CPU, a revezar-se
loop            deixa uma tarefa presa num ciclo infinito
kill <id>       acaba com uma tarefa
sleep <ms>      espera
echo <texto>    repete o texto
Setas: linhas anteriores. Ctrl+C: interrompe o comando.
";

/// Porque falhou um comando. A razão fica vazia quando o nome já diz tudo.
struct Failure {
    error: Error,
    reason: Cow<'static, str>,
}

fn failure(error: Error, reason: impl Into<Cow<'static, str>>) -> Failure {
    Failure { error, reason: reason.into() }
}

fn invalid(reason: impl Into<Cow<'static, str>>) -> Failure {
    failure(Error::InvalidValue, reason)
}

fn unknown() -> Failure {
    failure(Error::UnknownCommand, "")
}

fn no_room() -> Failure {
    failure(Error::NoRoom, "nao cabem mais tarefas")
}

/// Lê e executa comandos para sempre.
pub fn run() -> ! {
    let mut history = History::default();
    let mut keyboard = Keyboard::default();
    loop {
        let Some(line) = keyboard.read_line("vibeOS> ", &history) else { continue };
        history.add(&line);
        match line.trim() {
            "" => {}
            // Ver o registo não conta como acontecimento: assim, consultá-lo
            // muitas vezes não apaga o que interessa.
            "log" => log::show(log::CAPACITY),
            text if text.contains(UNREADABLE) => {
                record("(linha ilegivel)", || Err(failure(Error::InvalidText, "a linha nao e UTF-8")));
            }
            command => record(command, || run_in_task(command)),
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
                show!("ERRO {}: \"{what}\"\n", error.name());
            } else {
                show!("ERRO {}: {reason}\n", error.name());
            }
        }
    }
}

struct Job {
    command: String,
    result: Option<Result<(), Failure>>,
}

/// Cada comando corre numa tarefa sua, para o Ctrl+C poder acabar com ele.
fn run_in_task(command: &str) -> Result<(), Failure> {
    // O terminal fica à espera, por isso `job` existe até a tarefa acabar.
    let mut job = Job { command: String::from(command), result: None };
    let id = scheduler::spawn(command, run_job, &raw mut job as usize).ok_or_else(no_room)?;
    terminal::set_command(Some(id));
    scheduler::join(id);
    terminal::set_command(None);
    job.result.take().unwrap_or_else(|| {
        show!("^C\n");
        Err(failure(Error::Interrupted, "alguem o parou a meio"))
    })
}

extern "C" fn run_job(job: usize) {
    let job = unsafe { &mut *(job as *mut Job) };
    job.result = Some(execute(&job.command));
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
        "echo" => show!("{argument}\n"),
        "calc" => calculate(argument)?,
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
        _ if !argument.is_empty() => return Err(unknown()),
        "help" => terminal::write_str(HELP),
        "mem" => show_memory(),
        "uptime" => {
            let elapsed = clock::milliseconds();
            show!("uptime: {}.{:03} s\n", elapsed / 1_000, elapsed % 1_000);
        }
        "ticks" => show!(
            "ticks: {}; outras IRQ: {}\n",
            interrupts::ticks(),
            interrupts::unexpected(),
        ),
        "tasks" => show_tasks(),
        "demo" => demo()?,
        "loop" => {
            let id = scheduler::spawn("presa", stuck, 0).ok_or_else(no_room)?;
            show!("A tarefa {id} ficou presa. O resto continua; kill {id} acaba com ela.\n");
        }
        _ => return Err(unknown()),
    }
    Ok(())
}

fn calculate(sum: &str) -> Result<(), Failure> {
    let mut calculator = Calculator::default();
    if !sum.is_empty() {
        show!("{}\n", calculator.evaluate(sum).map_err(invalid)?);
        return Ok(());
    }
    show!("{}Uma linha vazia sai.\n", calc::HELP);
    let mut history = History::default();
    let mut keyboard = Keyboard::default();
    loop {
        let line = keyboard.read_line("calc> ", &history).unwrap_or_default();
        if line.trim().is_empty() {
            return Ok(());
        }
        history.add(&line);
        match calculator.evaluate(&line) {
            Ok(result) => show!("{result}\n"),
            Err(reason) => show!("{reason}\n"),
        }
    }
}

fn show_memory() {
    let usage = memory::usage();
    show!(
        "memoria: {} KiB usados de {} KiB, em {} pedacos; maximo ate agora: {} KiB\n",
        usage.used / 1024,
        usage.capacity / 1024,
        usage.blocks,
        usage.peak / 1024,
    );
}

fn show_tasks() {
    terminal::write_str(" id  nome                  estado      CPU\n");
    for task in scheduler::list() {
        show!(
            "{:>3}  {:<20}  {:<9} {:>4}.{:03} s\n",
            task.id,
            task.name.as_str(),
            task.state,
            task.milliseconds / 1_000,
            task.milliseconds % 1_000,
        );
    }
    show!("trocas: {}\n", scheduler::switches());
}

/// Nenhuma das duas tarefas cede a vez. Se as letras saem misturadas, é o
/// relógio que as está a obrigar a trocar.
fn demo() -> Result<(), Failure> {
    let a = scheduler::spawn("tarefa A", letters, usize::from(b'A')).ok_or_else(no_room)?;
    let b = scheduler::spawn("tarefa B", letters, usize::from(b'B')).ok_or_else(no_room);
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
