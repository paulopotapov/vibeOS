.section .text.veil, "ax"
.balign 4

// As contas do que se faz a uma folha já pintada, uma linha de cada vez. Cada ponto são quatro
// bytes: azul, verde, vermelho e quanto tapa. Vai-se de quatro em quatro ou de oito em oito, e o
// que sobrar faz-se um a um com as mesmas contas.

.global halve_row
.type halve_row, %function
// halve_row(saída, de cima, de baixo, quantos): cada ponto que sai é a média de dois de cada linha.
//     x0 saída    x1 de cima    x2 de baixo    x3 quantos saem
halve_row:
    subs x3, x3, #4
    b.lo .Lhalve_rest
.Lhalve_four:
    ldp q0, q1, [x1], #32
    ldp q2, q3, [x2], #32
    uzp1 v4.4s, v0.4s, v1.4s            // os pares e os ímpares
    uzp2 v5.4s, v0.4s, v1.4s
    uzp1 v6.4s, v2.4s, v3.4s
    uzp2 v7.4s, v2.4s, v3.4s
    uaddl v0.8h, v4.8b, v5.8b
    uaddl2 v1.8h, v4.16b, v5.16b
    uaddw v0.8h, v0.8h, v6.8b
    uaddw2 v1.8h, v1.8h, v6.16b
    uaddw v0.8h, v0.8h, v7.8b
    uaddw2 v1.8h, v1.8h, v7.16b
    rshrn v0.8b, v0.8h, #2
    rshrn2 v0.16b, v1.8h, #2
    str q0, [x0], #16
    subs x3, x3, #4
    b.hs .Lhalve_four
.Lhalve_rest:
    adds x3, x3, #4
    b.eq .Lhalve_end
.Lhalve_one:
    ldr d0, [x1], #8
    ldr d1, [x2], #8
    uaddl v2.8h, v0.8b, v1.8b           // os dois da esquerda e os dois da direita
    ext v3.16b, v2.16b, v2.16b, #8
    add v2.4h, v2.4h, v3.4h
    rshrn v2.8b, v2.8h, #2
    str s2, [x0], #4
    subs x3, x3, #1
    b.ne .Lhalve_one
.Lhalve_end:
    ret
.size halve_row, . - halve_row

.global gather_row
.type gather_row, %function
// gather_row(soma, linha, quantos, peso): soma a cada cor a da linha vezes o peso.
//     x0 soma, quatro números de 32 bits por ponto    x1 linha    x2 quantos    w3 peso
gather_row:
    dup v3.8h, w3
    subs x2, x2, #4
    b.lo .Lgather_rest
.Lgather_four:
    ldr q0, [x1], #16
    ldp q4, q5, [x0]
    ldp q6, q7, [x0, #32]
    ushll v1.8h, v0.8b, #0
    ushll2 v2.8h, v0.16b, #0
    umlal v4.4s, v1.4h, v3.4h
    umlal2 v5.4s, v1.8h, v3.8h
    umlal v6.4s, v2.4h, v3.4h
    umlal2 v7.4s, v2.8h, v3.8h
    stp q4, q5, [x0], #32
    stp q6, q7, [x0], #32
    subs x2, x2, #4
    b.hs .Lgather_four
.Lgather_rest:
    adds x2, x2, #4
    b.eq .Lgather_end
.Lgather_one:
    ldr s0, [x1], #4
    ldr q4, [x0]
    ushll v1.8h, v0.8b, #0
    umlal v4.4s, v1.4h, v3.4h
    str q4, [x0], #16
    subs x2, x2, #1
    b.ne .Lgather_one
.Lgather_end:
    ret
.size gather_row, . - gather_row

.global settle_row
.type settle_row, %function
// settle_row(saída, soma, quantos): passa as somas a cores. Os pesos juntos fazem 2^15.
//     x0 saída    x1 soma    x2 quantos
settle_row:
    subs x2, x2, #4
    b.lo .Lsettle_rest
.Lsettle_four:
    ldp q0, q1, [x1], #32
    ldp q2, q3, [x1], #32
    uqrshrn v0.4h, v0.4s, #15
    uqrshrn2 v0.8h, v1.4s, #15
    uqrshrn v2.4h, v2.4s, #15
    uqrshrn2 v2.8h, v3.4s, #15
    uqxtn v0.8b, v0.8h
    uqxtn2 v0.16b, v2.8h
    str q0, [x0], #16
    subs x2, x2, #4
    b.hs .Lsettle_four
.Lsettle_rest:
    adds x2, x2, #4
    b.eq .Lsettle_end
.Lsettle_one:
    ldr q0, [x1], #16
    uqrshrn v0.4h, v0.4s, #15
    uqxtn v0.8b, v0.8h
    str s0, [x0], #4
    subs x2, x2, #1
    b.ne .Lsettle_one
.Lsettle_end:
    ret
.size settle_row, . - settle_row

.global join_rows
.type join_rows, %function
// join_rows(linha, de cima, de baixo, quantos, peso de cima, peso de baixo): a soma das duas, cada
// uma com o seu peso, em 16 bits por cor. Os pesos juntos não passam de 64.
//     x0 linha    x1 de cima    x2 de baixo    x3 quantos    w4, w5 pesos
join_rows:
    dup v6.16b, w4
    dup v7.16b, w5
    subs x3, x3, #4
    b.lo .Ljoin_rest
.Ljoin_four:
    ldr q0, [x1], #16
    ldr q1, [x2], #16
    umull v2.8h, v0.8b, v6.8b
    umull2 v3.8h, v0.16b, v6.16b
    umlal v2.8h, v1.8b, v7.8b
    umlal2 v3.8h, v1.16b, v7.16b
    stp q2, q3, [x0], #32
    subs x3, x3, #4
    b.hs .Ljoin_four
.Ljoin_rest:
    adds x3, x3, #4
    b.eq .Ljoin_end
.Ljoin_one:
    ldr s0, [x1], #4
    ldr s1, [x2], #4
    umull v2.8h, v0.8b, v6.8b
    umlal v2.8h, v1.8b, v7.8b
    str d2, [x0], #8
    subs x3, x3, #1
    b.ne .Ljoin_one
.Ljoin_end:
    ret
.size join_rows, . - join_rows

.global spread_row
.type spread_row, %function
// spread_row(saída, linha, sítios, quantos, tudo): cada ponto fica entre dois da linha.
//     x0 saída    x1 linha, de join_rows    x2 sítios: o primeiro ponto nos 16 bits de cima, e em
//     baixo o peso do seguinte    x3 quantos    w4 quanto fazem os dois pesos, que é potência de 2
spread_row:
    cbz x3, .Lspread_end
    clz w9, w4
    mov w10, #31
    sub w9, w9, w10
    lsl w9, w9, #1                      // menos o dobro: divide-se pelos pesos das duas direções
    dup v3.4s, w9
.Lspread_one:
    ldr w5, [x2], #4
    lsr w6, w5, #16
    and w7, w5, #0xffff
    sub w8, w4, w7
    add x6, x1, x6, lsl #3
    ldr q0, [x6]                        // o ponto e o seguinte
    dup v1.4h, w8
    dup v2.8h, w7
    umull v4.4s, v0.4h, v1.4h
    umlal2 v4.4s, v0.8h, v2.8h
    urshl v4.4s, v4.4s, v3.4s
    xtn v4.4h, v4.4s
    xtn v4.8b, v4.8h
    str s4, [x0], #4
    subs x3, x3, #1
    b.ne .Lspread_one
.Lspread_end:
    ret
.size spread_row, . - spread_row

// Uma das cores que saem, de quatro pontos: a conta toda, sem sair de 0 até quanto tapa.
.macro dye_four to, red, green, blue, alpha, row
    fmul \to\().4s, \red\().4s, \row\().s[0]
    fmla \to\().4s, \green\().4s, \row\().s[1]
    fmla \to\().4s, \blue\().4s, \row\().s[2]
    fmla \to\().4s, \alpha\().4s, \row\().s[3]
    fmax \to\().4s, \to\().4s, v7.4s
    fmin \to\().4s, \to\().4s, \alpha\().4s
    fcvtau \to\().4s, \to\().4s
.endm

.global dye_row
.type dye_row, %function
// dye_row(pontos, quantos, contas): muda as cores. Só faz grupos de oito.
//     x0 pontos    x1 quantos    x2 doze números: para o vermelho, o verde e o azul que saem, quanto
//     vem do vermelho, do verde, do azul e do que tapa
dye_row:
    ldp q4, q5, [x2]
    ldr q6, [x2, #32]
    movi v7.4s, #0
    subs x1, x1, #8
    b.lo .Ldye_end
.Ldye_eight:
    ld4 {v0.8b, v1.8b, v2.8b, v3.8b}, [x0]
    ushll v0.8h, v0.8b, #0
    ushll v1.8h, v1.8b, #0
    ushll v2.8h, v2.8b, #0
    ushll v20.8h, v3.8b, #0
    ushll v16.4s, v0.4h, #0             // os quatro primeiros
    ushll v17.4s, v1.4h, #0
    ushll v18.4s, v2.4h, #0
    ushll v19.4s, v20.4h, #0
    ushll2 v24.4s, v0.8h, #0            // e os outros
    ushll2 v25.4s, v1.8h, #0
    ushll2 v26.4s, v2.8h, #0
    ushll2 v27.4s, v20.8h, #0
    ucvtf v16.4s, v16.4s
    ucvtf v17.4s, v17.4s
    ucvtf v18.4s, v18.4s
    ucvtf v19.4s, v19.4s
    ucvtf v24.4s, v24.4s
    ucvtf v25.4s, v25.4s
    ucvtf v26.4s, v26.4s
    ucvtf v27.4s, v27.4s
    dye_four v21, v18, v17, v16, v19, v4
    dye_four v22, v18, v17, v16, v19, v5
    dye_four v23, v18, v17, v16, v19, v6
    dye_four v28, v26, v25, v24, v27, v4
    dye_four v29, v26, v25, v24, v27, v5
    dye_four v30, v26, v25, v24, v27, v6
    xtn v2.4h, v21.4s
    xtn2 v2.8h, v28.4s
    xtn v1.4h, v22.4s
    xtn2 v1.8h, v29.4s
    xtn v0.4h, v23.4s
    xtn2 v0.8h, v30.4s
    xtn v2.8b, v2.8h
    xtn v1.8b, v1.8h
    xtn v0.8b, v0.8h
    st4 {v0.8b, v1.8b, v2.8b, v3.8b}, [x0], #32
    subs x1, x1, #8
    b.hs .Ldye_eight
.Ldye_end:
    ret
.size dye_row, . - dye_row

// a * b / 255, arredondado: junta-se metade, e depois a parte alta outra vez.
.macro veil_part to, a, b
    umull v16.8h, \a\().8b, \b\().8b
    urshr v17.8h, v16.8h, #8
    raddhn \to\().8b, v16.8h, v17.8h
.endm

// A mesma divisão, da soma de dois com o seu peso.
.macro veil_mix to, a, share, b, rest
    umull v16.8h, \a\().8b, \share\().8b
    umlal v16.8h, \b\().8b, \rest\().8b
    urshr v17.8h, v16.8h, #8
    raddhn \to\().8b, v16.8h, v17.8h
.endm

.global thin_row
.type thin_row, %function
// thin_row(pontos, máscara, quantos): deixa de cada ponto, com tudo o que tem, a parte que a máscara
// diz.
//     x0 pontos    x1 máscara    x2 quantos
thin_row:
    subs x2, x2, #8
    b.lo .Lthin_rest
.Lthin_eight:
    ld4 {v0.8b, v1.8b, v2.8b, v3.8b}, [x0]
    ldr d4, [x1], #8
    veil_part v0, v0, v4
    veil_part v1, v1, v4
    veil_part v2, v2, v4
    veil_part v3, v3, v4
    st4 {v0.8b, v1.8b, v2.8b, v3.8b}, [x0], #32
    subs x2, x2, #8
    b.hs .Lthin_eight
.Lthin_rest:
    adds x2, x2, #8
    b.eq .Lthin_end
.Lthin_one:
    ldr s0, [x0]
    ld1r {v4.8b}, [x1], #1
    veil_part v0, v0, v4
    str s0, [x0], #4
    subs x2, x2, #1
    b.ne .Lthin_one
.Lthin_end:
    ret
.size thin_row, . - thin_row

.global mix_row
.type mix_row, %function
// mix_row(novos, antigos, máscara, quantos): onde a máscara é 255 ficam os novos, onde é 0 os
// antigos, e pelo meio uma mistura.
//     x0 novos    x1 antigos    x2 máscara    x3 quantos
mix_row:
    subs x3, x3, #8
    b.lo .Lmix_rest
.Lmix_eight:
    ld4 {v0.8b, v1.8b, v2.8b, v3.8b}, [x0]
    ld4 {v20.8b, v21.8b, v22.8b, v23.8b}, [x1], #32
    ldr d4, [x2], #8
    mvn v5.8b, v4.8b
    veil_mix v0, v0, v4, v20, v5
    veil_mix v1, v1, v4, v21, v5
    veil_mix v2, v2, v4, v22, v5
    veil_mix v3, v3, v4, v23, v5
    st4 {v0.8b, v1.8b, v2.8b, v3.8b}, [x0], #32
    subs x3, x3, #8
    b.hs .Lmix_eight
.Lmix_rest:
    adds x3, x3, #8
    b.eq .Lmix_end
.Lmix_one:
    ldr s0, [x0]
    ldr s20, [x1], #4
    ld1r {v4.8b}, [x2], #1
    mvn v5.8b, v4.8b
    veil_mix v0, v0, v4, v20, v5
    str s0, [x0], #4
    subs x3, x3, #1
    b.ne .Lmix_one
.Lmix_end:
    ret
.size mix_row, . - mix_row
