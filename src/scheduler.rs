//! Escalonador cooperativo: consola e duas tarefas Rust, em rotação.
//! Só o CPU 0 executa tarefas; a IRQ do temporizador não troca contextos.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crate::{interrupts, memory};

const TASKS: usize = 3;
const STACK_SIZE: usize = 8192;

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct Context {
    _words: [u64; 24],
}

const _: () = assert!(core::mem::size_of::<Context>() == 192);
const _: () = assert!(core::mem::align_of::<Context>() == 16);

static mut CONTEXTS: [Context; TASKS] = [Context { _words: [0; 24] }; TASKS];
static CURRENT: AtomicUsize = AtomicUsize::new(0);
static SWITCHES: AtomicU64 = AtomicU64::new(0);
static STEPS_A: AtomicU64 = AtomicU64::new(0);
static STEPS_B: AtomicU64 = AtomicU64::new(0);

/// Só na imagem de teste: faz a próxima tarefa falhar de propósito.
#[cfg(crash_test)]
pub static CRASH_WORKER: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

unsafe extern "C" {
    fn init_kernel_context(
        context: *mut Context,
        stack_top: usize,
        entry: extern "C" fn(usize) -> !,
        argument: usize,
    );
    fn switch_kernel_context(current: *mut Context, next: *mut Context);
}

fn context(index: usize) -> *mut Context {
    // O CPU 0 é o único que modifica os contextos e só nos pontos de yield.
    unsafe { (&raw mut CONTEXTS).cast::<Context>().add(index) }
}

pub fn init() -> bool {
    for id in 1..TASKS {
        let stack = match memory::allocate(STACK_SIZE, 16) {
            Some(stack) => stack,
            None => return false,
        };
        let top = unsafe { stack.as_mut_ptr().add(stack.len()) } as usize;
        unsafe { init_kernel_context(context(id), top, worker, id) };
    }
    true
}

pub fn yield_now() {
    let current = CURRENT.load(Ordering::Relaxed);
    let next = (current + 1) % TASKS;
    CURRENT.store(next, Ordering::Relaxed);
    SWITCHES.fetch_add(1, Ordering::Relaxed);
    unsafe { switch_kernel_context(context(current), context(next)) };
}

extern "C" fn worker(id: usize) -> ! {
    let mut last_tick = u64::MAX;
    loop {
        #[cfg(crash_test)]
        if CRASH_WORKER.load(Ordering::Relaxed) {
            panic!("tarefa de proposito");
        }
        let tick = interrupts::ticks();
        if tick != last_tick {
            let steps = if id == 1 { &STEPS_A } else { &STEPS_B };
            steps.fetch_add(1, Ordering::Relaxed);
            last_tick = tick;
        }
        yield_now();
    }
}

/// Quem está a executar, para o registo de erros.
pub fn current_name() -> &'static str {
    match CURRENT.load(Ordering::Relaxed) {
        0 => "kernel",
        1 => "tarefa A",
        _ => "tarefa B",
    }
}

pub fn stats() -> (u64, u64, u64) {
    (
        STEPS_A.load(Ordering::Relaxed),
        STEPS_B.load(Ordering::Relaxed),
        SWITCHES.load(Ordering::Relaxed),
    )
}
