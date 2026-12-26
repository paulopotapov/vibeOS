// Tudo o que não é instrução.
        .equ TAM, 4*(3+1)
        .set DOIS, TAM >> 3
outro = . + 8
.section .text
_start: main: nop
        ldr x1, =0x123456789abcdef0
        ldr x2, =0x123456789abcdef0; ldr w3, =0x12345678
        ldr x4, =fim - mensagem
        adr x5, 1f
1:      b 1b
        b 1f
        cbz x0, 1f
        .balign 16
1:      mov x0, #TAM + DOIS * 'a' - '\n'
        .ltorg
        ldr x9, =DOIS
        nop /* um
   comentário */
        add x0, x0, #(TAM | 1) << 2
        # outro
        .byte '"', '/', 0xff, -1, '\''
        .align 2
        nop
        .data
mensagem: .asciz "Olá \"tu\"\n\t\x41\101 // não é comentário"
fim:    .ascii "a", "b"
        .hword 1, 0xffff, -2
        .balign 8
        .quad TAM, fim - mensagem, . - fim, 1 << 40
        .word ~0, 7 % 4, 10 / 3, 6 ^ 3
        .double 1.5, -2.25e-3, 3
        .float 0.1
        .space 5, 7
