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
    b .Lreturn

.Lfailed:
    adr x2, .Lfailure
    bl .Lprint_string
.Lreturn:
    ldp x19, x30, [sp], #16
    ret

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

.section .rodata, "a"
.Lmessage:
    .asciz "vibeOS\r\n"
.Lsuccess:
    .asciz "SVC OK\r\n"
.Lfailure:
    .asciz "SVC FALHOU\r\n"
