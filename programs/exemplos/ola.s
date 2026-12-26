// O primeiro programa em Assembly. Ctrl+R corre-o.
//
// Para pedir uma coisa ao vibeOS, o número do pedido vai em x8, o resto vai em x0, x1, x2...,
// e faz-se svc #0. A resposta vem em x0.

        .text
main:   mov x19, #1             // x19 vai contar de 1 a 5
conta:  ldr x0, =mensagem       // o que se escreve
        mov x1, #tamanho        // e quantos bytes são
        mov x8, #WRITE
        svc #0

        ldr x1, =estrelas       // tantas estrelas quanto vale x19
        mov x0, x1
        mov x1, x19
        mov x8, #WRITE
        svc #0
        ldr x0, =linha
        mov x1, #1
        mov x8, #WRITE
        svc #0

        add x19, x19, #1
        cmp x19, #5
        b.le conta              // ainda não passou dos 5: outra vez
        ret                     // acabou o programa

        .data
mensagem: .ascii "Olá, sou Assembly "
        .equ tamanho, . - mensagem
estrelas: .ascii "*****"
linha:  .ascii "\n"
