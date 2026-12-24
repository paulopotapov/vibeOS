//! As poucas instruções do processador de que o resto do kernel precisa.

use core::arch::asm;

/// Enquanto existir, o CPU não aceita IRQs, e por isso nenhuma outra tarefa
/// corre. Ao desaparecer repõe o estado anterior: podem encaixar-se vários.
pub struct IrqGuard(u64);

impl IrqGuard {
    pub fn new() -> Self {
        let daif: u64;
        unsafe { asm!("mrs {daif}, daif", "msr daifset, #2", daif = out(reg) daif, options(nostack, preserves_flags)) };
        Self(daif)
    }
}

impl Drop for IrqGuard {
    fn drop(&mut self) {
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
