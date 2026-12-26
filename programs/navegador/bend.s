.section .text.bend_row, "ax"
.balign 4
.global bend_row
.type bend_row, %function

// bend_row(destino, quantos, imagem, medidas, sitio): pinta uma linha de uma imagem torta.
// Para cada ponto do destino vê onde ele cai na imagem e mistura os quatro pontos à volta.
// `medidas` são a largura e a altura da imagem; `sitio` são x, y e quanto andam os dois de um
// ponto do destino para o seguinte, tudo em partes de 65536. Fora da imagem fica transparente.
//
//     x0 destino   x1 quantos   x2 imagem   w3 largura   w4 último x   w5 último y
//     w6 x         w7 y         w8 passo de x             w9 passo de y
bend_row:
    cbz x1, .Lbend_done
    ldp w6, w7, [x4]
    ldp w8, w9, [x4, #8]
    ldp w3, w5, [x3]
    // Cada mistura também precisa do ponto da direita e do de baixo.
    sub w4, w3, #1
    sub w5, w5, #1
    movi v16.8h, #1, lsl #8
.Lbend_one:
    asr w10, w6, #16
    asr w11, w7, #16
    // Sem sinal, os negativos também ficam para lá do fim.
    cmp w10, w4
    ccmp w11, w5, #2, lo
    b.hs .Lbend_out
    madd w12, w11, w3, w10
    add x12, x2, w12, uxtw #2
    ldr d0, [x12]
    add x12, x12, w3, uxtw #2
    ldr d1, [x12]
    ubfx w13, w6, #8, #8
    ubfx w14, w7, #8, #8
    dup v2.8h, w14
    dup v3.8h, w13
    sub v4.8h, v16.8h, v2.8h
    sub v5.8h, v16.8h, v3.8h
    // Primeiro de cima para baixo, os dois pares ao mesmo tempo.
    uxtl v0.8h, v0.8b
    uxtl v1.8h, v1.8b
    mul v0.8h, v0.8h, v4.8h
    mla v0.8h, v1.8h, v2.8h
    urshr v0.8h, v0.8h, #8
    // E depois da esquerda para a direita.
    ext v1.16b, v0.16b, v0.16b, #8
    mul v0.4h, v0.4h, v5.4h
    mla v0.4h, v1.4h, v3.4h
    rshrn v0.8b, v0.8h, #8
    str s0, [x0], #4
    b .Lbend_next
.Lbend_out:
    str wzr, [x0], #4
.Lbend_next:
    add w6, w6, w8
    add w7, w7, w9
    subs x1, x1, #1
    b.ne .Lbend_one
.Lbend_done:
    ret
.size bend_row, . - bend_row
