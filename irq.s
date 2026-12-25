.section .text, "ax"
.balign 4
.global irq_current_spx
.global sync_from_program
.global enter_program
.type enter_program, %function

// Uma IRQ pode interromper qualquer instrução, do kernel ou de um programa.
// Preservar todos os registos gerais, SIMD e o estado de FP antes de chamar Rust.
//
// irq_dispatch pode trocar de tarefa antes de voltar. Este bloco fica na pilha
// de kernel da tarefa interrompida e só é reposto quando ela voltar a correr.
// Entretanto outras IRQs reescrevem ELR_EL1 e SPSR_EL1, por isso também vão na
// pilha. A pilha do programa (SP_EL0) é guardada por context_switch.s.
//
//  0..247: x0..x30; 256..767: q0..q31; 768: FPCR; 776: FPSR;
//  784: ELR_EL1 (onde continuar); 792: SPSR_EL1 (estado do processador).
.macro save_frame
    sub sp, sp, #800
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
    stp q0, q1, [sp, #256]
    stp q2, q3, [sp, #288]
    stp q4, q5, [sp, #320]
    stp q6, q7, [sp, #352]
    stp q8, q9, [sp, #384]
    stp q10, q11, [sp, #416]
    stp q12, q13, [sp, #448]
    stp q14, q15, [sp, #480]
    stp q16, q17, [sp, #512]
    stp q18, q19, [sp, #544]
    stp q20, q21, [sp, #576]
    stp q22, q23, [sp, #608]
    stp q24, q25, [sp, #640]
    stp q26, q27, [sp, #672]
    stp q28, q29, [sp, #704]
    stp q30, q31, [sp, #736]
    mrs x0, fpcr
    mrs x1, fpsr
    add x2, sp, #768
    stp x0, x1, [x2]
    mrs x0, elr_el1
    mrs x1, spsr_el1
    stp x0, x1, [x2, #16]
.endm

.macro restore_frame_and_return
    add x2, sp, #768
    ldp x0, x1, [x2, #16]
    msr elr_el1, x0
    msr spsr_el1, x1
    ldp x0, x1, [x2]
    msr fpcr, x0
    msr fpsr, x1
    ldp q0, q1, [sp, #256]
    ldp q2, q3, [sp, #288]
    ldp q4, q5, [sp, #320]
    ldp q6, q7, [sp, #352]
    ldp q8, q9, [sp, #384]
    ldp q10, q11, [sp, #416]
    ldp q12, q13, [sp, #448]
    ldp q14, q15, [sp, #480]
    ldp q16, q17, [sp, #512]
    ldp q18, q19, [sp, #544]
    ldp q20, q21, [sp, #576]
    ldp q22, q23, [sp, #608]
    ldp q24, q25, [sp, #640]
    ldp q26, q27, [sp, #672]
    ldp q28, q29, [sp, #704]
    ldp q30, q31, [sp, #736]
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
    add sp, sp, #800
    eret
.endm

irq_current_spx:
    save_frame
    mov x0, sp                      // O bloco que se acabou de guardar.
    bl irq_dispatch
    restore_frame_and_return

// Um programa em EL0 fez um SVC, ou algo que não pode. O mesmo bloco serve de
// pedido e de resposta: Rust lê os argumentos e escreve lá o resultado.
sync_from_program:
    save_frame
    mrs x0, esr_el1                 // Motivo da exceção.
    mrs x1, far_el1                 // Endereço que falhou, se houver.
    mov x2, sp                      // O bloco que se acabou de guardar.
    msr daifclr, #7                 // Daqui em diante já pode haver IRQs e trocas.
    bl program_exception
    msr daifset, #7                 // ELR e SPSR não podem mudar até ao ERET.
    restore_frame_and_return

// enter_program(entrada, topo_da_pilha, argumento)
//
// Desce para EL0. Não volta: um programa acaba por uma chamada de sistema ou por
// um erro. Os registos vão a zeros, para não levarem nada do kernel com eles.
enter_program:
    msr daifset, #0xf
    msr elr_el1, x0
    msr sp_el0, x1
    msr spsr_el1, xzr               // EL0, com as interrupções abertas.
    mov x0, x2
    .irp register, 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30
    mov x\register, xzr
    .endr
    .irp register, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
    movi v\register\().2d, #0
    .endr
    msr fpcr, xzr
    msr fpsr, xzr
    msr tpidr_el0, xzr
    eret
