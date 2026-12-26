//! Tempo decorrido desde o arranque, medido pelo contador virtual ARM64.
//! Não depende de interrupções. A data vem à parte, de `date`.

use core::arch::asm;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crate::calendar::{Zone, ZONES};
use crate::settings;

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

/// Um número difícil de adivinhar, mas não para segredos: mistura o contador com os
/// números anteriores.
pub fn random() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0x9e37_79b9_7f4a_7c15);
    // Um número ímpar nunca é zero: dois CPUs ao mesmo tempo ficam com valores diferentes.
    let step = counter().wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut value = LAST.fetch_add(step, Ordering::Relaxed).wrapping_add(step);
    value = (value ^ value >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ value >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^= value >> 31;
    value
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

static ZONE: AtomicUsize = AtomicUsize::new(0);

pub fn zone() -> &'static Zone {
    &ZONES[ZONE.load(Ordering::Relaxed)]
}

/// Escolhe a hora de que sítio se mostra, pelo lugar em `ZONES`.
pub fn set_zone(index: usize) {
    ZONE.store(index.min(ZONES.len() - 1), Ordering::Relaxed);
}

/// Volta à que ficou escolhida da última vez.
pub fn remember_zone() {
    let chosen = settings::get("hora");
    set_zone(ZONES.iter().position(|zone| Some(zone.name) == chosen.as_deref()).unwrap_or(0));
}

/// Como `date`, mas na hora de quem está a usar isto.
pub fn local() -> u64 {
    zone().local(date())
}
