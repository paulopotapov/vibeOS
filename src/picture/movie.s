// O que mais demora a gravar o ecrã num GIF. O mesmo está em Rust, ponto a ponto, em `movie.rs`.

// O número de uma cor numa tabela de 65536: 5 bits de vermelho, 6 de verde e 5 de azul.
.macro short_color to, from, one, two
    ubfx \one, \from, #19, #5
    ubfx \two, \from, #10, #6
    ubfx \to, \from, #3, #5
    orr \to, \to, \two, lsl #5
    orr \to, \to, \one, lsl #11
.endm

.section .text.movie_edges, "ax"
.balign 4
.global movie_edges
.type movie_edges, %function

// movie_edges(linha, a mesma de há pouco, pontos): o primeiro ponto que mudou, e nos 32 bits de
// cima quantos há até ao último, contando com ele. Se não mudou nada são os dois iguais.
movie_edges:
    mov x3, #0
1:  add x4, x3, #4
    cmp x4, x2
    b.hi 2f
    add x5, x0, x3, lsl #2
    add x6, x1, x3, lsl #2
    ldr q0, [x5]
    ldr q1, [x6]
    cmeq v0.4s, v0.4s, v1.4s
    uminv s0, v0.4s
    fmov w5, s0
    cbz w5, 2f
    mov x3, x4
    b 1b
2:  cmp x3, x2
    b.hs 6f
    ldr w5, [x0, x3, lsl #2]
    ldr w6, [x1, x3, lsl #2]
    cmp w5, w6
    b.ne 3f
    add x3, x3, #1
    b 2b
    // Do fim para trás. O ponto x3 mudou, por isso para-se nele ou antes.
3:  sub x7, x2, #1
4:  ldr w5, [x0, x7, lsl #2]
    ldr w6, [x1, x7, lsl #2]
    cmp w5, w6
    b.ne 5f
    sub x7, x7, #1
    b 4b
5:  add x7, x7, #1
    orr x0, x3, x7, lsl #32
    ret
6:  orr x0, x2, x2, lsl #32
    ret

.section .text.movie_count, "ax"
.balign 4
.global movie_count
.type movie_count, %function

// movie_count(linha, a de há pouco, pontos, tabela): conta as cores dos pontos que mudaram. Cada
// casa da tabela tem quantos são e a última cor certa que lá calhou.
movie_count:
    cbz x2, 5f
1:  mov x11, #4
    cmp x2, x11
    csel x11, x2, x11, lo
    b.lo 2f
    ldr q0, [x0]
    ldr q1, [x1]
    cmeq v0.4s, v0.4s, v1.4s
    uminv s0, v0.4s
    fmov w4, s0
    cbz w4, 2f
    add x0, x0, #16
    add x1, x1, #16
    b 4f
2:  mov x12, x11
3:  ldr w4, [x0], #4
    ldr w5, [x1], #4
    cmp w4, w5
    b.eq 6f
    short_color w8, w4, w6, w7
    add x9, x3, x8, lsl #3
    ldr w10, [x9]
    add w10, w10, #1
    stp w10, w4, [x9]
6:  subs x12, x12, #1
    b.ne 3b
4:  subs x2, x2, x11
    b.ne 1b
5:  ret

.section .text.movie_name, "ax"
.balign 4
.global movie_name
.type movie_name, %function

// movie_name(saída, linha, a de há pouco, pontos, contas): dá a cada ponto o número de uma das
// 255 cores escolhidas, ou o que diz "fica como estava" se não mudou. As contas são
//
//     0  a tabela, com 255 onde ainda não se sabe       8  as cores, 0x00RRGGBB
//     16 as mesmas, primeiro os vermelhos, depois os verdes e os azuis, 256 de cada
//     24 o que somar a oito pontos seguidos             32 quantas cores, e o número de "fica"
//
// Uma cor que esteja entre as escolhidas fica como é. As outras vão um bocadinho mais claras ou
// mais escuras, à vez, para as passagens de cor não ficarem às riscas.
movie_name:
    cbz x3, 5f
    mov x15, x30
    ldp x16, x17, [x4]
    ldr x13, [x4, #16]
    add x14, x4, #24
    ldp w10, w11, [x4, #32]
    mov x12, #0
1:  ldr w5, [x1, x12, lsl #2]
    ldr w6, [x2, x12, lsl #2]
    mov w7, w11
    cmp w5, w6
    b.eq 4f
    short_color w8, w5, w6, w9
    ldrb w7, [x16, x8]
    cmp w7, #255
    b.ne 2f
    bl nearest
2:  ldr w9, [x17, x7, lsl #2]
    cmp w9, w5
    b.eq 4f
    and x9, x12, #7
    ldrsb w9, [x14, x9]
    fmov s0, w5
    uxtl v0.8h, v0.8b
    dup v1.8h, w9
    add v0.8h, v0.8h, v1.8h
    sqxtun v0.8b, v0.8h
    fmov w5, s0
    short_color w8, w5, w6, w9
    ldrb w7, [x16, x8]
    cmp w7, #255
    b.ne 4f
    bl nearest
4:  strb w7, [x0, x12]
    add x12, x12, #1
    cmp x12, x3
    b.ne 1b
    mov x30, x15
5:  ret

// A cor mais parecida com a do número w8, que fica em w7 e na tabela. Oito de cada vez: a soma
// dos quadrados das diferenças, com os verdes a contar a dobrar, que é onde se nota mais.
nearest:
    ubfx w6, w8, #11, #5
    lsl w7, w6, #3
    orr w7, w7, w6, lsr #2
    dup v16.8b, w7
    ubfx w6, w8, #5, #6
    lsl w7, w6, #2
    orr w7, w7, w6, lsr #4
    dup v17.8b, w7
    and w6, w8, #31
    lsl w7, w6, #3
    orr w7, w7, w6, lsr #2
    dup v18.8b, w7
    movi v19.16b, #255
    movi v21.16b, #0
    adr x6, first_eight
    ldr q20, [x6]
    movi v22.8h, #8
    add x9, x13, #256
    mov w6, #0
1:  ldr d0, [x13, x6]
    ldr d1, [x9, x6]
    add x7, x9, #256
    ldr d2, [x7, x6]
    uabd v0.8b, v0.8b, v16.8b
    uabd v1.8b, v1.8b, v17.8b
    uabd v2.8b, v2.8b, v18.8b
    ushr v0.8b, v0.8b, #1
    ushr v1.8b, v1.8b, #1
    ushr v2.8b, v2.8b, #1
    umull v3.8h, v0.8b, v0.8b
    umlal v3.8h, v1.8b, v1.8b
    umlal v3.8h, v1.8b, v1.8b
    umlal v3.8h, v2.8b, v2.8b
    cmhi v5.8h, v19.8h, v3.8h
    bit v19.16b, v3.16b, v5.16b
    bit v21.16b, v20.16b, v5.16b
    add v20.8h, v20.8h, v22.8h
    add w6, w6, #8
    cmp w6, w10
    b.lo 1b
    // Das que ficaram empatadas, a primeira.
    uminv h6, v19.8h
    dup v6.8h, v6.h[0]
    cmeq v7.8h, v19.8h, v6.8h
    orn v7.16b, v21.16b, v7.16b
    uminv h7, v7.8h
    umov w7, v7.h[0]
    strb w7, [x16, x8]
    ret
.balign 16
first_eight:
    .hword 0, 1, 2, 3, 4, 5, 6, 7

.section .text.movie_pack, "ax"
.balign 4
.global movie_pack
.type movie_pack, %function

// movie_pack(estado, números, quantos): a compressão dos GIF. Cada bocado que já apareceu tem um
// código, e escreve-se o do mais comprido que se conhece. O estado é
//
//     0  onde escrever       8  bits por escrever     16 os bocados conhecidos
//     24 quantos bits são    28 bits de cada código   32 o próximo código
//     36 o bocado a meio, ou -1 se não houver         40 o código que recomeça tudo
//
// Um bocado conhecido é outro mais um número: na tabela estão os dois, em 20 bits, e o código
// dele, em 12. Com -1 a casa está livre.
.macro put_code code
    lsl x14, \code, x6
    orr x4, x4, x14
    add w6, w6, w7
    cmp w6, #32
    b.lo 7f
    str w4, [x3], #4
    lsr x4, x4, #32
    sub w6, w6, #32
7:
.endm

movie_pack:
    ldp x3, x4, [x0]
    ldr x5, [x0, #16]
    ldp w6, w7, [x0, #24]
    ldp w8, w9, [x0, #32]
    ldr w10, [x0, #40]
    mov w16, #0x79b1
    movk w16, #0x9e37, lsl #16
1:  cbz x2, 9f
    ldrb w11, [x1], #1
    sub x2, x2, #1
    cmn w9, #1
    b.eq 5f
    orr w12, w11, w9, lsl #8
    mul w13, w12, w16
    lsr w13, w13, #19
2:  ldr w14, [x5, x13, lsl #2]
    cmn w14, #1
    b.eq 3f
    cmp w12, w14, lsr #12
    b.eq 4f
    add w13, w13, #1
    and w13, w13, #8191
    b 2b
4:  and w9, w14, #4095
    b 1b
    // É novo: escreve-se o que já se conhecia, e este fica com o próximo código.
3:  put_code x9
    lsr w14, w8, w7
    cbz w14, 6f
    cmp w7, #12
    b.eq 6f
    add w7, w7, #1
6:  cmp w8, #4096
    b.eq 8f
    orr w14, w8, w12, lsl #12
    str w14, [x5, x13, lsl #2]
    add w8, w8, #1
5:  mov w9, w11
    b 1b
    // Já não há códigos: esquece-se tudo.
8:  put_code x10
    movi v0.16b, #255
    mov x12, x5
    mov x13, #512
10: stp q0, q0, [x12], #32
    stp q0, q0, [x12], #32
    subs x13, x13, #1
    b.ne 10b
    clz w14, w10
    mov w7, #32
    sub w7, w7, w14
    add w8, w10, #2
    b 5b
9:  stp x3, x4, [x0]
    stp w6, w7, [x0, #24]
    stp w8, w9, [x0, #32]
    ret
