// Fogo. O rato acende-o onde quiseres, Escape fecha.
//
// São 130 mil pontos, e cada um muda a cada volta. Um a um era muito: aqui cada instrução
// com v faz as contas de 16 pontos ao mesmo tempo. O calor de cada ponto é um byte, de 0
// (frio) a 255, e cada ponto fica com a média dos que tem por baixo, um bocadinho mais frio.
.include "ajuda.s"

        .equ LARGURA, 432       // tem de ser múltiplo de 16
        .equ ALTURA, 300

onde    .req x19                // o ponto em que se vai
cor     .req x20                // onde se escreve a cor dele
falta   .req x21
acaso   .req v16                // quatro números ao acaso, que mudam a cada volta
frio    .req v17
calor   .req v0

main:   janela "Fogo", LARGURA, ALTURA
        mov x8, #RANDOM
        svc #0
        mov acaso.d[0], x0
        mov x8, #RANDOM
        svc #0
        mov acaso.d[1], x0

ciclo:  bl lenha
        bl sobe
        bl pinta
        ldr x4, =cores
        ldr x5, =LARGURA * ALTURA
        forma PIXELS, #0, #0, #LARGURA, #ALTURA, 0
        mostra
        espera 16
1:      evento
        cbz x0, ciclo           // já não há mais nada
        cmp x0, #EVENT_CLOSE
        b.eq fecha
        cmp x0, #EVENT_PRESS
        b.eq 2f
        cmp x0, #EVENT_DRAG
        b.eq 2f
        cmp x0, #EVENT_KEY
        b.ne 1b
        ldr x3, =KEY_ESCAPE
        cmp x1, x3
        b.ne 1b
fecha:  acaba
2:      bl acende
        b 1b

// Baralha os quatro números ao acaso.
baralha:
        shl v1.4s, acaso.4s, #13
        eor acaso.16b, acaso.16b, v1.16b
        ushr v1.4s, acaso.4s, #17
        eor acaso.16b, acaso.16b, v1.16b
        shl v1.4s, acaso.4s, #5
        eor acaso.16b, acaso.16b, v1.16b
        ret

// Duas linhas por baixo da janela, que não se veem, aquecem e arrefecem ao acaso.
lenha:  stp x29, x30, [sp, #-16]!
        ldr onde, =pontos + LARGURA * ALTURA
        mov falta, #LARGURA / 16
        movi v3.16b, #63
        movi v4.16b, #29
1:      bl baralha
        dup v2.16b, acaso.b[0]  // os 16 pontos mudam todos o mesmo
        and v2.16b, v2.16b, v3.16b
        ldr q0, [onde]
        uqadd calor.16b, calor.16b, v2.16b      // nunca passa de 255
        uqsub calor.16b, calor.16b, v4.16b      // nem desce de 0
        str q0, [onde, #LARGURA]
        str q0, [onde], #16
        subs falta, falta, #1
        b.ne 1b
        ldp x29, x30, [sp], #16
        ret

// Cada ponto fica com a média de quatro dos de baixo, menos um frio ao acaso.
sobe:   stp x29, x30, [sp, #-16]!
        ldr onde, =pontos
        ldr falta, =LARGURA * ALTURA / 16
        movi v5.16b, #3
1:      bl baralha
        and frio.16b, acaso.16b, v5.16b
        add x1, onde, #LARGURA
        ldur q1, [x1, #-1]      // em baixo à esquerda
        ldur q2, [x1, #1]       // em baixo à direita
        ldr q3, [x1]            // em baixo
        ldr q4, [x1, #LARGURA]  // duas linhas abaixo
        uhadd v1.16b, v1.16b, v2.16b
        urhadd v3.16b, v3.16b, v4.16b
        urhadd calor.16b, v1.16b, v3.16b
        uqsub calor.16b, calor.16b, frio.16b
        str q0, [onde], #16
        subs falta, falta, #1
        b.ne 1b
        ldp x29, x30, [sp], #16
        ret

// Passa o calor a cores: primeiro cresce o vermelho, depois o verde e só no fim o azul.
pinta:  ldr onde, =pontos
        ldr cor, =cores
        ldr falta, =LARGURA * ALTURA / 16
        movi v5.16b, #85
        movi v6.16b, #170
        movi v3.16b, #0
1:      ldr q0, [onde], #16
        uqsub v1.16b, calor.16b, v5.16b
        uqsub v4.16b, calor.16b, v6.16b
        uqadd v2.16b, calor.16b, calor.16b      // o triplo, sem passar de 255
        uqadd v2.16b, v2.16b, calor.16b
        uqadd v7.16b, v1.16b, v1.16b
        uqadd v1.16b, v7.16b, v1.16b
        uqadd v7.16b, v4.16b, v4.16b
        uqadd v0.16b, v7.16b, v4.16b
        st4 {v0.16b-v3.16b}, [cor], #64         // azul, verde, vermelho, nada, azul, verde...
        subs falta, falta, #1
        b.ne 1b
        ret

// Aquece os pontos à volta de (x1, x2), se forem da janela.
acende: cmp x1, #LARGURA - 16
        b.hs 2f
        cmp x2, #ALTURA - 8
        b.hs 2f
        mov x3, #LARGURA
        ldr x4, =pontos
        madd x4, x2, x3, x4
        add x4, x4, x1
        movi v1.16b, #255
        mov x5, #8
1:      str q1, [x4]
        add x4, x4, x3
        subs x5, x5, #1
        b.ne 1b
2:      ret

        .bss
        .balign 16
        .space 16               // o primeiro ponto também tem um à esquerda
pontos: .space LARGURA * (ALTURA + 2) + 16
        .balign 16
cores:  .space LARGURA * ALTURA * 4
