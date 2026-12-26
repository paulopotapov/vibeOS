// Uma bola aos saltos numa janela. Ctrl+R corre, um clique põe a bola ali, Escape fecha.
//
// x19 e x20 são o sítio da bola, x21 e x22 quanto ela anda de cada vez. As funções podem
// estragar os registos até ao x18; do x19 para a frente ficam sempre como estavam.

        .equ LARGURA, 480
        .equ ALTURA, 320
        .equ RAIO, 24
        .equ FUNDO, 0x10131c
        .equ BOLA, 0xf5a623

        .text
main:   ldr x0, =titulo
        mov x1, #tamanho
        mov x2, #LARGURA
        mov x3, #ALTURA
        mov x8, #WINDOW_OPEN
        svc #0
        tbnz x0, #63, fim       // um número negativo é um erro

        mov x19, #100
        mov x20, #60
        mov x21, #4
        mov x22, #3

volta:  // Primeiro para o lado, depois para cima ou para baixo.
        mov x0, x19
        mov x1, x21
        mov x2, #LARGURA - RAIO
        bl anda
        mov x19, x0
        mov x21, x1
        mov x0, x20
        mov x1, x22
        mov x2, #ALTURA - RAIO
        bl anda
        mov x20, x0
        mov x22, x1

        // Tapa tudo com o fundo e desenha a bola por cima. Dois números de 32 bits vão no
        // mesmo registo: o x em baixo e o y em cima.
        mov x0, #FILL
        mov x1, #0
        mov x2, #LARGURA
        movk x2, #ALTURA, lsl #32
        ldr x3, =FUNDO
        mov x8, #DRAW
        svc #0
        mov x0, #CIRCLE
        orr x1, x19, x20, lsl #32
        mov x2, #RAIO
        ldr x3, =BOLA
        mov x8, #DRAW
        svc #0
        mov x8, #WINDOW_SHOW
        svc #0

        // Espera 16 milésimos de segundo, ou menos se acontecer alguma coisa.
        mov x0, #16
        mov x8, #WINDOW_EVENT
        svc #0
        lsr x1, x0, #56         // o que foi
        ubfx x2, x0, #28, #28   // a: a tecla, ou o x do rato
        and x3, x0, #0xfffffff  // b: o y do rato
        cmp x1, #EVENT_CLOSE
        b.eq fim
        cmp x1, #EVENT_PRESS
        b.eq clique
        cmp x1, #EVENT_KEY
        b.ne volta
        ldr x4, =KEY_ESCAPE
        cmp x2, x4
        b.ne volta
fim:    mov x0, #0              // um bl estraga o x30, por isso aqui não servia um ret
        mov x8, #EXIT
        svc #0

clique: mov x19, x2
        mov x20, x3
        b volta

// Recebe um sítio em x0, a velocidade em x1 e até onde se pode ir em x2. Devolve o sítio
// seguinte em x0 e a velocidade em x1, já virada para dentro se bateu numa parede.
anda:   add x0, x0, x1
        cmp x0, #RAIO
        b.lt 1f
        cmp x0, x2
        b.gt 2f
        ret
1:      cmp x1, #0
        cneg x1, x1, lt         // se ia para trás, passa a ir para a frente
        ret
2:      cmp x1, #0
        cneg x1, x1, gt
        ret

        .data
titulo: .ascii "Bola"
        .equ tamanho, . - titulo
