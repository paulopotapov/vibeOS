.section .text, "ax"
.global kernel_main
.type kernel_main, %function

// Demonstração provisória para QEMU virt. A UART será descoberta via DTB no kernel real.
kernel_main:
    stp x19, x30, [sp, #-16]!
    adr x2, .Lmessage
    bl .Lprint_string

    mov x19, #0x5a               // Registo de controlo: a exceção tem de o preservar.
    svc #0                        // Entra em VBAR_EL1 + 0x200.
    cmp x0, #42                   // Valor devolvido pelo tratamento da exceção.
    b.ne .Lfailed
    cmp x19, #0x5a
    b.ne .Lfailed
    adr x2, .Lsuccess
    bl .Lprint_string

    // O Assembly só troca o contexto; esta ordem de execução é a demonstração.
    adr x0, .Ltask_a_context
    adr x1, .Ltask_a_stack_top
    adr x2, .Ltask_a
    mov x3, #0
    bl init_kernel_context
    adr x0, .Ltask_b_context
    adr x1, .Ltask_b_stack_top
    adr x2, .Ltask_b
    mov x3, #0
    bl init_kernel_context

    adr x0, .Lmain_context
    adr x1, .Ltask_a_context
    bl switch_kernel_context
    cmp x19, #0x5a
    b.ne .Lswitch_failed
    adr x2, .Lswitch_success
    bl .Lprint_string
    b .Lreturn

.Lfailed:
    adr x2, .Lfailure
    bl .Lprint_string
    b .Lreturn
.Lswitch_failed:
    adr x2, .Lswitch_failure
    bl .Lprint_string
.Lreturn:
    ldp x19, x30, [sp], #16
    ret

.Ltask_a:
    mov x19, #0xa5
    mov x9, #0x33
    fmov d8, x9
    adr x2, .La1
    bl .Lprint_string
    adr x0, .Ltask_a_context
    adr x1, .Ltask_b_context
    bl switch_kernel_context
    cmp x19, #0xa5
    b.ne .Ltask_failed
    fmov x9, d8
    cmp x9, #0x33
    b.ne .Ltask_failed
    adr x2, .La2
    bl .Lprint_string
    adr x0, .Ltask_a_context
    adr x1, .Ltask_b_context
    bl switch_kernel_context
    b .Ltask_failed

.Ltask_b:
    mov x19, #0xb6
    mov x9, #0x44
    fmov d8, x9
    adr x2, .Lb1
    bl .Lprint_string
    adr x0, .Ltask_b_context
    adr x1, .Ltask_a_context
    bl switch_kernel_context
    cmp x19, #0xb6
    b.ne .Ltask_failed
    fmov x9, d8
    cmp x9, #0x44
    b.ne .Ltask_failed
    adr x2, .Lb2
    bl .Lprint_string
    adr x0, .Ltask_b_context
    adr x1, .Lmain_context
    bl switch_kernel_context
    b .Ltask_failed

.Ltask_failed:
    adr x2, .Lswitch_failure
    bl .Lprint_string
.Ltask_halt:
    wfe
    b .Ltask_halt

.global exception_dispatch
.type exception_dispatch, %function
exception_dispatch:
    lsr x3, x0, #26              // ESR_EL1.EC
    cmp x3, #0x15                // SVC de AArch64.
    b.ne .Lunknown_svc
    and x3, x0, #0xffff          // ESR_EL1.ISS contém o número de SVC.
    cbnz x3, .Lunknown_svc
    mov x0, #42
    ret
.Lunknown_svc:
    b .Lunknown_svc

.global crash_dispatch
.type crash_dispatch, %function
.global program_exception
program_exception:                 // Aqui não há programas.
crash_dispatch:
    adr x2, .Lcrash
    bl .Lprint_string
.Lcrash_halt:
    wfe
    b .Lcrash_halt

.Lprint_string:
    ldr x1, =0x09000000            // PL011 na configuração QEMU usada nesta demonstração.
.Lnext:
    ldrb w3, [x2], #1
    cbz w3, .Ldone
.Lwait_uart:
    ldr w4, [x1, #0x18]           // UARTFR
    tbnz w4, #5, .Lwait_uart      // Esperar enquanto TXFF estiver definido.
    str w3, [x1]                  // UARTDR
    b .Lnext
.Ldone:
    ret

// A demonstração antiga deixa IRQs bloqueadas; o vetor precisa deste símbolo.
.global irq_dispatch
irq_dispatch:
    ret

// As tarefas da demonstração nunca acabam, mas a troca precisa deste símbolo.
.global task_begin
task_begin:
    ret
.global task_exit
task_exit:
    b .Ltask_failed

.section .rodata, "a"
.Lmessage:
    .asciz "vibeOS\r\n"
.Lsuccess:
    .asciz "SVC OK\r\n"
.Lcrash:
    .asciz "CRASH\r\n"
.Lfailure:
    .asciz "SVC FALHOU\r\n"
.La1:
    .asciz "A1\r\n"
.Lb1:
    .asciz "B1\r\n"
.La2:
    .asciz "A2\r\n"
.Lb2:
    .asciz "B2\r\n"
.Lswitch_success:
    .asciz "SWITCH OK\r\n"
.Lswitch_failure:
    .asciz "SWITCH FALHOU\r\n"

.section .bss, "aw", %nobits
.balign 16
.Lmain_context:
    .skip 192
.Ltask_a_context:
    .skip 192
.Ltask_b_context:
    .skip 192
.balign 16
.Ltask_a_stack:
    .skip 4096
.Ltask_a_stack_top:
.Ltask_b_stack:
    .skip 4096
.Ltask_b_stack_top:
