.section .text.gradient, "ax"
.balign 4

// As contas dos degradês, uma linha de cada vez. Primeiro escreve-se onde está cada ponto da linha
// no caminho entre as cores (`line_row`, `ring_row` ou `turn_row`, e `wrap_row` se recomeçar), e
// depois `tint_row` troca esses números pelas cores. Quatro pontos de cada vez: a linha dos números
// tem de ter sempre um múltiplo de quatro.

.align 4
.Lsteps:
    .float 0.0, 1.0, 2.0, 3.0
// A inclinação de uma reta, de 0 a 1, passada a voltas: a linha x + x³ + x⁵... que passa mais
// perto do arco-tangente. O maior engano é de duas milionésimas de volta.
.Lturns:
    .float 0.15913367, -0.05256964, 0.028673235, -0.013553042
    .float 0.0033175965

.global line_row
.type line_row, %function
// line_row(números, quantos, começo, passo): cada um é o anterior mais o passo.
//     x0 números    x1 quantos    s0 começo    s1 passo
line_row:
    adrp x9, .Lsteps
    ldr q18, [x9, :lo12:.Lsteps]
    dup v2.4s, v0.s[0]
    fmov v3.4s, #4.0
    // Conta-se sempre a partir do princípio, para os enganos não se somarem.
.Lline_four:
    mov v4.16b, v2.16b
    fmla v4.4s, v18.4s, v1.s[0]
    str q4, [x0], #16
    fadd v18.4s, v18.4s, v3.4s
    subs x1, x1, #4
    b.hi .Lline_four
    ret
.size line_row, . - line_row

.global ring_row
.type ring_row, %function
// ring_row(números, quantos, começo, passo, resto): a que distância está cada um do centro. O
// `resto` é o quadrado da distância para cima ou para baixo.
//     x0 números    x1 quantos    s0 começo    s1 passo    s2 resto
ring_row:
    adrp x9, .Lsteps
    ldr q18, [x9, :lo12:.Lsteps]
    dup v5.4s, v0.s[0]
    dup v6.4s, v2.s[0]
    fmov v3.4s, #4.0
.Lring_four:
    mov v4.16b, v5.16b
    fmla v4.4s, v18.4s, v1.s[0]
    mov v7.16b, v6.16b
    fmla v7.4s, v4.4s, v4.4s
    fsqrt v7.4s, v7.4s
    str q7, [x0], #16
    fadd v18.4s, v18.4s, v3.4s
    subs x1, x1, #4
    b.hi .Lring_four
    ret
.size ring_row, . - ring_row

.global turn_row
.type turn_row, %function
// turn_row(números, quantos, x, y, começo): que parte da volta vai de cima até cada ponto, como nos
// ponteiros de um relógio. `x` e `y` contam-se do centro, para a direita e para baixo.
//     x0 números    x1 quantos    s0 x    s1 y    s2 começo
turn_row:
    adrp x9, .Lsteps
    ldr q18, [x9, :lo12:.Lsteps]
    adrp x9, .Lturns
    add x9, x9, :lo12:.Lturns
    ld1 {v20.4s}, [x9], #16
    ldr s21, [x9]
    dup v5.4s, v0.s[0]
    dup v6.4s, v2.s[0]
    // Para cima é que é zero: o que está de lado e o que está para cima trocam de papel.
    fneg s1, s1
    dup v7.4s, v1.s[0]
    fabs v16.4s, v7.4s
    fmov v3.4s, #4.0
    fmov v22.4s, #0.25
    fmov v23.4s, #0.5
    fmov v24.4s, #1.0
.Lturn_four:
    fadd v4.4s, v5.4s, v18.4s
    fabs v17.4s, v4.4s
    fmin v0.4s, v16.4s, v17.4s
    fmax v1.4s, v16.4s, v17.4s
    fcmeq v2.4s, v1.4s, #0.0
    fdiv v0.4s, v0.4s, v1.4s
    // Mesmo no centro não há ângulo nenhum: fica zero.
    bic v0.16b, v0.16b, v2.16b
    fmul v1.4s, v0.4s, v0.4s
    dup v2.4s, v20.s[3]
    fmla v2.4s, v1.4s, v21.s[0]
    dup v19.4s, v20.s[2]
    fmla v19.4s, v1.4s, v2.4s
    dup v2.4s, v20.s[1]
    fmla v2.4s, v1.4s, v19.4s
    dup v19.4s, v20.s[0]
    fmla v19.4s, v1.4s, v2.4s
    fmul v0.4s, v0.4s, v19.4s
    // Mais para o lado do que para cima: conta-se a partir do quarto de volta.
    fcmgt v2.4s, v17.4s, v16.4s
    fsub v1.4s, v22.4s, v0.4s
    bit v0.16b, v1.16b, v2.16b
    // Para baixo, a partir da meia volta.
    fcmlt v2.4s, v7.4s, #0.0
    fsub v1.4s, v23.4s, v0.4s
    bit v0.16b, v1.16b, v2.16b
    // Para a esquerda, a partir da volta inteira.
    fcmlt v2.4s, v4.4s, #0.0
    fsub v1.4s, v24.4s, v0.4s
    bit v0.16b, v1.16b, v2.16b
    fsub v0.4s, v0.4s, v6.4s
    frintm v1.4s, v0.4s
    fsub v0.4s, v0.4s, v1.4s
    str q0, [x0], #16
    fadd v18.4s, v18.4s, v3.4s
    subs x1, x1, #4
    b.hi .Lturn_four
    ret
.size turn_row, . - turn_row

.global wrap_row
.type wrap_row, %function
// wrap_row(números, quantos, primeiro, comprimento): os que passam do fim recomeçam no princípio.
//     x0 números    x1 quantos    s0 primeiro    s1 comprimento
wrap_row:
    fmov s2, #1.0
    fdiv s2, s2, s1
    dup v3.4s, v0.s[0]
.Lwrap_four:
    ldr q4, [x0]
    fsub v5.4s, v4.4s, v3.4s
    fmul v5.4s, v5.4s, v2.s[0]
    frintm v5.4s, v5.4s
    fmls v4.4s, v5.4s, v1.s[0]
    str q4, [x0], #16
    subs x1, x1, #4
    b.hi .Lwrap_four
    ret
.size wrap_row, . - wrap_row

.global tint_row
.type tint_row, %function
// tint_row(pontos, números, quantos, faixa): pinta os que estão entre as duas cores desta faixa.
// Para no primeiro que esteja fora dela e devolve quantos faltavam: quem chama procura a faixa
// desse e continua.
//
//     x0 pontos    x1 números    x2 quantos    x3 faixa: de, até, zero, se divide,
//     a cor no zero (azul, verde, vermelho, A) e quanto muda cada uma
//
// Se divide, as cores vêm já apagadas pelo A delas, e no fim desfaz-se essa conta.
.macro tint
    fsub v0.4s, v0.4s, v18.4s
    mov v4.16b, v20.16b
    mov v5.16b, v21.16b
    mov v6.16b, v22.16b
    mov v7.16b, v23.16b
    fmla v4.4s, v0.4s, v24.4s
    fmla v5.4s, v0.4s, v25.4s
    fmla v6.4s, v0.4s, v26.4s
    fmla v7.4s, v0.4s, v27.4s
    cbz w4, 1f
    fmaxnm v1.4s, v7.4s, v29.4s
    fdiv v1.4s, v28.4s, v1.4s
    fmul v4.4s, v4.4s, v1.4s
    fmul v5.4s, v5.4s, v1.4s
    fmul v6.4s, v6.4s, v1.4s
1:  fcvtau v4.4s, v4.4s
    fcvtau v5.4s, v5.4s
    fcvtau v6.4s, v6.4s
    fcvtau v7.4s, v7.4s
    umin v4.4s, v4.4s, v30.4s
    umin v5.4s, v5.4s, v30.4s
    umin v6.4s, v6.4s, v30.4s
    umin v7.4s, v7.4s, v30.4s
    sli v4.4s, v5.4s, #8
    sli v4.4s, v6.4s, #16
    sli v4.4s, v7.4s, #24
.endm

// v2 fica todo a uns onde o número está na faixa.
.macro inside
    fcmge v2.4s, v0.4s, v16.4s
    fcmgt v3.4s, v17.4s, v0.4s
    and v2.16b, v2.16b, v3.16b
.endm

tint_row:
    ldr w4, [x3, #12]
    ld1r {v16.4s}, [x3], #4
    ld1r {v17.4s}, [x3], #4
    ld1r {v18.4s}, [x3]
    add x3, x3, #8
    ld4r {v20.4s, v21.4s, v22.4s, v23.4s}, [x3], #16
    ld4r {v24.4s, v25.4s, v26.4s, v27.4s}, [x3]
    movi v30.4s, #255
    ucvtf v28.4s, v30.4s
    // Menos do que isto já não se vê, e assim nunca se divide por zero.
    movi v29.4s, #0x3a, lsl #24
    subs x2, x2, #4
    b.lo .Ltint_rest
.Ltint_four:
    ldr q0, [x1]
    inside
    uminv s2, v2.4s
    fmov w5, s2
    cbz w5, .Ltint_rest
    tint
    str q4, [x0], #16
    add x1, x1, #16
    subs x2, x2, #4
    b.hs .Ltint_four
.Ltint_rest:
    // Ou já não há quatro, ou um deles está fora: vai-se um a um até lá chegar.
    adds x2, x2, #4
    b.eq .Ltint_done
.Ltint_one:
    ld1r {v0.4s}, [x1]
    inside
    fmov w5, s2
    cbz w5, .Ltint_done
    tint
    str s4, [x0], #4
    add x1, x1, #4
    subs x2, x2, #1
    b.ne .Ltint_one
.Ltint_done:
    mov x0, x2
    ret
.size tint_row, . - tint_row
