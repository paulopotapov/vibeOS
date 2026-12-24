.section .text, "ax"
.global kernel_main
.type kernel_main, %function

// Demonstração provisória para QEMU virt. A UART será descoberta via DTB no kernel real.
kernel_main:
    ldr x1, =0x09000000            // PL011 na configuração QEMU usada nesta demonstração.
    adr x2, .Lmessage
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
