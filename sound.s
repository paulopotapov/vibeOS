.section .text, "ax"
.balign 4
.global mix_samples
.type mix_samples, %function
.global finish_samples
.type finish_samples, %function

// Contas do som, oito valores de cada vez. Em 10 milissegundos cabem 960, e se não
// ficarem prontos a tempo ouve-se um estalo.

// mix_samples(soma, valores, quantos): soma[i] += valores[i]
// A soma tem 32 bits por valor, para não transbordar com muitos sons juntos.
mix_samples:
    subs x2, x2, #8
    b.lo .Lmix_rest
.Lmix_eight:
    ldr q0, [x1], #16
    ldp q1, q2, [x0]
    saddw v1.4s, v1.4s, v0.4h
    saddw2 v2.4s, v2.4s, v0.8h
    stp q1, q2, [x0], #32
    subs x2, x2, #8
    b.hs .Lmix_eight
.Lmix_rest:
    adds x2, x2, #8
    b.eq .Lmix_done
.Lmix_one:
    ldrsh w3, [x1], #2
    ldr w4, [x0]
    add w4, w4, w3
    str w4, [x0], #4
    subs x2, x2, #1
    b.ne .Lmix_one
.Lmix_done:
    ret

// finish_samples(destino, soma, quantos, volume): destino[i] = soma[i] * volume / 256
// O que não couber em 16 bits fica no máximo, em vez de dar a volta.
finish_samples:
    dup v3.4s, w3
    subs x2, x2, #8
    b.lo .Lfinish_rest
.Lfinish_eight:
    ldp q0, q1, [x1], #32
    mul v0.4s, v0.4s, v3.4s
    mul v1.4s, v1.4s, v3.4s
    sqshrn v0.4h, v0.4s, #8
    sqshrn2 v0.8h, v1.4s, #8
    str q0, [x0], #16
    subs x2, x2, #8
    b.hs .Lfinish_eight
.Lfinish_rest:
    adds x2, x2, #8
    b.eq .Lfinish_done
.Lfinish_one:
    ldr s0, [x1], #4
    mul v0.4s, v0.4s, v3.4s
    sqshrn v0.4h, v0.4s, #8
    str h0, [x0], #2
    subs x2, x2, #1
    b.ne .Lfinish_one
.Lfinish_done:
    ret
