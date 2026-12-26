.section .text, "ax"
.balign 4
.global init_kernel_context
.type init_kernel_context, %function
.global switch_kernel_context
.type switch_kernel_context, %function

// Contexto de EL1 (192 bytes, alinhamento de 16 bytes):
//  0..95: x19..x30; 96: SP; 104..167: 64 bits inferiores de v8..v15;
//  168: FPCR; 176: FPSR; 184: SP_EL0, a pilha do programa, se a tarefa tiver um.
// Só muda de tarefa num ponto de chamada normal. x0..x18 e os vetores não
// preservados pela ABI pertencem ao chamador. Quando é o relógio a obrigar a
// troca, o chamador é irq_dispatch, e irq.s já guardou o resto na pilha.
// Quem chama tem de ter as IRQs bloqueadas.

// init_kernel_context(contexto, topo_da_pilha, função, argumento)
init_kernel_context:
    mov x4, #12
    mov x5, x0
.Lzero_context:
    stp xzr, xzr, [x5], #16
    subs x4, x4, #1
    b.ne .Lzero_context

    str x2, [x0, #0]               // x19: função inicial.
    str x3, [x0, #8]               // x20: argumento inicial.
    adr x4, .Ltask_bootstrap
    str x4, [x0, #88]              // x30: primeiro destino de RET.
    and x1, x1, #0xfffffffffffffff0
    str x1, [x0, #96]              // SP: pilha própria, alinhada a 16.
    ret

// switch_kernel_context(contexto_atual, próximo_contexto)
switch_kernel_context:
    stp x19, x20, [x0, #0]
    stp x21, x22, [x0, #16]
    stp x23, x24, [x0, #32]
    stp x25, x26, [x0, #48]
    stp x27, x28, [x0, #64]
    stp x29, x30, [x0, #80]
    mov x9, sp
    str x9, [x0, #96]
    stp d8, d9, [x0, #104]
    stp d10, d11, [x0, #120]
    stp d12, d13, [x0, #136]
    stp d14, d15, [x0, #152]
    mrs x9, fpcr
    str x9, [x0, #168]
    mrs x9, fpsr
    str x9, [x0, #176]
    mrs x9, sp_el0
    str x9, [x0, #184]

    ldr x9, [x1, #96]
    mov sp, x9
    ldp d8, d9, [x1, #104]
    ldp d10, d11, [x1, #120]
    ldp d12, d13, [x1, #136]
    ldp d14, d15, [x1, #152]
    ldr x9, [x1, #168]
    msr fpcr, x9
    ldr x9, [x1, #176]
    msr fpsr, x9
    ldr x9, [x1, #184]
    msr sp_el0, x9
    ldp x19, x20, [x1, #0]
    ldp x21, x22, [x1, #16]
    ldp x23, x24, [x1, #32]
    ldp x25, x26, [x1, #48]
    ldp x27, x28, [x1, #64]
    ldp x29, x30, [x1, #80]
    ret

.Ltask_bootstrap:
    bl task_begin                   // Quem trocou para aqui deixou o cadeado fechado.
    msr daifclr, #7                 // A troca foi feita com IRQs bloqueadas.
    mov x0, x20                     // Argumento da tarefa.
    blr x19                         // Chama a função; a política fica fora do Assembly.
    bl task_exit                    // A função acabou: a tarefa também. Não volta.
