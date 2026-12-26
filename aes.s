.arch armv8-a+crypto
.section .text, "ax"
.balign 4
.global aes_expand
.type aes_expand, %function
.global aes_counter
.type aes_counter, %function
.global ghash
.type ghash, %function

// AES-128 em modo GCM, com as instruções que o processador tem para isto. Para além
// de rápidas, demoram sempre o mesmo: feito com tabelas, o tempo de cada conta podia
// deixar adivinhar a chave.

// aes_expand(chave, chaves): das 16 letras da chave faz as 11 chaves de cada volta.
aes_expand:
    ld1 {v0.16b}, [x0]
    st1 {v0.16b}, [x1], #16
    movi v2.16b, #0
    mov w2, #1
    mov w4, #10
.Lexpand_round:
    // A última palavra passa pela tabela do AES. AESE troca também as colunas, mas com
    // as quatro iguais isso não muda nada.
    dup v1.4s, v0.s[3]
    aese v1.16b, v2.16b
    umov w3, v1.s[0]
    eor w3, w2, w3, ror #8
    dup v1.4s, w3
    // Cada palavra nova junta todas as anteriores.
    ext v3.16b, v2.16b, v0.16b, #12
    eor v0.16b, v0.16b, v3.16b
    ext v3.16b, v2.16b, v3.16b, #12
    eor v0.16b, v0.16b, v3.16b
    ext v3.16b, v2.16b, v3.16b, #12
    eor v0.16b, v0.16b, v3.16b
    eor v0.16b, v0.16b, v1.16b
    st1 {v0.16b}, [x1], #16
    // 1, 2, 4, ... 0x80, 0x1b, 0x36
    lsl w2, w2, #1
    tbz w2, #8, .Lexpand_small
    mov w3, #0x11b
    eor w2, w2, w3
.Lexpand_small:
    subs w4, w4, #1
    b.ne .Lexpand_round
    movi v0.16b, #0
    movi v1.16b, #0
    movi v3.16b, #0
    ret
.size aes_expand, . - aes_expand

.macro round block, key
    aese \block\().16b, \key\().16b
    aesmc \block\().16b, \block\().16b
.endm

.macro round_four key
    round v1, \key
    round v2, \key
    round v3, \key
    round v4, \key
.endm

// aes_counter(chaves, contador, dados, tamanho): cifra ou decifra os dados no sítio.
// O contador tem 16 bytes e só os últimos 4 é que contam, do mais alto para o mais
// baixo. Fica pronto para continuar, se o tamanho for múltiplo de 16.
aes_counter:
    ld1 {v16.16b, v17.16b, v18.16b, v19.16b}, [x0], #64
    ld1 {v20.16b, v21.16b, v22.16b, v23.16b}, [x0], #64
    ld1 {v24.16b, v25.16b, v26.16b}, [x0]
    ld1 {v0.16b}, [x1]
    umov w4, v0.s[3]
    rev w4, w4
.Lcounter_four:
    cmp x3, #64
    b.lo .Lcounter_one
    mov v1.16b, v0.16b
    mov v2.16b, v0.16b
    mov v3.16b, v0.16b
    mov v4.16b, v0.16b
    add w5, w4, #1
    add w6, w4, #2
    add w7, w4, #3
    rev w8, w4
    rev w5, w5
    rev w6, w6
    rev w7, w7
    mov v1.s[3], w8
    mov v2.s[3], w5
    mov v3.s[3], w6
    mov v4.s[3], w7
    add w4, w4, #4
    .irp key, v16, v17, v18, v19, v20, v21, v22, v23, v24
    round_four \key
    .endr
    ld1 {v27.16b, v28.16b, v29.16b, v30.16b}, [x2]
    .irp block, v1, v2, v3, v4
    aese \block\().16b, v25.16b
    eor \block\().16b, \block\().16b, v26.16b
    .endr
    eor v27.16b, v27.16b, v1.16b
    eor v28.16b, v28.16b, v2.16b
    eor v29.16b, v29.16b, v3.16b
    eor v30.16b, v30.16b, v4.16b
    st1 {v27.16b, v28.16b, v29.16b, v30.16b}, [x2], #64
    sub x3, x3, #64
    b .Lcounter_four
.Lcounter_one:
    cbz x3, .Lcounter_done
    mov v1.16b, v0.16b
    rev w8, w4
    mov v1.s[3], w8
    add w4, w4, #1
    .irp key, v16, v17, v18, v19, v20, v21, v22, v23, v24
    round v1, \key
    .endr
    aese v1.16b, v25.16b
    eor v1.16b, v1.16b, v26.16b
    cmp x3, #16
    b.lo .Lcounter_tail
    ld1 {v2.16b}, [x2]
    eor v2.16b, v2.16b, v1.16b
    st1 {v2.16b}, [x2], #16
    sub x3, x3, #16
    b .Lcounter_one
.Lcounter_tail:
    // Os últimos bytes, um a um.
    umov w5, v1.b[0]
    ext v1.16b, v1.16b, v1.16b, #1
    ldrb w6, [x2]
    eor w6, w6, w5
    strb w6, [x2], #1
    subs x3, x3, #1
    b.ne .Lcounter_tail
.Lcounter_done:
    rev w4, w4
    mov v0.s[3], w4
    st1 {v0.16b}, [x1]
    ret
.size aes_counter, . - aes_counter

// ghash(soma, h, dados, blocos): soma = (soma ^ bloco) * h, para cada bloco de 16
// bytes. Os números são polinómios em que somar é ^, e o que passa do grau 127 volta
// ao princípio vezes 0x87. O GCM escreve os bits de cada byte ao contrário.
ghash:
    ld1 {v0.16b}, [x0]
    ld1 {v1.16b}, [x1]
    rbit v0.16b, v0.16b
    rbit v1.16b, v1.16b
    ext v2.16b, v1.16b, v1.16b, #8
    movi v7.16b, #0
    mov x4, #0x87
    dup v6.2d, x4
.Lghash_block:
    cbz x3, .Lghash_done
    ld1 {v3.16b}, [x2], #16
    rbit v3.16b, v3.16b
    eor v0.16b, v0.16b, v3.16b
    // Quatro contas de 64 por 64 bits. As duas do meio juntam-se.
    pmull v16.1q, v0.1d, v1.1d
    pmull2 v17.1q, v0.2d, v1.2d
    pmull v18.1q, v0.1d, v2.1d
    pmull2 v19.1q, v0.2d, v2.2d
    eor v18.16b, v18.16b, v19.16b
    ext v19.16b, v7.16b, v18.16b, #8
    eor v16.16b, v16.16b, v19.16b
    ext v19.16b, v18.16b, v7.16b, #8
    eor v17.16b, v17.16b, v19.16b
    // Dobrar a metade de cima sobre a de baixo, 64 bits de cada vez.
    pmull2 v18.1q, v17.2d, v6.2d
    ext v19.16b, v18.16b, v7.16b, #8
    eor v17.16b, v17.16b, v19.16b
    ext v19.16b, v7.16b, v18.16b, #8
    eor v16.16b, v16.16b, v19.16b
    pmull v18.1q, v17.1d, v6.1d
    eor v0.16b, v16.16b, v18.16b
    sub x3, x3, #1
    b .Lghash_block
.Lghash_done:
    rbit v0.16b, v0.16b
    st1 {v0.16b}, [x0]
    ret
.size ghash, . - ghash
