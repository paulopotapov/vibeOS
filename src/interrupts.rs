//! GICv2 da máquina QEMU virt: apenas a interrupção do temporizador virtual.

use core::arch::asm;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::scheduler;

const DIST: usize = 0x0800_0000;
const CPU: usize = 0x0801_0000;
const TIMER_IRQ: u32 = 27;

static PERIOD: AtomicU32 = AtomicU32::new(0);
static TICKS: AtomicU64 = AtomicU64::new(0);
static UNEXPECTED: AtomicU64 = AtomicU64::new(0);

fn read(address: usize) -> u32 {
    unsafe { read_volatile(address as *const u32) }
}

fn write(address: usize, value: u32) {
    unsafe { write_volatile(address as *mut u32, value) };
}

fn arm_timer(period: u32) {
    unsafe {
        asm!("msr cntv_tval_el0, {period}", period = in(reg) u64::from(period), options(nomem, nostack, preserves_flags));
        asm!("msr cntv_ctl_el0, {enabled}", enabled = in(reg) 1u64, options(nomem, nostack, preserves_flags));
        asm!("isb", options(nomem, nostack, preserves_flags));
    }
}

pub fn init(counter_frequency: u64) -> bool {
    let period = counter_frequency / 100;
    if period == 0 || period > i32::MAX as u64 {
        return false;
    }
    PERIOD.store(period as u32, Ordering::Relaxed);

    // PPI 27 é local ao CPU 0; os restantes CPUs ainda estão parados.
    write(DIST + 0x100, 1 << TIMER_IRQ); // GICD_ISENABLER0
    write(CPU + 0x04, 0xff);              // GICC_PMR
    write(CPU, 1);                        // GICC_CTLR
    write(DIST, 1);                       // GICD_CTLR
    arm_timer(period as u32);
    unsafe { asm!("msr daifclr, #2", options(nomem, nostack, preserves_flags)) };
    true
}

/// Só na imagem de teste: liga GICC_CTLR.FIQEn.
#[cfg(crash_test)]
pub fn deliver_as_fiq() {
    write(CPU, 1 | 1 << 3);
}

pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}

pub fn unexpected() -> u64 {
    UNEXPECTED.load(Ordering::Relaxed)
}

pub fn sleep_ms(milliseconds: u64) {
    // Acrescentar um tick evita acordar antes do prazo quando o pedido chega
    // imediatamente antes da próxima interrupção periódica.
    let count = if milliseconds == 0 { 0 } else { milliseconds.div_ceil(10).saturating_add(1) };
    let target = ticks().saturating_add(count);
    while ticks() < target {
        scheduler::yield_now();
        unsafe { asm!("wfi", options(nomem, nostack, preserves_flags)) };
    }
}

#[no_mangle]
pub extern "C" fn irq_dispatch() {
    let acknowledge = read(CPU + 0x0c); // GICC_IAR
    match acknowledge & 0x3ff {
        TIMER_IRQ => {
            arm_timer(PERIOD.load(Ordering::Relaxed));
            TICKS.fetch_add(1, Ordering::Relaxed);
        }
        1023 => return, // Interrupção espúria, sem EOI.
        _ => {
            UNEXPECTED.fetch_add(1, Ordering::Relaxed);
        }
    }
    write(CPU + 0x10, acknowledge); // GICC_EOIR
}
