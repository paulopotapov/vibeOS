//! Só existe na imagem de teste: provoca cada tipo de crash de propósito.

use core::arch::asm;

use crate::{clock, interrupts, scheduler};

pub fn provoke(kind: &str) {
    match kind {
        "excecao" => unsafe { asm!("brk #7") },
        "panic" => panic!("de proposito"),
        "tarefa" => {
            scheduler::spawn("tarefa A", fail, 0);
            scheduler::sleep_ms(1_000);
        }
        // Uma app que rebenta: só ela acaba.
        "app" => {
            for (name, entry) in [("app A", app_panic as extern "C" fn(usize)), ("app B", app_overflow), ("app C", app_exception)] {
                if let Some(id) = scheduler::spawn(name, entry, 0) {
                    scheduler::join(id);
                }
            }
        }
        "svc" => unsafe { asm!("svc #9", out("x0") _) },
        // Uma pilha num endereço que não existe: guardar registos nela falharia.
        "pilha" => unsafe {
            asm!("mov sp, {bad}", "str xzr, [sp]", bad = in(reg) 0xffff_0000_0000_0000u64, options(noreturn))
        },
        // Chamar-se a si própria até a pilha acabar, na tarefa do terminal e
        // noutra: as pilhas estão em sítios diferentes.
        "recursao" => {
            overflow(1);
        }
        "recursao tarefa" => {
            scheduler::spawn("tarefa A", overflow_task, 0);
            scheduler::sleep_ms(1_000);
        }
        "nulo" => unsafe { asm!("ldr x9, [{zero}]", zero = in(reg) 0u64, out("x9") _) },
        "codigo" => unsafe { asm!("adr x9, .", "str xzr, [x9]", out("x9") _) },
        "dados" => {
            let instruction = 0xd65f_03c0u32; // ret
            unsafe { asm!("blr {address}", address = in(reg) &raw const instruction, clobber_abi("C")) };
        }
        "sp0" => unsafe { asm!("msr spsel, #0", "brk #8", options(noreturn)) },
        // Desce mesmo a EL0, onde ainda não há aplicações. O código do kernel não
        // se pode executar de lá: a primeira instrução já falha.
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
        // O temporizador passa a chegar como FIQ em vez de IRQ, só neste CPU. Se ele
        // adormecesse, parava o relógio dele.
        "fiq" => {
            interrupts::deliver_as_fiq();
            let end = scheduler::deadline(1_000);
            while clock::counter() < end {
                core::hint::spin_loop();
            }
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

extern "C" fn app_panic(_: usize) {
    scheduler::set_expendable();
    panic!("app de proposito");
}

extern "C" fn app_overflow(_: usize) {
    scheduler::set_expendable();
    overflow(1);
}

extern "C" fn app_exception(_: usize) {
    scheduler::set_expendable();
    unsafe { asm!("brk #9") };
}

extern "C" fn overflow_task(_: usize) {
    overflow(1);
}

#[allow(unconditional_recursion)]
fn overflow(depth: u64) -> u64 {
    let here = core::hint::black_box([depth; 32]);
    core::hint::black_box(overflow(depth + 1)) + here[0]
}
