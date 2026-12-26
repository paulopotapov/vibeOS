.section .text.shade, "ax"
.balign 4

// As contas das sombras e dos cantos, uma linha de cada vez. Uma máscara tem um byte por ponto: de 0,
// nada, a 255, tudo. As linhas podem ter qualquer tamanho: vai-se de oito em oito, e o que sobrar
// faz-se um a um com as mesmas contas.

.global add_row
.type add_row, %function
// add_row(soma, linha, quantos, peso): soma à primeira a segunda vezes o peso.
//     x0 soma    x1 linha    x2 quantos    s0 peso
add_row:
    subs x2, x2, #8
    b.lo .Ladd_rest
.Ladd_eight:
    ldp q1, q2, [x0]
    ldp q3, q4, [x1], #32
    fmla v1.4s, v3.4s, v0.s[0]
    fmla v2.4s, v4.4s, v0.s[0]
    stp q1, q2, [x0], #32
    subs x2, x2, #8
    b.hs .Ladd_eight
.Ladd_rest:
    adds x2, x2, #8
    b.eq .Ladd_end
.Ladd_one:
    ldr s1, [x0]
    ldr s3, [x1], #4
    fmadd s1, s3, s0, s1
    str s1, [x0], #4
    subs x2, x2, #1
    b.ne .Ladd_one
.Ladd_end:
    ret
.size add_row, . - add_row

.global pack_row
.type pack_row, %function
// pack_row(máscara, soma, quantos): de 0 a 1 para 0 a 255, arredondado. O que passar fica na ponta.
//     x0 máscara    x1 soma    x2 quantos
pack_row:
    mov w9, #0x437f0000                 // 255
    dup v7.4s, w9
    subs x2, x2, #8
    b.lo .Lpack_rest
.Lpack_eight:
    ldp q1, q2, [x1], #32
    fmul v1.4s, v1.4s, v7.4s
    fmul v2.4s, v2.4s, v7.4s
    fcvtau v1.4s, v1.4s
    fcvtau v2.4s, v2.4s
    uqxtn v1.4h, v1.4s
    uqxtn2 v1.8h, v2.4s
    uqxtn v1.8b, v1.8h
    str d1, [x0], #8
    subs x2, x2, #8
    b.hs .Lpack_eight
.Lpack_rest:
    adds x2, x2, #8
    b.eq .Lpack_end
    mov w10, #255
.Lpack_one:
    ldr s1, [x1], #4
    fmul s1, s1, s7
    fcvtau w9, s1
    cmp w9, w10
    csel w9, w9, w10, lo
    strb w9, [x0], #1
    subs x2, x2, #1
    b.ne .Lpack_one
.Lpack_end:
    ret
.size pack_row, . - pack_row

// a * b / 255 arredondado: junta-se metade, e depois a parte alta outra vez.
.macro part_eight to, a, b
    umull v16.8h, \a\().8b, \b\().8b
    urshr v17.8h, v16.8h, #8
    raddhn \to\().8b, v16.8h, v17.8h
.endm

.macro part_one to, a, b
    mul \to, \a, \b
    add \to, \to, #128
    add \to, \to, \to, lsr #8
    lsr \to, \to, #8
.endm

.global mask_row
.type mask_row, %function
// mask_row(máscara, outra, quantos, troca): deixa só o que está dentro da outra, ou fora dela se a
// troca for 255.
//     x0 máscara    x1 outra    x2 quantos    w3 troca
mask_row:
    dup v7.8b, w3
    subs x2, x2, #8
    b.lo .Lmask_rest
.Lmask_eight:
    ldr d1, [x0]
    ldr d2, [x1], #8
    eor v2.8b, v2.8b, v7.8b
    part_eight v1, v1, v2
    str d1, [x0], #8
    subs x2, x2, #8
    b.hs .Lmask_eight
.Lmask_rest:
    adds x2, x2, #8
    b.eq .Lmask_end
.Lmask_one:
    ldrb w9, [x0]
    ldrb w10, [x1], #1
    eor w10, w10, w3
    part_one w9, w9, w10
    strb w9, [x0], #1
    subs x2, x2, #1
    b.ne .Lmask_one
.Lmask_end:
    ret
.size mask_row, . - mask_row

.global veil_row
.type veil_row, %function
// veil_row(pontos, máscara, quantos, cor): a cor 0xAARRGGBB, com o A tapado pela máscara.
//     x0 pontos    x1 máscara    x2 quantos    w3 cor
veil_row:
    lsr w4, w3, #24
    and w5, w3, #0xffffff
    // Cada cor na sua coluna: `st4` escreve-as já arrumadas em pontos.
    dup v20.8b, w3
    lsr w9, w3, #8
    dup v21.8b, w9
    lsr w9, w3, #16
    dup v22.8b, w9
    dup v7.8b, w4
    subs x2, x2, #8
    b.lo .Lveil_rest
.Lveil_eight:
    ldr d1, [x1], #8
    part_eight v23, v1, v7
    st4 {v20.8b, v21.8b, v22.8b, v23.8b}, [x0], #32
    subs x2, x2, #8
    b.hs .Lveil_eight
.Lveil_rest:
    adds x2, x2, #8
    b.eq .Lveil_end
.Lveil_one:
    ldrb w9, [x1], #1
    part_one w9, w9, w4
    orr w9, w5, w9, lsl #24
    str w9, [x0], #4
    subs x2, x2, #1
    b.ne .Lveil_one
.Lveil_end:
    ret
.size veil_row, . - veil_row

.global dim_row
.type dim_row, %function
// dim_row(pontos, máscara, quantos): apaga cada ponto 0xAARRGGBB no que a máscara disser.
//     x0 pontos    x1 máscara    x2 quantos
dim_row:
    subs x2, x2, #8
    b.lo .Ldim_rest
.Ldim_eight:
    ld4 {v20.8b, v21.8b, v22.8b, v23.8b}, [x0]
    ldr d1, [x1], #8
    part_eight v23, v23, v1
    st4 {v20.8b, v21.8b, v22.8b, v23.8b}, [x0], #32
    subs x2, x2, #8
    b.hs .Ldim_eight
.Ldim_rest:
    adds x2, x2, #8
    b.eq .Ldim_end
.Ldim_one:
    ldr w10, [x0]
    ldrb w9, [x1], #1
    lsr w11, w10, #24
    part_one w9, w9, w11
    bfi w10, w9, #24, #8
    str w10, [x0], #4
    subs x2, x2, #1
    b.ne .Ldim_one
.Ldim_end:
    ret
.size dim_row, . - dim_row
