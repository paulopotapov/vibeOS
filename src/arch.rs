//! As poucas instruções do processador de que o resto do kernel precisa.

use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// O cadeado do kernel: zero, ou o número do CPU que o tem, mais um.
static OWNER: AtomicU32 = AtomicU32::new(0);
/// Quantos `IrqGuard` tem o dono. Só ele lhe mexe.
static DEPTH: AtomicU32 = AtomicU32::new(0);
/// Antes de haver MMU há um só CPU, e o cadeado ainda não funcionaria.
static SHARED: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn take_lock(lock: *const AtomicU32, value: u32);
    fn release_lock(lock: *const AtomicU32);
}

/// O CPU onde isto corre. Com as IRQs abertas, a resposta pode já não ser verdade.
pub fn cpu() -> usize {
    let value: usize;
    unsafe { asm!("mrs {value}, mpidr_el1", value = out(reg) value, options(nomem, nostack, preserves_flags)) };
    value & 0xff
}

/// Daqui em diante os outros CPUs contam. Chamar sem nenhum `IrqGuard` por largar.
pub fn start_sharing() {
    SHARED.store(true, Ordering::Relaxed);
}

/// Enquanto existir, este CPU não aceita IRQs e tem o cadeado do kernel: nenhuma outra
/// tarefa mexe no que só se mexe assim, neste CPU ou noutro. Ao desaparecer repõe o
/// estado anterior: podem encaixar-se vários. Deve durar pouco, porque os outros CPUs
/// podem estar à espera.
pub struct IrqGuard(u64);

/// Quantos `IrqGuard` estão por largar. Quem troca de tarefa guarda este número, que é
/// de cada uma, e repõe-no quando ela voltar.
pub fn depth() -> u32 {
    DEPTH.load(Ordering::Relaxed)
}

pub fn set_depth(depth: u32) {
    DEPTH.store(depth, Ordering::Relaxed);
}

/// Larga o cadeado, seja qual for a conta: uma tarefa nova não traz nenhum.
pub fn unlock() {
    set_depth(0);
    unsafe { release_lock(&OWNER) };
}

/// Fica com o cadeado para sempre, porque o kernel vai parar. Se quem o tem não o
/// largar em 50 milissegundos, tira-lho: também já parou.
pub fn seize() {
    if !SHARED.load(Ordering::Relaxed) {
        return;
    }
    let me = cpu() as u32 + 1;
    let start = crate::clock::counter();
    while OWNER.load(Ordering::Relaxed) != me && OWNER.compare_exchange(0, me, Ordering::Acquire, Ordering::Relaxed).is_err() {
        if crate::clock::counter() - start > crate::clock::from_milliseconds(50) {
            OWNER.store(me, Ordering::Relaxed);
        }
    }
    set_depth(depth() + 1);
}

pub fn allow_interrupts() {
    unsafe { asm!("msr daifclr, #2", options(nostack, preserves_flags)) };
}

impl IrqGuard {
    pub fn new() -> Self {
        let daif: u64;
        unsafe { asm!("mrs {daif}, daif", "msr daifset, #2", daif = out(reg) daif, options(nostack, preserves_flags)) };
        if SHARED.load(Ordering::Relaxed) {
            let me = cpu() as u32 + 1;
            // Só este CPU lá põe este número: se lá está, o cadeado já é dele.
            if OWNER.load(Ordering::Relaxed) == me {
                set_depth(depth() + 1);
            } else {
                unsafe { take_lock(&OWNER, me) };
                set_depth(1);
            }
        }
        Self(daif)
    }
}

impl Drop for IrqGuard {
    fn drop(&mut self) {
        if SHARED.load(Ordering::Relaxed) {
            match depth() {
                1 => unlock(),
                more => set_depth(more - 1),
            }
        }
        // Repor tudo e não só as IRQs: se houve uma troca de tarefa pelo meio, a
        // outra pode ter saído de uma interrupção, onde também a FIQ e o SError
        // estão bloqueados.
        unsafe { asm!("msr daif, {daif}", daif = in(reg) self.0, options(nostack, preserves_flags)) };
    }
}

/// Adormece o CPU até chegar uma IRQ.
pub fn wait_for_interrupt() {
    unsafe { asm!("dsb sy", "wfi", options(nostack, preserves_flags)) };
}

/// Leitura de um registo de dispositivo. É sempre um `ldr` simples: algumas
/// VMs não sabem emular as formas mais elaboradas que o compilador escolheria.
///
/// # Safety
/// `address` tem de ser um registo de 32 bits mapeado.
pub unsafe fn read32(address: usize) -> u32 {
    let value: u32;
    unsafe { asm!("ldr {value:w}, [{address}]", value = out(reg) value, address = in(reg) address, options(nostack, preserves_flags)) };
    value
}

/// # Safety
/// `address` tem de ser um registo de 32 bits mapeado.
pub unsafe fn write32(address: usize, value: u32) {
    unsafe { asm!("str {value:w}, [{address}]", value = in(reg) value, address = in(reg) address, options(nostack, preserves_flags)) };
}
