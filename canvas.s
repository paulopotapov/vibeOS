.section .text, "ax"
.balign 4
.global blend_row
.type blend_row, %function

// blend_row(destino, pontos, quantos): pinta uma linha de pontos por cima do que lá está.
// Cada ponto é 0xAARRGGBB: com A a 255 tapa tudo, com A a zero não se nota, e no meio
// deixa ver o que está por baixo. Faz oito pontos de cada vez, com as cores separadas em
// quatro registos: azul, verde, vermelho e A.
//
//     novo = (cor * A + antigo * (255 - A)) / 255, arredondado
.macro mix color, old
    umull v20.8h, \color\().8b, v3.8b
    umlal v20.8h, \old\().8b, v7.8b
    // Dividir por 255 sem dividir: (n + (n + 128) / 256 + 128) / 256.
    urshr v21.8h, v20.8h, #8
    raddhn \old\().8b, v20.8h, v21.8h
.endm

blend_row:
    subs x2, x2, #8
    b.lo .Lblend_rest
.Lblend_eight:
    ld4 {v0.8b, v1.8b, v2.8b, v3.8b}, [x1], #32
    ld4 {v4.8b, v5.8b, v6.8b, v7.8b}, [x0]
    mvn v7.8b, v3.8b
    mix v0, v4
    mix v1, v5
    mix v2, v6
    movi v7.8b, #0
    st4 {v4.8b, v5.8b, v6.8b, v7.8b}, [x0], #32
    subs x2, x2, #8
    b.hs .Lblend_eight
.Lblend_rest:
    adds x2, x2, #8
    b.eq .Lblend_done
.Lblend_one:
    ld4 {v0.b, v1.b, v2.b, v3.b}[0], [x1], #4
    ld4 {v4.b, v5.b, v6.b, v7.b}[0], [x0]
    mvn v7.8b, v3.8b
    mix v0, v4
    mix v1, v5
    mix v2, v6
    movi v7.8b, #0
    st4 {v4.b, v5.b, v6.b, v7.b}[0], [x0], #4
    subs x2, x2, #1
    b.ne .Lblend_one
.Lblend_done:
    ret
.size blend_row, . - blend_row
