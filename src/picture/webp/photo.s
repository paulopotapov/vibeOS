// O que mais demora a fazer numa fotografia WebP, vários pontos de cada vez.
// O mesmo está em Rust, ponto a ponto, ao lado de cada chamada.

.section .text.photo_waves, "ax"
.balign 4
.global photo_waves
.type photo_waves, %function

// photo_waves(pontos, linha, ondas): transforma 16 ondas em 16 diferenças, e soma-as a um
// quadrado de 4 por 4.
//
//     x0 primeiro ponto   x1 pontos por linha   x2 ondas, de 16 bits cada
//     v0 a v3 uma linha de ondas cada um        v30 e v31 os cossenos e os senos
//
// `sqdmulh` multiplica, dobra e fica com os 16 bits de cima, por isso o seno vai a metade;
// no cosseno desfaz-se depois.
.macro turn_four
    mov v18.8b, v1.8b
    mov v19.8b, v3.8b
    add v4.4h, v0.4h, v2.4h
    sub v5.4h, v0.4h, v2.4h
    sqdmulh v16.4h, v1.4h, v30.4h
    sqdmulh v17.4h, v3.4h, v30.4h
    ssra v1.4h, v16.4h, #1
    ssra v3.4h, v17.4h, #1
    sqdmulh v18.4h, v18.4h, v31.4h
    sqdmulh v19.4h, v19.4h, v31.4h
    add v6.4h, v1.4h, v19.4h
    sub v7.4h, v18.4h, v3.4h
    add v0.4h, v4.4h, v6.4h
    add v1.4h, v5.4h, v7.4h
    sub v2.4h, v5.4h, v7.4h
    sub v3.4h, v4.4h, v6.4h
.endm
// Troca as linhas pelas colunas.
.macro flip_four
    trn1 v4.4h, v0.4h, v1.4h
    trn2 v5.4h, v0.4h, v1.4h
    trn1 v6.4h, v2.4h, v3.4h
    trn2 v7.4h, v2.4h, v3.4h
    trn1 v0.2s, v4.2s, v6.2s
    trn1 v1.2s, v5.2s, v7.2s
    trn2 v2.2s, v4.2s, v6.2s
    trn2 v3.2s, v5.2s, v7.2s
.endm

photo_waves:
    mov w4, #20091
    mov w5, #17734
    dup v30.4h, w4
    dup v31.4h, w5
    ld1 {v0.4h, v1.4h, v2.4h, v3.4h}, [x2]
    turn_four
    flip_four
    turn_four
    flip_four
    add x3, x0, x1
    add x4, x3, x1
    add x5, x4, x1
    ldr s4, [x0]
    ldr s5, [x3]
    ldr s6, [x4]
    ldr s7, [x5]
    // Arredonda as diferenças ao oitavo, soma, e corta o que passar de 0 a 255.
.irp at, 0, 1, 2, 3
    srshr v\at\().4h, v\at\().4h, #3
.endr
    uaddw v0.8h, v0.8h, v4.8b
    uaddw v1.8h, v1.8h, v5.8b
    uaddw v2.8h, v2.8h, v6.8b
    uaddw v3.8h, v3.8h, v7.8b
.irp at, 0, 1, 2, 3
    sqxtun v\at\().8b, v\at\().8h
.endr
    str s0, [x0]
    str s1, [x3]
    str s2, [x4]
    str s3, [x5]
    ret
.size photo_waves, . - photo_waves

.section .text.photo_blend, "ax"
.balign 4
.global photo_blend
.type photo_blend, %function

// photo_blend(resultado, perto, longe, quantos): três vezes a linha de perto mais uma da de
// longe, em 16 bits. `quantos` é um múltiplo de oito, e pelo menos oito.
photo_blend:
    movi v3.8b, #3
.Lblend_eight:
    ld1 {v0.8b}, [x1], #8
    ld1 {v1.8b}, [x2], #8
    umull v2.8h, v0.8b, v3.8b
    uaddw v2.8h, v2.8h, v1.8b
    st1 {v2.8h}, [x0], #16
    subs x3, x3, #8
    b.ne .Lblend_eight
    ret
.size photo_blend, . - photo_blend

.section .text.photo_row, "ax"
.balign 4
.global photo_row
.type photo_row, %function

// photo_row(pontos, luz, azul, vermelho, quantos): uma linha da imagem, de luz e cor para
// vermelho, verde e azul. As cores são o que saiu de `photo_blend`: há uma para cada dois
// pontos, e lê-se também a que está antes da primeira e a que está depois da última.
// `quantos` é um múltiplo de oito, e pelo menos oito.
//
//     v24 a v28 quanto pesa a luz e cada cor     v29 a v31 o que se tira ou põe no fim
//
// Cada peso está em 16384 avos. Nada passa de 65535, e o que ficaria abaixo de zero fica
// em zero, que é o que se quer.
.macro halves to, from
    ldur d16, [\from, #-2]
    ldr d17, [\from]
    ldur d18, [\from, #2]
    add \from, \from, #8
    mla v16.4h, v17.4h, v23.4h
    mla v18.4h, v17.4h, v23.4h
    // Um ponto fica mais perto da cor de trás, e o seguinte da de diante.
    zip1 \to\().8h, v16.8h, v18.8h
    urshr \to\().8h, \to\().8h, #4
    shl \to\().8h, \to\().8h, #8
.endm
.macro weigh to, from, weight
    umull v16.4s, \from\().4h, \weight\().4h
    umull2 v17.4s, \from\().8h, \weight\().8h
    uzp2 \to\().8h, v16.8h, v17.8h
.endm

photo_row:
    movi v23.4h, #3
    mov w5, #19077
    mov w6, #26149
    mov w7, #6419
    mov w8, #13320
    mov w9, #33050
    dup v24.8h, w5
    dup v25.8h, w6
    dup v26.8h, w7
    dup v27.8h, w8
    dup v28.8h, w9
    mov w5, #14234
    mov w6, #8708
    mov w7, #17685
    dup v29.8h, w5
    dup v30.8h, w6
    dup v31.8h, w7
    movi v7.8b, #255
.Lrow_eight:
    ldr d0, [x1], #8
    ushll v0.8h, v0.8b, #0
    shl v0.8h, v0.8h, #8
    weigh v0, v0, v24
    halves v1, x2
    halves v2, x3
    // Vermelho.
    weigh v3, v2, v25
    add v3.8h, v3.8h, v0.8h
    uqsub v3.8h, v3.8h, v29.8h
    uqshrn v6.8b, v3.8h, #6
    // Verde.
    weigh v3, v1, v26
    weigh v4, v2, v27
    add v5.8h, v0.8h, v30.8h
    uqsub v5.8h, v5.8h, v3.8h
    uqsub v5.8h, v5.8h, v4.8h
    uqshrn v5.8b, v5.8h, #6
    // Azul.
    weigh v3, v1, v28
    add v3.8h, v3.8h, v0.8h
    uqsub v3.8h, v3.8h, v31.8h
    uqshrn v4.8b, v3.8h, #6
    st4 {v4.8b, v5.8b, v6.8b, v7.8b}, [x0], #32
    subs x4, x4, #8
    b.ne .Lrow_eight
    ret
.size photo_row, . - photo_row

.section .text.photo_seam, "ax"
.balign 4
.global photo_seam
.type photo_seam, %function

// photo_seam(pontos, linha, limites, como): alisa uma junção entre dois quadrados.
//
//     x0 o primeiro ponto depois da junção       x1 pontos por linha
//     x2 três bytes: o salto máximo na junção, entre pontos ao lado, e o que já é um risco
//     x3 bit 0: a junção é ao alto   bit 1: é entre dois blocos   bit 2: só tem 8 pontos
//
//     v0 a v3 os quatro pontos antes da junção, v4 a v7 os quatro depois, cada um com os
//     16 da junção ao mesmo tempo
//     v22 onde se mexe    v23 onde há um risco    v24 quanto se mexe
.macro flip_eight
    // Troca as linhas pelas colunas em cada metade.
    trn1 v16.16b, v0.16b, v1.16b
    trn2 v17.16b, v0.16b, v1.16b
    trn1 v18.16b, v2.16b, v3.16b
    trn2 v19.16b, v2.16b, v3.16b
    trn1 v20.16b, v4.16b, v5.16b
    trn2 v21.16b, v4.16b, v5.16b
    trn1 v24.16b, v6.16b, v7.16b
    trn2 v25.16b, v6.16b, v7.16b
    trn1 v0.8h, v16.8h, v18.8h
    trn2 v2.8h, v16.8h, v18.8h
    trn1 v1.8h, v17.8h, v19.8h
    trn2 v3.8h, v17.8h, v19.8h
    trn1 v4.8h, v20.8h, v24.8h
    trn2 v6.8h, v20.8h, v24.8h
    trn1 v5.8h, v21.8h, v25.8h
    trn2 v7.8h, v21.8h, v25.8h
    trn1 v16.4s, v0.4s, v4.4s
    trn2 v20.4s, v0.4s, v4.4s
    trn1 v17.4s, v1.4s, v5.4s
    trn2 v21.4s, v1.4s, v5.4s
    trn1 v18.4s, v2.4s, v6.4s
    trn2 v24.4s, v2.4s, v6.4s
    trn1 v19.4s, v3.4s, v7.4s
    trn2 v25.4s, v3.4s, v7.4s
    mov v0.16b, v16.16b
    mov v1.16b, v17.16b
    mov v2.16b, v18.16b
    mov v3.16b, v19.16b
    mov v4.16b, v20.16b
    mov v5.16b, v21.16b
    mov v6.16b, v24.16b
    mov v7.16b, v25.16b
.endm

photo_seam:
    ld3r {v28.16b, v29.16b, v30.16b}, [x2]
    tbnz x3, #0, .Lseam_upright
    // Deitada: os vizinhos são as quatro linhas de cima e as quatro de baixo.
    sub x4, x0, x1, lsl #2
    mov x5, x4
    tbnz x3, #2, .Lseam_load_eight
.irp at, 0, 1, 2, 3, 4, 5, 6, 7
    ld1 {v\at\().16b}, [x5], x1
.endr
    b .Lseam_work
.Lseam_load_eight:
.irp at, 0, 1, 2, 3, 4, 5, 6, 7
    ld1 {v\at\().8b}, [x5], x1
.endr
    b .Lseam_work
.Lseam_upright:
    // Ao alto: cada linha traz os oito vizinhos de um ponto da junção.
    sub x4, x0, #4
    mov x5, x4
.irp at, 0, 1, 2, 3, 4, 5, 6, 7
    ld1 {v\at\().8b}, [x5], x1
.endr
    tbnz x3, #2, .Lseam_turn
.irp at, 0, 1, 2, 3, 4, 5, 6, 7
    ld1 {v\at\().d}[1], [x5], x1
.endr
.Lseam_turn:
    flip_eight

.Lseam_work:
    // Os saltos entre pontos ao lado: se algum for grande, é da fotografia e fica como está.
    uabd v16.16b, v0.16b, v1.16b
    uabd v17.16b, v1.16b, v2.16b
    uabd v18.16b, v2.16b, v3.16b
    uabd v19.16b, v7.16b, v6.16b
    uabd v20.16b, v6.16b, v5.16b
    uabd v21.16b, v5.16b, v4.16b
    umax v23.16b, v18.16b, v21.16b
    umax v16.16b, v16.16b, v17.16b
    umax v19.16b, v19.16b, v20.16b
    umax v16.16b, v16.16b, v19.16b
    umax v16.16b, v16.16b, v23.16b
    cmhs v22.16b, v29.16b, v16.16b
    cmhi v23.16b, v23.16b, v30.16b
    // E o da junção: duas vezes o do meio e metade do de fora.
    uabd v24.16b, v3.16b, v4.16b
    uabd v25.16b, v2.16b, v5.16b
    uqadd v24.16b, v24.16b, v24.16b
    ushr v25.16b, v25.16b, #1
    uqadd v24.16b, v24.16b, v25.16b
    cmhs v24.16b, v28.16b, v24.16b
    and v22.16b, v22.16b, v24.16b
    // Daqui para a frente os pontos vão de -128 a 127.
    movi v31.16b, #128
.irp at, 1, 2, 3, 4, 5, 6
    eor v\at\().16b, v\at\().16b, v31.16b
.endr
    sqsub v24.16b, v2.16b, v5.16b
    sqsub v25.16b, v4.16b, v3.16b
    tbnz x3, #1, .Lseam_outer

    // Dentro de um bloco. Só conta com os de fora onde há um risco.
    and v24.16b, v24.16b, v23.16b
    sqadd v24.16b, v24.16b, v25.16b
    sqadd v24.16b, v24.16b, v25.16b
    sqadd v24.16b, v24.16b, v25.16b
    and v24.16b, v24.16b, v22.16b
    movi v26.16b, #4
    movi v27.16b, #3
    sqadd v26.16b, v24.16b, v26.16b
    sqadd v27.16b, v24.16b, v27.16b
    sshr v26.16b, v26.16b, #3
    sshr v27.16b, v27.16b, #3
    sqsub v4.16b, v4.16b, v26.16b
    sqadd v3.16b, v3.16b, v27.16b
    // Onde não há risco, os seguintes mexem metade.
    srshr v26.16b, v26.16b, #1
    bic v26.16b, v26.16b, v23.16b
    sqsub v5.16b, v5.16b, v26.16b
    sqadd v2.16b, v2.16b, v26.16b
    b .Lseam_store

.Lseam_outer:
    // Entre blocos. Onde há um risco mexem só os dois da junção.
    sqadd v24.16b, v24.16b, v25.16b
    sqadd v24.16b, v24.16b, v25.16b
    sqadd v24.16b, v24.16b, v25.16b
    and v24.16b, v24.16b, v22.16b
    and v25.16b, v24.16b, v23.16b
    bic v24.16b, v24.16b, v23.16b
    movi v26.16b, #4
    movi v27.16b, #3
    sqadd v26.16b, v25.16b, v26.16b
    sqadd v27.16b, v25.16b, v27.16b
    sshr v26.16b, v26.16b, #3
    sshr v27.16b, v27.16b, #3
    sqsub v4.16b, v4.16b, v26.16b
    sqadd v3.16b, v3.16b, v27.16b
    // Nos outros sítios mexem três de cada lado, cada vez menos: 27, 18 e 9 em 128 avos.
.macro share weight, before, after
    movi v25.16b, #\weight
    movi v26.8h, #63
    movi v27.8h, #63
    smlal v26.8h, v24.8b, v25.8b
    smlal2 v27.8h, v24.16b, v25.16b
    shrn v26.8b, v26.8h, #7
    shrn2 v26.16b, v27.8h, #7
    sqadd \before\().16b, \before\().16b, v26.16b
    sqsub \after\().16b, \after\().16b, v26.16b
.endm
    share 27, v3, v4
    share 18, v2, v5
    share 9, v1, v6

.Lseam_store:
.irp at, 1, 2, 3, 4, 5, 6
    eor v\at\().16b, v\at\().16b, v31.16b
.endr
    tbnz x3, #0, .Lseam_store_upright
    add x4, x4, x1
    tbnz x3, #2, .Lseam_store_eight
.irp at, 1, 2, 3, 4, 5, 6
    st1 {v\at\().16b}, [x4], x1
.endr
    ret
.Lseam_store_eight:
.irp at, 1, 2, 3, 4, 5, 6
    st1 {v\at\().8b}, [x4], x1
.endr
    ret
.Lseam_store_upright:
    flip_eight
.irp at, 0, 1, 2, 3, 4, 5, 6, 7
    st1 {v\at\().8b}, [x4], x1
.endr
    tbnz x3, #2, .Lseam_done
.irp at, 0, 1, 2, 3, 4, 5, 6, 7
    st1 {v\at\().d}[1], [x4], x1
.endr
.Lseam_done:
    ret
.size photo_seam, . - photo_seam
