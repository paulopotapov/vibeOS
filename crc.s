.section .text, "ax"
.balign 4
.arch_extension crc
.global crc32_update
.type crc32_update, %function

// crc32_update(soma, dados, quantos): a soma de controlo dos .zip e das PNG, oito bytes de
// cada vez com a instrução que o processador tem para isto. Quem chama trata de trocar os
// bits no princípio e no fim.
crc32_update:
    subs x2, x2, #8
    b.lo .Lcrc_rest
.Lcrc_eight:
    ldr x3, [x1], #8
    crc32x w0, w0, x3
    subs x2, x2, #8
    b.hs .Lcrc_eight
.Lcrc_rest:
    // Faltam entre 0 e 7: os três bits de baixo dizem quais.
    tbz x2, #2, .Lcrc_two
    ldr w3, [x1], #4
    crc32w w0, w0, w3
.Lcrc_two:
    tbz x2, #1, .Lcrc_one
    ldrh w3, [x1], #2
    crc32h w0, w0, w3
.Lcrc_one:
    tbz x2, #0, .Lcrc_done
    ldrb w3, [x1]
    crc32b w0, w0, w3
.Lcrc_done:
    ret
.size crc32_update, . - crc32_update
