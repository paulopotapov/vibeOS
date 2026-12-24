//! Tempo decorrido desde o arranque, medido pelo contador virtual ARM64.
//! Não é ainda um relógio de calendário nem depende de interrupções.

use core::arch::asm;
use core::sync::atomic::{AtomicU64, Ordering};

static START: AtomicU64 = AtomicU64::new(0);
static FREQUENCY: AtomicU64 = AtomicU64::new(0);

fn counter() -> u64 {
    let value: u64;
    unsafe { asm!("mrs {value}, cntvct_el0", value = out(reg) value, options(nomem, nostack, preserves_flags)) };
    value
}

pub fn start() -> bool {
    let frequency: u64;
    unsafe { asm!("mrs {value}, cntfrq_el0", value = out(reg) frequency, options(nomem, nostack, preserves_flags)) };
    START.store(counter(), Ordering::Relaxed);
    FREQUENCY.store(frequency, Ordering::Relaxed);
    frequency != 0
}

/// Milissegundos desde `start`; zero enquanto o relógio não arrancar.
pub fn milliseconds() -> u64 {
    let frequency = frequency();
    if frequency == 0 {
        return 0;
    }
    let ticks = counter().wrapping_sub(START.load(Ordering::Relaxed));
    ticks / frequency * 1_000 + (ticks % frequency) * 1_000 / frequency
}

pub fn frequency() -> u64 {
    FREQUENCY.load(Ordering::Relaxed)
}
