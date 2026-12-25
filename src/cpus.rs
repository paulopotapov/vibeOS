//! Os outros CPUs. A máquina arranca só com o primeiro; os restantes são ligados
//! daqui, um a um, e passam a tirar trabalho da mesma fila de tarefas.

use core::arch::asm;
use core::sync::atomic::{AtomicUsize, Ordering};

use crate::{arch, clock, interrupts, machine, scheduler};

/// O GICv2 não conhece mais do que oito.
pub const MAX: usize = 8;
/// Número PSCI do pedido para ligar um CPU.
const CPU_ON: u64 = 0xc400_0003;
const TIMEOUT_MS: u64 = 1_000;

/// O que um CPU precisa de saber para começar. Lido por `cpus.s`.
#[repr(C, align(64))]
struct Start {
    mair: u64,
    tcr: u64,
    ttbr0: u64,
    sctlr: u64,
    stack: usize,
    main: extern "C" fn() -> !,
}

static ONLINE: AtomicUsize = AtomicUsize::new(1);

unsafe extern "C" {
    fn call_firmware(function: u64, a: usize, b: usize, c: usize, use_smc: bool) -> i64;
    fn cpu_entry();
}

macro_rules! register {
    ($name:literal) => {{
        let value: u64;
        unsafe { asm!(concat!("mrs {value}, ", $name), value = out(reg) value, options(nomem, nostack, preserves_flags)) };
        value
    }};
}

pub fn count() -> usize {
    ONLINE.load(Ordering::Relaxed)
}

/// Liga todos os que houver. Um que não responda fica de fora e mais nada.
pub fn start() {
    let Some(tree) = machine::tree() else { return };
    let mut use_smc = None;
    let mut others = [false; MAX];
    tree.each(|node| {
        if node.is("arm,psci-0.2") || node.is("arm,psci-1.0") || node.is("arm,psci") {
            use_smc = node.method().map(|method| method == "smc");
        }
        if let Some(number) = node.cpu().filter(|number| (1..MAX).contains(number)) {
            others[number] = true;
        }
    });
    let Some(use_smc) = use_smc else { return };
    for number in (1..MAX).filter(|number| others[*number]) {
        if turn_on(number, use_smc).is_none() {
            return;
        }
    }
}

fn turn_on(number: usize, use_smc: bool) -> Option<()> {
    let start = Start {
        mair: register!("mair_el1"),
        tcr: register!("tcr_el1"),
        ttbr0: register!("ttbr0_el1"),
        sctlr: register!("sctlr_el1"),
        stack: scheduler::prepare_cpu(number)?,
        main,
    };
    // Ele começa sem caches: o que lhe deixamos tem de chegar mesmo à RAM.
    unsafe { asm!("dc cvac, {start}", "dsb sy", start = in(reg) &raw const start, options(nostack, preserves_flags)) };
    let before = count();
    if unsafe { call_firmware(CPU_ON, number, cpu_entry as *const () as usize, &raw const start as usize, use_smc) } != 0 {
        return None;
    }
    let deadline = scheduler::deadline(TIMEOUT_MS);
    // Até ele responder, `start` ainda lhe pode fazer falta.
    while ONLINE.load(Ordering::Acquire) == before {
        assert!(clock::counter() < deadline, "o CPU {number} ligou-se mas nao respondeu");
        core::hint::spin_loop();
    }
    Some(())
}

/// A primeira função Rust de cada um dos outros CPUs. Já está na pilha da tarefa que
/// só dorme, que é a primeira que lá corre.
extern "C" fn main() -> ! {
    interrupts::init_cpu();
    scheduler::join_in();
    ONLINE.fetch_add(1, Ordering::Release);
    arch::allow_interrupts();
    scheduler::rest()
}
