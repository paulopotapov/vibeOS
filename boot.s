.section .text.boot, "ax"
.balign 8
.global _start
.type _start, %function

// Entrada AArch64 para a máquina QEMU virt. Ainda não há MMU.
_start:
    msr daifset, #0xf                // Bloquear interrupções até existir uma tabela de vetores.

    mrs x1, mpidr_el1
    and x1, x1, #0xff                // Só o CPU 0 continua nesta primeira versão.
    cbnz x1, .Lpark

    mrs x1, CurrentEL
    cmp x1, #0x8                    // Se QEMU iniciou em EL2, descer para EL1h.
    b.ne .Lcheck_el1
    movz x2, #0x8000, lsl #16      // HCR_EL2.RW: EL1 em AArch64.
    msr hcr_el2, x2
    msr cptr_el2, xzr               // Não bloquear FP/SIMD em EL1.
    mov x2, #3                     // Permitir contadores físicos e virtuais em EL1.
    msr cnthctl_el2, x2
    msr cntvoff_el2, xzr
    mov x2, #0x3c5                 // EL1h, com DAIF bloqueadas.
    msr spsr_el2, x2
    adr x2, .Linit_el1
    msr elr_el2, x2
    eret

.Lcheck_el1:
    cmp x1, #0x4
    b.ne .Lpark                     // Esta imagem não prepara EL3.

.Linit_el1:
    mrs x2, cpacr_el1
    orr x2, x2, #(3 << 20)         // FP/SIMD disponíveis para código Rust futuro.
    msr cpacr_el1, x2
    isb

    adrp x2, __bss_start
    add x2, x2, :lo12:__bss_start
    adrp x3, __bss_end
    add x3, x3, :lo12:__bss_end
.Lclear_bss:
    cmp x2, x3
    b.hs .Lbss_done
    str xzr, [x2], #8
    b .Lclear_bss
.Lbss_done:
    adrp x2, __stack_top
    add x2, x2, :lo12:__stack_top
    mov sp, x2

    adrp x2, exception_vectors
    add x2, x2, :lo12:exception_vectors
    msr vbar_el1, x2                // Base da tabela de exceções de EL1.
    isb
    msr daifclr, #5                 // Deixar chegar SError e FIQ: já há quem os mostre.

    movz x0, #0x4000, lsl #16      // DTB da QEMU virt no início da RAM.
    bl kernel_main                 // Entra no kernel Rust (ou na demo Assembly).

.Lpark:
    wfe
    b .Lpark
