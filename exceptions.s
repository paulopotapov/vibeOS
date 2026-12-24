.section .text.vectors, "ax"
.balign 0x800
.global exception_vectors

// VBAR_EL1 tem 16 entradas de 128 bytes. Só a exceção síncrona do EL1h
// está implementada; as outras param sem voltar a executar código desconhecido.
.macro vector target
    b \target
    .balign 0x80
.endm

exception_vectors:
    vector unexpected_exception    // +0x000: EL1, SP0, síncrona
    vector unexpected_exception    // +0x080: EL1, SP0, IRQ
    vector unexpected_exception    // +0x100: EL1, SP0, FIQ
    vector unexpected_exception    // +0x180: EL1, SP0, SError
    vector sync_current_spx         // +0x200: EL1, SPx, síncrona
    vector unexpected_exception    // +0x280: EL1, SPx, IRQ
    vector unexpected_exception    // +0x300: EL1, SPx, FIQ
    vector unexpected_exception    // +0x380: EL1, SPx, SError
    vector unexpected_exception    // +0x400: EL0 AArch64, síncrona
    vector unexpected_exception    // +0x480: EL0 AArch64, IRQ
    vector unexpected_exception    // +0x500: EL0 AArch64, FIQ
    vector unexpected_exception    // +0x580: EL0 AArch64, SError
    vector unexpected_exception    // +0x600: EL0 AArch32, síncrona
    vector unexpected_exception    // +0x680: EL0 AArch32, IRQ
    vector unexpected_exception    // +0x700: EL0 AArch32, FIQ
    vector unexpected_exception    // +0x780: EL0 AArch32, SError

.section .text, "ax"
.balign 4
sync_current_spx:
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
    bl exception_dispatch          // Demonstração agora; futura função em Rust.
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

unexpected_exception:
    msr daifset, #0xf
.Lhalt:
    wfe
    b .Lhalt
