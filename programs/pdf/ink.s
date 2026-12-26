// As partes de `ink.rs` que passam por todos os pontos. Os pontos são 0xAARRGGBB, com as
// cores já multiplicadas pela transparência.

.text

// ink_rows(x0: diferenças, x1: tinta, x2: quantos, x3: 1 se for par ou ímpar)
// Soma as diferenças da esquerda para a direita e passa cada soma a um byte.
.global ink_rows
ink_rows:
    movi v0.4s, #0                  // a soma até aqui, nas quatro casas
    movi v1.4s, #1, lsl #16         // um ponto todo tapado
    movi v2.4s, #2, lsl #16
    sub v3.4s, v2.4s, v1.4s
    movi v4.4s, #1
    sub v3.4s, v2.4s, v4.4s         // 0x1ffff
    movi v5.4s, #0
    movi v6.4s, #0x80, lsl #8
1:  subs x2, x2, #4
    b.lt 3f
    ld1 {v16.4s}, [x0], #16
    ext v17.16b, v5.16b, v16.16b, #12
    add v16.4s, v16.4s, v17.4s
    ext v17.16b, v5.16b, v16.16b, #8
    add v16.4s, v16.4s, v17.4s
    add v16.4s, v16.4s, v0.4s
    dup v0.4s, v16.s[3]
    abs v16.4s, v16.4s
    cbz x3, 2f
    and v16.16b, v16.16b, v3.16b
    sub v17.4s, v2.4s, v16.4s
    umin v16.4s, v16.4s, v17.4s
2:  umin v16.4s, v16.4s, v1.4s
    shl v17.4s, v16.4s, #8          // vezes 255
    sub v16.4s, v17.4s, v16.4s
    add v16.4s, v16.4s, v6.4s
    shrn v16.4h, v16.4s, #16
    xtn v16.8b, v16.8h
    st1 {v16.s}[0], [x1], #4
    b 1b
3:  adds x2, x2, #4
    b.eq 6f
    mov w4, v0.s[0]
4:  ldr w5, [x0], #4
    add w4, w4, w5
    cmp w4, #0
    cneg w5, w4, lt
    cbz x3, 5f
    and w5, w5, #0x1ffff
    mov w6, #0x20000
    sub w6, w6, w5
    cmp w5, w6
    csel w5, w5, w6, lo
5:  mov w6, #0x10000
    cmp w5, w6
    csel w5, w5, w6, lo
    lsl w6, w5, #8
    sub w5, w6, w5
    add w5, w5, #0x8, lsl #12
    lsr w5, w5, #16
    strb w5, [x1], #1
    subs x2, x2, #1
    b.ne 4b
6:  ret

// Multiplica dois bytes e divide por 255, oito de cada vez.
.macro ink_share to, from, by
    umull v30.8h, \from\().8b, \by\().8b
    urshr v31.8h, v30.8h, #8
    raddhn \to\().8b, v30.8h, v31.8h
.endm

// Junta a cor de v4 a v7 (azul, verde, vermelho, transparência) aos pontos em x0.
.macro join
    mvn v20.8b, v7.8b
    ld4 {v16.8b, v17.8b, v18.8b, v19.8b}, [x0]
    ink_share v16, v16, v20
    ink_share v17, v17, v20
    ink_share v18, v18, v20
    ink_share v19, v19, v20
    uqadd v16.8b, v16.8b, v4.8b
    uqadd v17.8b, v17.8b, v5.8b
    uqadd v18.8b, v18.8b, v6.8b
    uqadd v19.8b, v19.8b, v7.8b
    st4 {v16.8b, v17.8b, v18.8b, v19.8b}, [x0]
.endm

// ink_blend(x0: pontos, x1: tinta, x2: quantos, w3: cor)
.global ink_blend
ink_blend:
    cbz x2, 9f
    dup v24.8b, w3
    lsr w4, w3, #8
    dup v25.8b, w4
    lsr w4, w3, #16
    dup v26.8b, w4
    lsr w4, w3, #24
    dup v27.8b, w4
    dup v28.4s, w3
    cmp w4, #255
    cset w5, eq                     // uma cor que tapa tudo
1:  subs x2, x2, #8
    b.lt 4f
    ldr x6, [x1], #8
    cbz x6, 3f                      // nada aqui
    cbz w5, 2f
    cmn x6, #1
    b.ne 2f
    stp q28, q28, [x0]              // tudo tapado: fica a cor
    b 3f
2:  fmov d1, x6
    ink_share v4, v24, v1
    ink_share v5, v25, v1
    ink_share v6, v26, v1
    ink_share v7, v27, v1
    join
3:  add x0, x0, #32
    b 1b
4:  adds x2, x2, #8
    b.eq 9f
    // Os que sobram, numa folha de oito à parte.
    sub sp, sp, #48
    mov x9, sp
    stp xzr, xzr, [x9]
    stp xzr, xzr, [x9, #16]
    str xzr, [x9, #32]
    mov x10, x0
    mov x11, x2
    add x12, x9, #32
    mov x13, x9
5:  ldr w6, [x10], #4
    str w6, [x13], #4
    ldrb w6, [x1], #1
    strb w6, [x12], #1
    subs x11, x11, #1
    b.ne 5b
    ldr d1, [x9, #32]
    ink_share v4, v24, v1
    ink_share v5, v25, v1
    ink_share v6, v26, v1
    ink_share v7, v27, v1
    mov x10, x0
    mov x0, x9
    join
6:  ldr w6, [x9], #4
    str w6, [x10], #4
    subs x2, x2, #1
    b.ne 6b
    add sp, sp, #48
9:  ret

// ink_lay(x0: pontos, x1: tinta, x2: quantos, x3: a cor de cada um)
.global ink_lay
ink_lay:
    cbz x2, 9f
1:  subs x2, x2, #8
    b.lt 4f
    ldr d1, [x1], #8
    ld4 {v24.8b, v25.8b, v26.8b, v27.8b}, [x3], #32
    ink_share v4, v24, v1
    ink_share v5, v25, v1
    ink_share v6, v26, v1
    ink_share v7, v27, v1
    join
    add x0, x0, #32
    b 1b
4:  adds x2, x2, #8
    b.eq 9f
    sub sp, sp, #80
    mov x9, sp
    stp xzr, xzr, [x9]
    stp xzr, xzr, [x9, #16]
    stp xzr, xzr, [x9, #32]
    stp xzr, xzr, [x9, #48]
    str xzr, [x9, #64]
    mov x10, x0
    mov x11, x2
    add x12, x9, #64
    mov x13, x9
5:  ldr w6, [x3], #4
    str w6, [x13, #32]
    ldr w6, [x10], #4
    str w6, [x13], #4
    ldrb w6, [x1], #1
    strb w6, [x12], #1
    subs x11, x11, #1
    b.ne 5b
    ldr d1, [x9, #64]
    add x12, x9, #32
    ld4 {v24.8b, v25.8b, v26.8b, v27.8b}, [x12]
    ink_share v4, v24, v1
    ink_share v5, v25, v1
    ink_share v6, v26, v1
    ink_share v7, v27, v1
    mov x10, x0
    mov x0, x9
    join
6:  ldr w6, [x9], #4
    str w6, [x10], #4
    subs x2, x2, #1
    b.ne 6b
    add sp, sp, #80
9:  ret

// ink_meet(x0: tinta, x1: outra, x2: quantos): fica o produto das duas em x0.
.global ink_meet
ink_meet:
1:  subs x2, x2, #8
    b.lt 2f
    ldr d0, [x0]
    ldr d1, [x1], #8
    ink_share v0, v0, v1
    str d0, [x0], #8
    b 1b
2:  adds x2, x2, #8
    b.eq 4f
3:  ldrb w3, [x0]
    ldrb w4, [x1], #1
    mul w3, w3, w4
    add w4, w3, #128
    add w3, w3, w4, lsr #8
    add w3, w3, #128
    lsr w3, w3, #8
    strb w3, [x0], #1
    subs x2, x2, #1
    b.ne 3b
4:  ret
