//! Só existe na imagem de teste: provoca cada tipo de crash de propósito.

use core::arch::asm;

use crate::{interrupts, scheduler};

pub fn provoke(kind: &str) {
    match kind {
        "excecao" => unsafe { asm!("brk #7") },
        "panic" => panic!("de proposito"),
        "tarefa" => {
            scheduler::spawn("tarefa A", fail, 0);
            scheduler::sleep_ms(1_000);
        }
        "svc" => unsafe { asm!("svc #9", out("x0") _) },
        // Uma pilha num endereço que não existe: guardar registos nela falharia.
        "pilha" => unsafe {
            asm!("mov sp, {bad}", "str xzr, [sp]", bad = in(reg) 0xffff_0000_0000_0000u64, options(noreturn))
        },
        "sp0" => unsafe { asm!("msr spsel, #0", "brk #8", options(noreturn)) },
        // Desce mesmo a EL0, onde ainda não há aplicações, e chama o kernel.
        "el0" => unsafe {
            asm!(
                "msr daifset, #0xf",
                "msr spsr_el1, xzr",
                "adr x9, 2f",
                "msr elr_el1, x9",
                "eret",
                "2: svc #0",
                options(noreturn),
            )
        },
        // O temporizador passa a chegar como FIQ em vez de IRQ.
        "fiq" => {
            interrupts::deliver_as_fiq();
            scheduler::sleep_ms(1_000);
        }
        // A QEMU não deixa provocar um SError verdadeiro daqui. Confirma-se que
        // o processador o deixaria passar e salta-se para o vetor dele.
        "serror" => unsafe {
            let masks: u64;
            asm!("mrs {masks}, daif", masks = out(reg) masks);
            assert!(masks & (1 << 8) == 0, "SError bloqueado");
            asm!(
                "adrp x9, exception_vectors",
                "add x9, x9, :lo12:exception_vectors",
                "add x9, x9, #0x380",
                "br x9",
                options(noreturn),
            )
        },
        _ => {}
    }
}

extern "C" fn fail(_: usize) {
    panic!("tarefa de proposito");
}
