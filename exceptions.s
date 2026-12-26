.section .text.vectors, "ax"
.balign 0x800

// VBAR_EL1 tem 16 entradas de 128 bytes: quatro origens, cada uma com exceção
// síncrona, IRQ, FIQ e SError. Quatro são esperadas; as outras passam o
// seu número a crash_entry, que mostra o que aconteceu antes de parar.
.macro vector target
    b \target
    .balign 0x80
.endm

.macro vector_crash number
    mov x0, #\number
    b crash_entry
    .balign 0x80
.endm

.global exception_vectors
exception_vectors:
    vector_crash 0                  // +0x000: EL1, SP0, síncrona
    vector_crash 1                  // +0x080: EL1, SP0, IRQ
    vector_crash 2                  // +0x100: EL1, SP0, FIQ
    vector_crash 3                  // +0x180: EL1, SP0, SError
    vector sync_current_spx         // +0x200: EL1, SPx, síncrona
    vector irq_current_spx          // +0x280: EL1, SPx, IRQ
    vector_crash 6                  // +0x300: EL1, SPx, FIQ
    vector_crash 7                  // +0x380: EL1, SPx, SError
    vector sync_from_program        // +0x400: EL0 AArch64, síncrona
    vector irq_current_spx          // +0x480: EL0 AArch64, IRQ
    vector_crash 10                 // +0x500: EL0 AArch64, FIQ
    vector_crash 11                 // +0x580: EL0 AArch64, SError
    vector_crash 12                 // +0x600: EL0 AArch32, síncrona
    vector_crash 13                 // +0x680: EL0 AArch32, IRQ
    vector_crash 14                 // +0x700: EL0 AArch32, FIQ
    vector_crash 15                 // +0x780: EL0 AArch32, SError

.section .text, "ax"
.balign 4
sync_current_spx:
    // Só um SVC volta ao código interrompido. Tudo o resto é um crash, e a
    // pilha pode ser a causa: decidir sem lhe tocar.
    msr tpidr_el1, x0              // Guardar x0 sem usar memória.
    mrs x0, esr_el1
    ubfx x0, x0, #26, #6           // ESR_EL1.EC
    cmp x0, #0x15                  // SVC de AArch64.
    b.ne .Lsync_crash
    mrs x0, tpidr_el1

    // 31 registos gerais: 248 bytes, arredondados a 256 para manter SP alinhado.
    sub sp, sp, #256
    stp x0, x1, [sp, #0]
    stp x2, x3, [sp, #16]
    stp x4, x5, [sp, #32]
    stp x6, x7, [sp, #48]
    stp x8, x9, [sp, #64]
    stp x10, x11, [sp, #80]
    stp x12, x13, [sp, #96]
    stp x14, x15, [sp, #112]
    stp x16, x17, [sp, #128]
    stp x18, x19, [sp, #144]
    stp x20, x21, [sp, #160]
    stp x22, x23, [sp, #176]
    stp x24, x25, [sp, #192]
    stp x26, x27, [sp, #208]
    stp x28, x29, [sp, #224]
    str x30, [sp, #240]

    mrs x0, esr_el1                // Motivo da exceção.
    mrs x1, elr_el1                // Endereço ao qual ERET voltará.
    mov x2, sp                     // Apontador para os registos guardados.
    bl exception_dispatch          // Handler em Rust (ou na demo Assembly).
    str x0, [sp, #0]               // Valor devolvido ao chamador em x0.

    ldp x0, x1, [sp, #0]
    ldp x2, x3, [sp, #16]
    ldp x4, x5, [sp, #32]
    ldp x6, x7, [sp, #48]
    ldp x8, x9, [sp, #64]
    ldp x10, x11, [sp, #80]
    ldp x12, x13, [sp, #96]
    ldp x14, x15, [sp, #112]
    ldp x16, x17, [sp, #128]
    ldp x18, x19, [sp, #144]
    ldp x20, x21, [sp, #160]
    ldp x22, x23, [sp, #176]
    ldp x24, x25, [sp, #192]
    ldp x26, x27, [sp, #208]
    ldp x28, x29, [sp, #224]
    ldr x30, [sp, #240]
    add sp, sp, #256
    eret

.Lsync_crash:
    mov x0, #4

// x0 traz o número do vetor. Daqui não se volta, por isso não se guardam
// registos, e usa-se uma pilha própria porque a outra pode estar estragada.
crash_entry:
    msr daifset, #0xf
    adrp x1, __crash_stack_top
    add x1, x1, :lo12:__crash_stack_top
    mrs x2, mpidr_el1
    and x2, x2, #7                 // Cada CPU tem a sua: 16 KiB, para baixo.
    sub x1, x1, x2, lsl #14
    mov sp, x1
    mrs x1, esr_el1                // Motivo da exceção.
    mrs x2, elr_el1                // Onde aconteceu.
    mrs x3, far_el1                // Endereço de memória que falhou, se houver.
    bl crash_dispatch              // Handler em Rust (ou na demo Assembly).
.Lhalt:
    wfe
    b .Lhalt
