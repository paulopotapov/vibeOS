// Atalhos para pedir coisas ao vibeOS em menos linhas. Para os usar, a primeira linha do
// teu programa é .include "ajuda.s". Cada .macro é um nome para várias linhas.
//
// Onde pedem um valor podes dar um registo ou um número com # antes: usa registos do x19
// para cima, porque os outros mudam aqui dentro. Tamanhos de letra e cores são só números.

// escreve "Olá\n"                      mostra um texto no terminal
.macro escreve texto:req
        .data
.Ltexto\@: .ascii "\texto"
.Lfim\@:
        .text
        ldr x0, =.Ltexto\@
        ldr x1, =.Lfim\@ - .Ltexto\@
        mov x8, #WRITE
        svc #0
.endm

// acaba                                fecha o programa
.macro acaba
        mov x0, #0
        mov x8, #EXIT
        svc #0
.endm

// espera 16                            fica parado estes milésimos de segundo
.macro espera quanto:req
        mov x0, #\quanto
        mov x8, #SLEEP
        svc #0
.endm

// janela "Jogo", 400, 300
.macro janela titulo:req, largura:req, altura:req
        .data
.Ltexto\@: .ascii "\titulo"
.Lfim\@:
        .text
        ldr x0, =.Ltexto\@
        ldr x1, =.Lfim\@ - .Ltexto\@
        ldr x2, =\largura
        ldr x3, =\altura
        mov x8, #WINDOW_OPEN
        svc #0
.endm

// forma CIRCLE, x19, x20, #9, #0, 0xffffff      o quê, onde (x e y), largura, altura e cor
.macro forma qual:req, x:req, y:req, largura:req, altura:req, cor:req
        mov x1, \x
        mov x9, \y
        bfi x1, x9, #32, #32    // o y vai nos 32 bits de cima
        mov x2, \largura
        mov x9, \altura
        bfi x2, x9, #32, #32
        ldr x3, =\cor
        mov x0, #\qual
        mov x8, #DRAW
        svc #0
.endm

// limpa 0x10131c                       pinta a janela toda desta cor
.macro limpa cor:req
        forma FILL, #0, #0, #4096, #4096, \cor
.endm

// texto #10, #10, 24, 0xffffff, "Pontos"
.macro texto x:req, y:req, tamanho:req, cor:req, texto:req
        .data
.Ltexto\@: .ascii "\texto"
.Lfim\@:
        .text
        ldr x4, =.Ltexto\@
        ldr x5, =.Lfim\@ - .Ltexto\@
        forma TEXT, \x, \y, #0, #\tamanho, \cor
.endm

// numero #10, #10, 24, 0xffffff, x24   o que está num registo. Estraga o x30
.macro numero x:req, y:req, tamanho:req, cor:req, valor:req
        mov x0, \valor
        bl numero_em_texto
        mov x4, x0
        mov x5, x1
        forma TEXT, \x, \y, #0, #\tamanho, \cor
.endm

// mostra                               põe à vista tudo o que se desenhou
.macro mostra
        mov x8, #WINDOW_SHOW
        svc #0
.endm

// evento                               o que aconteceu na janela: x0 é o quê, ou zero se não
//                                      foi nada; x1 a tecla ou o x do rato; x2 o y do rato
.macro evento
        mov x0, #0
        mov x8, #WINDOW_EVENT
        svc #0
        and x2, x0, #0xfffffff
        ubfx x1, x0, #28, #28
        lsr x0, x0, #56
.endm

// toca 440, 100                        um apito: quantos hertz e quantos milésimos de segundo
.macro toca hertz:req, quanto:req
        .data
        .balign 4
.Lnota\@: .word WAVE_SQUARE, 20, \hertz * 1000, 0, \quanto
        .text
        ldr x0, =.Lnota\@
        mov x1, #1
        mov x8, #SOUND_TONES
        svc #0
.endm

// Recebe um número em x0. Devolve em x0 onde está escrito e em x1 quantos algarismos tem.
// Vai do fim para o princípio: o resto da divisão por 10 é sempre o último algarismo.
numero_em_texto:
        ldr x2, =.Lalgarismos + 20
        mov x3, x2
        mov x4, #10
1:      udiv x5, x0, x4
        msub x6, x5, x4, x0
        add w6, w6, #'0'
        strb w6, [x2, #-1]!
        mov x0, x5
        cbnz x0, 1b
        mov x0, x2
        sub x1, x3, x2
        ret

        .bss
.Lalgarismos: .space 20
        .text
