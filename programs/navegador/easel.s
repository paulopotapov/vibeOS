.section .text.ink_row, "ax"
.balign 4
.global ink_row
.type ink_row, %function

// ink_row(pontos, quanto, quantos, cor): põe tinta numa linha de uma folha. `quanto` é um byte
// por ponto, de nada (0) a todo (255), e o A da cor também conta.
//
// Só sabe tratar dos pontos onde já não se vê nada por baixo, que são quase todos: se chegar a
// um que ainda deixe ver, para e devolve quantos faltavam. Faz oito pontos de cada vez.
//
//     x0 pontos    x1 quanto    x2 quantos    w3 cor
//     v0 a v2 azul, verde e vermelho da cor   v3 o A dela   v30 tudo a 255
//
//     novo = (cor * a + antigo * (255 - a)) / 255, arredondado
.macro part to, from
    // Dividir por 255 sem dividir: (n + (n + 128) / 256 + 128) / 256.
    urshr v21.8h, \from\().8h, #8
    raddhn \to\().8b, \from\().8h, v21.8h
.endm
.macro ink color, old
    umull v20.8h, \color\().8b, v16.8b
    umlal v20.8h, \old\().8b, v17.8b
    part \old, v20
.endm

ink_row:
    dup v0.8b, w3
    lsr w4, w3, #8
    dup v1.8b, w4
    lsr w4, w3, #16
    dup v2.8b, w4
    lsr w4, w3, #24
    dup v3.8b, w4
    movi v30.8b, #255
    subs x2, x2, #8
    b.lo .Link_rest
.Link_eight:
    ldr d16, [x1]
    fmov x5, d16
    // Oito pontos em que não se toca: nem é preciso olhar para eles.
    cbz x5, .Link_skip
    umull v20.8h, v16.8b, v3.8b
    part v16, v20
    fmov x5, d16
    cmn x5, #1
    b.eq .Link_whole
    ld4 {v4.8b, v5.8b, v6.8b, v7.8b}, [x0]
    fmov x5, d7
    cmn x5, #1
    b.ne .Link_stop
    mvn v17.8b, v16.8b
    ink v0, v4
    ink v1, v5
    ink v2, v6
    st4 {v4.8b, v5.8b, v6.8b, v7.8b}, [x0]
.Link_skip:
    add x0, x0, #32
    add x1, x1, #8
    subs x2, x2, #8
    b.hs .Link_eight
    b .Link_rest
.Link_whole:
    // Tapados de todo: o que lá estava já não interessa.
    mov v4.8b, v0.8b
    mov v5.8b, v1.8b
    mov v6.8b, v2.8b
    mov v7.8b, v30.8b
    st4 {v4.8b, v5.8b, v6.8b, v7.8b}, [x0]
    b .Link_skip
.Link_rest:
    adds x2, x2, #8
    b.eq .Link_done
.Link_one:
    ldr b16, [x1]
    umull v20.8h, v16.8b, v3.8b
    part v16, v20
    umov w5, v16.b[0]
    cbz w5, .Link_next
    ld4 {v4.b, v5.b, v6.b, v7.b}[0], [x0]
    umov w6, v7.b[0]
    // Serve se um dos dois estiver a 255: ou já não se via nada, ou deixa de se ver.
    eor w6, w6, #255
    eor w5, w5, #255
    mul w6, w6, w5
    cbnz w6, .Link_done
    mvn v17.8b, v16.8b
    ink v0, v4
    ink v1, v5
    ink v2, v6
    mov v7.8b, v30.8b
    st4 {v4.b, v5.b, v6.b, v7.b}[0], [x0]
.Link_next:
    add x0, x0, #4
    add x1, x1, #1
    subs x2, x2, #1
    b.ne .Link_one
.Link_done:
    mov x0, x2
    ret
.Link_stop:
    // Um destes oito é dos que ela não sabe: vê-se um a um até lá chegar.
    add x2, x2, #8
    b .Link_one
.size ink_row, . - ink_row

.section .text.paste_row, "ax"
.balign 4
.global paste_row
.type paste_row, %function

// paste_row(pontos, imagem, quantos, alfa): põe uma linha de uma imagem por cima de uma linha de
// uma folha. Cada ponto da imagem traz o A dele, e `alfa` é quanto se vê de toda ela. Para no
// mesmo sítio que a de cima, e também devolve quantos faltavam.
//
//     x0 pontos    x1 imagem    x2 quantos    v18 alfa    v30 tudo a 255
//     v0 a v3 azul, verde, vermelho e A da imagem    v4 a v7 o mesmo da folha
paste_row:
    dup v18.8b, w3
    movi v30.8b, #255
    subs x2, x2, #8
    b.lo .Lpaste_rest
.Lpaste_eight:
    ld4 {v0.8b, v1.8b, v2.8b, v3.8b}, [x1]
    umull v20.8h, v3.8b, v18.8b
    part v16, v20
    fmov x5, d16
    cbz x5, .Lpaste_skip
    cmn x5, #1
    b.eq .Lpaste_whole
    ld4 {v4.8b, v5.8b, v6.8b, v7.8b}, [x0]
    fmov x5, d7
    cmn x5, #1
    b.ne .Lpaste_stop
    mvn v17.8b, v16.8b
    ink v0, v4
    ink v1, v5
    ink v2, v6
    st4 {v4.8b, v5.8b, v6.8b, v7.8b}, [x0]
.Lpaste_skip:
    add x0, x0, #32
    add x1, x1, #32
    subs x2, x2, #8
    b.hs .Lpaste_eight
    b .Lpaste_rest
.Lpaste_whole:
    st4 {v0.8b, v1.8b, v2.8b, v3.8b}, [x0]
    b .Lpaste_skip
.Lpaste_rest:
    adds x2, x2, #8
    b.eq .Lpaste_done
.Lpaste_one:
    ld4 {v0.b, v1.b, v2.b, v3.b}[0], [x1]
    umull v20.8h, v3.8b, v18.8b
    part v16, v20
    umov w5, v16.b[0]
    cbz w5, .Lpaste_next
    ld4 {v4.b, v5.b, v6.b, v7.b}[0], [x0]
    umov w6, v7.b[0]
    eor w6, w6, #255
    eor w5, w5, #255
    mul w6, w6, w5
    cbnz w6, .Lpaste_done
    mvn v17.8b, v16.8b
    ink v0, v4
    ink v1, v5
    ink v2, v6
    mov v7.8b, v30.8b
    st4 {v4.b, v5.b, v6.b, v7.b}[0], [x0]
.Lpaste_next:
    add x0, x0, #4
    add x1, x1, #4
    subs x2, x2, #1
    b.ne .Lpaste_one
.Lpaste_done:
    mov x0, x2
    ret
.Lpaste_stop:
    add x2, x2, #8
    b .Lpaste_one
.size paste_row, . - paste_row
