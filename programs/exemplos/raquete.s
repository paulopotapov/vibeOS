// Não deixes cair a bola. As setas mexem a raquete, Espaço começa outra vez, Escape fecha.
.include "ajuda.s"

        .equ LARGURA, 400
        .equ ALTURA, 480
        .equ RAIO, 9
        .equ RAQUETE, 80        // a largura dela
        .equ CHAO, ALTURA - 40  // onde ela está

// Nomes para os registos, para não ter de os saber de cor.
bola_x  .req x19
bola_y  .req x20
anda_x  .req x21                // quanto a bola anda de cada vez
anda_y  .req x22
raquete .req x23                // o lado esquerdo dela
mexe    .req x24                // para onde vai a raquete: -8, 0 ou 8
pontos  .req x25
recorde .req x26

// Se foi esta tecla, a raquete passa a andar tanto de cada vez.
.macro tecla qual, quanto
        ldr x3, =\qual
        cmp x1, x3
        b.ne 1f
        mov mexe, #\quanto
1:
.endm

main:   janela "Raquete", LARGURA, ALTURA
        mov recorde, #0
        mov raquete, #(LARGURA - RAQUETE) / 2
        mov mexe, #0

comeca: mov bola_x, #60
        mov bola_y, #60
        mov anda_x, #3
        mov anda_y, #4
        mov pontos, #0

ciclo:  bl teclas
        bl move
        bl desenha
        espera 16
        b ciclo

// Vê tudo o que aconteceu desde a última vez.
teclas: evento
        cbz x0, 9f              // já não há mais nada
        cmp x0, #EVENT_CLOSE
        b.eq fecha
        cmp x0, #EVENT_LIFT     // largou uma tecla: para
        csel mexe, xzr, mexe, eq
        cmp x0, #EVENT_KEY
        b.ne teclas
        tecla KEY_LEFT, -8
        tecla KEY_RIGHT, 8
        ldr x3, =KEY_ESCAPE
        cmp x1, x3
        b.eq fecha
        cmp x1, #' '
        b.eq comeca
        b teclas
9:      ret
fecha:  acaba

move:   add raquete, raquete, mexe
        cmp raquete, #0         // não sai da janela
        csel raquete, xzr, raquete, lt
        cmp raquete, #LARGURA - RAQUETE
        b.le 1f
        mov raquete, #LARGURA - RAQUETE
1:      add bola_x, bola_x, anda_x
        add bola_y, bola_y, anda_y
        cmp bola_x, #RAIO       // as paredes
        b.lt 2f
        cmp bola_x, #LARGURA - RAIO
        b.le 3f
2:      neg anda_x, anda_x
        add bola_x, bola_x, anda_x
3:      cmp bola_y, #RAIO       // o teto
        b.ge 4f
        neg anda_y, anda_y
        add bola_y, bola_y, anda_y
4:      cmp anda_y, #0          // a raquete só conta quando a bola vem a descer
        b.le 9f
        add x0, bola_y, #RAIO
        cmp x0, #CHAO
        b.lt 9f
        cmp x0, #CHAO + 14      // já passou por ela
        b.gt 9f
        cmp bola_x, raquete
        b.lt 9f
        add x0, raquete, #RAQUETE
        cmp bola_x, x0
        b.gt 9f
        add pontos, pontos, #1
        cmp pontos, recorde
        csel recorde, pontos, recorde, gt
        // Conforme o sítio onde bate, vai mais para um lado ou para o outro, e cada vez
        // mais depressa.
        sub x0, bola_x, raquete
        sub x0, x0, #RAQUETE / 2
        mov x1, #8
        sdiv anda_x, x0, x1
        tst pontos, #3
        cinc anda_y, anda_y, eq
        neg anda_y, anda_y
        toca 660, 60
9:      ret

desenha:
        stp x29, x30, [sp, #-16]!       // numero usa bl, e isso estraga o x30
        limpa 0x10131c
        forma ROUNDED, raquete, #CHAO, #RAQUETE, #12, 0x7c6cff
        forma CIRCLE, bola_x, bola_y, #RAIO, #0, 0xf5a623
        numero #16, #12, 32, 0xffffff, pontos
        numero #LARGURA - 60, #12, 32, 0x555b72, recorde
        cmp bola_y, #ALTURA + RAIO
        b.lt 1f
        texto #110, #200, 24, 0xffffff, "Espaço recomeça"
1:      mostra
        ldp x29, x30, [sp], #16
        ret
