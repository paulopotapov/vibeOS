.section .text.mix_block, "ax"
.balign 4
.global mix_block
.type mix_block, %function

// mix_block(soma, som, volume): junta 128 amostras a outras 128. É a conta que mais se faz numa
// mesa de som, e o processador faz dezasseis de cada vez.
//
//     x0 soma    x1 som    s0 volume    x2 quantas faltam
mix_block:
    mov x2, #128
.Lmix_more:
    ldp q16, q17, [x1], #32
    ldp q18, q19, [x1], #32
    ldp q20, q21, [x0]
    ldp q22, q23, [x0, #32]
    fmla v20.4s, v16.4s, v0.s[0]
    fmla v21.4s, v17.4s, v0.s[0]
    fmla v22.4s, v18.4s, v0.s[0]
    fmla v23.4s, v19.4s, v0.s[0]
    stp q20, q21, [x0], #32
    stp q22, q23, [x0], #32
    subs x2, x2, #16
    b.ne .Lmix_more
    ret
.size mix_block, . - mix_block

.section .text.press_block, "ax"
.balign 4
.global press_block
.type press_block, %function

// press_block(pares, esquerda, direita): passa 128 amostras de cada lado aos números inteiros que
// a placa de som quer, um lado a seguir ao outro. O que for alto de mais fica no máximo.
//
//     x0 pares    x1 esquerda    x2 direita    x3 quantas faltam
press_block:
    mov x3, #128
.Lpress_more:
    ldp q0, q1, [x1], #32
    ldp q2, q3, [x2], #32
    // Com 31 casas: o que passar de 1 para no maior número que há.
    fcvtzs v0.4s, v0.4s, #31
    fcvtzs v1.4s, v1.4s, #31
    fcvtzs v2.4s, v2.4s, #31
    fcvtzs v3.4s, v3.4s, #31
    sqrshrn v4.4h, v0.4s, #16
    sqrshrn2 v4.8h, v1.4s, #16
    sqrshrn v5.4h, v2.4s, #16
    sqrshrn2 v5.8h, v3.4s, #16
    st2 {v4.8h, v5.8h}, [x0], #32
    subs x3, x3, #8
    b.ne .Lpress_more
    ret
.size press_block, . - press_block
