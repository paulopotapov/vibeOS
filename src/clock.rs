//! Tempo decorrido desde o arranque, medido pelo contador virtual ARM64.
//! Não é ainda um relógio de calendário nem depende de interrupções.

use core::arch::asm;

pub struct Clock {
    start: u64,
    frequency: u64,
}

fn counter() -> u64 {
    let value: u64;
    unsafe { asm!("mrs {value}, cntvct_el0", value = out(reg) value, options(nomem, nostack, preserves_flags)) };
    value
}

impl Clock {
    pub fn start() -> Option<Self> {
        let frequency: u64;
        unsafe { asm!("mrs {value}, cntfrq_el0", value = out(reg) frequency, options(nomem, nostack, preserves_flags)) };
        if frequency == 0 {
            return None;
        }
        Some(Self { start: counter(), frequency })
    }

    pub fn elapsed(&self) -> (u64, u64) {
        let ticks = counter().wrapping_sub(self.start);
        let seconds = ticks / self.frequency;
        let milliseconds = (ticks % self.frequency) * 1_000 / self.frequency;
        (seconds, milliseconds)
    }

    pub fn frequency(&self) -> u64 {
        self.frequency
    }
}
