//! Tempo decorrido desde o arranque, medido pelo contador virtual ARM64.
//! Não depende de interrupções. A data vem à parte, de `date`.

use core::arch::asm;
use core::sync::atomic::{AtomicU64, Ordering};

static START: AtomicU64 = AtomicU64::new(0);
static FREQUENCY: AtomicU64 = AtomicU64::new(0);

/// O contador do processador. Só serve para medir diferenças.
pub fn counter() -> u64 {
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
    to_milliseconds(counter().wrapping_sub(START.load(Ordering::Relaxed)))
}

pub fn to_milliseconds(ticks: u64) -> u64 {
    match frequency() {
        0 => 0,
        frequency => ticks / frequency * 1_000 + (ticks % frequency) * 1_000 / frequency,
    }
}

/// Arredonda para cima: esperar este tempo nunca é esperar de menos.
pub fn from_milliseconds(milliseconds: u64) -> u64 {
    (milliseconds.saturating_mul(frequency())).div_ceil(1_000)
}

pub fn frequency() -> u64 {
    FREQUENCY.load(Ordering::Relaxed)
}

/// Segundos desde 1970, do relógio PL031 da máquina.
pub fn date() -> u64 {
    unsafe { crate::arch::read32(0x0901_0000) }.into()
}
