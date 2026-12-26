//! GICv2 da máquina QEMU virt: o temporizador virtual, que marca o ritmo do
//! escalonador, e as IRQs que cada driver pedir com `listen`.

use core::arch::asm;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::arch::{self, IrqGuard};
use crate::program::Frame;
use crate::scheduler;

const DIST: usize = 0x0800_0000;
const CPU: usize = 0x0801_0000;
const TIMER_IRQ: u32 = 27;
/// Avisos de um CPU para outro: há trabalho, e o kernel vai parar.
const WORK_IRQ: u32 = 0;
const STOP_IRQ: u32 = 1;
/// Primeira IRQ que pode vir de um dispositivo; abaixo são locais ao CPU.
const FIRST_SHARED: u32 = 32;
const MAX_IRQ: usize = 128;

static PERIOD: AtomicU32 = AtomicU32::new(0);
/// De quanto em quanto o relógio interrompe cada CPU.
pub const TICK_MS: u64 = 10;

static TICKS: AtomicU64 = AtomicU64::new(0);
static UNEXPECTED: AtomicU64 = AtomicU64::new(0);

/// Quem trata cada IRQ. Só muda com as IRQs bloqueadas.
static mut HANDLERS: [Option<(Handler, usize)>; MAX_IRQ] = [None; MAX_IRQ];

/// Recebe o argumento que se deu a `listen`.
pub type Handler = fn(usize);

fn read(address: usize) -> u32 {
    unsafe { arch::read32(address) }
}

fn write(address: usize, value: u32) {
    unsafe { arch::write32(address, value) };
}

/// O próximo tick deste CPU.
pub fn arm_timer() {
    let period = PERIOD.load(Ordering::Relaxed);
    unsafe {
        asm!("msr cntv_tval_el0, {period}", period = in(reg) u64::from(period), options(nomem, nostack, preserves_flags));
        asm!("msr cntv_ctl_el0, {enabled}", enabled = in(reg) 1u64, options(nomem, nostack, preserves_flags));
        asm!("isb", options(nomem, nostack, preserves_flags));
    }
}

/// Um CPU sem nada para fazer não precisa de acordar a cada tick.
pub fn stop_timer() {
    unsafe { asm!("msr cntv_ctl_el0, xzr", "isb", options(nomem, nostack, preserves_flags)) };
}

pub fn init(counter_frequency: u64) -> bool {
    let period = counter_frequency * TICK_MS / 1000;
    if period == 0 || period > i32::MAX as u64 {
        return false;
    }
    PERIOD.store(period as u32, Ordering::Relaxed);

    write(DIST, 1); // GICD_CTLR
    init_cpu();
    arm_timer();
    arch::allow_interrupts();
    true
}

/// A parte do GIC que é de cada CPU, e que só ele pode preparar.
pub fn init_cpu() {
    write(DIST + 0x100, 1 << TIMER_IRQ | 1 << STOP_IRQ | 1 << WORK_IRQ); // GICD_ISENABLER0
    write(CPU + 0x04, 0xff); // GICC_PMR
    write(CPU, 1); // GICC_CTLR
}

/// Interrompe outro CPU, para ele voltar a escolher o que corre.
pub fn poke(cpu: usize) {
    send(1 << (16 + cpu) | WORK_IRQ);
}

/// Para todos os outros CPUs onde quer que vão. Os que tiverem as IRQs bloqueadas só
/// param quando as abrirem.
pub fn stop_others() {
    send(1 << 24 | STOP_IRQ);
}

fn send(target: u32) {
    // O outro CPU tem de ver o que se escreveu antes do aviso.
    unsafe { asm!("dsb ish", options(nostack, preserves_flags)) };
    write(DIST + 0xf00, target); // GICD_SGIR
}

/// Passa a chamar `handler(argument)` sempre que chegar esta IRQ. Corre com as IRQs
/// bloqueadas, por isso deve só guardar o que chegou e acordar quem o quer.
pub fn listen(irq: u32, handler: Handler, argument: usize) {
    assert!((FIRST_SHARED..MAX_IRQ as u32).contains(&irq));
    let _guard = IrqGuard::new();
    unsafe { (*(&raw mut HANDLERS))[irq as usize] = Some((handler, argument)) };
    // GICD_ITARGETSR tem um byte por IRQ: entregar esta ao CPU 0.
    let target = DIST + 0x800 + irq as usize / 4 * 4;
    let shift = irq % 4 * 8;
    write(target, read(target) & !(0xff << shift) | 1 << shift);
    write(DIST + 0x100 + irq as usize / 32 * 4, 1 << (irq % 32)); // GICD_ISENABLER
}

/// Só na imagem de teste: o CPU passa a receber o temporizador como FIQ.
#[cfg(crash_test)]
pub fn deliver_as_fiq() {
    write(CPU, 1 | 1 << 3); // GICC_CTLR.FIQEn
}

pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}

pub fn unexpected() -> u64 {
    UNEXPECTED.load(Ordering::Relaxed)
}

/// Chamado por `irq.s`, na pilha da tarefa interrompida. Pode só voltar muito
/// depois: se o relógio der a vez a outra, esta fica aqui à espera da sua.
#[no_mangle]
pub extern "C" fn irq_dispatch(frame: &Frame) {
    let acknowledge = read(CPU + 0x0c); // GICC_IAR
    let irq = acknowledge & 0x3ff;
    if irq == 1023 {
        return; // Interrupção espúria, sem EOI.
    }
    if irq == STOP_IRQ {
        loop {
            arch::wait_for_interrupt();
        }
    }
    let guard = IrqGuard::new();
    if irq == TIMER_IRQ {
        arm_timer();
        scheduler::watch(frame);
        // Só um CPU conta o tempo e acorda quem dorme.
        if arch::cpu() == 0 {
            TICKS.fetch_add(1, Ordering::Relaxed);
            scheduler::wake_sleepers();
        }
    } else if irq == WORK_IRQ {
        // Basta ter chegado: `preempt` faz o resto.
    } else if let Some((handler, argument)) = unsafe { (*(&raw const HANDLERS)).get(irq as usize).copied().flatten() } {
        handler(argument);
    } else {
        UNEXPECTED.fetch_add(1, Ordering::Relaxed);
    }
    drop(guard);
    // Fechar a IRQ antes de trocar: a tarefa seguinte também precisa delas.
    write(CPU + 0x10, acknowledge); // GICC_EOIR
    scheduler::preempt();
}
