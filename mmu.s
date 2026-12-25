.section .text, "ax"
.balign 4
.global enable_mmu
.type enable_mmu, %function
.global use_table
.type use_table, %function
.global forget_space
.type forget_space, %function
.global publish_code
.type publish_code, %function

// enable_mmu(tabela, mair, tcr, início, fim)
//
// Liga a memória virtual e as caches. As tabelas são construídas em Rust; aqui
// fica só a parte em que a ordem de cada instrução conta. O código que está a
// correr tem de estar mapeado no mesmo endereço, senão a instrução a seguir a
// ligar a MMU já não existe.
enable_mmu:
    // [início, fim) foi escrito com as caches desligadas. Se alguma ainda tiver
    // uma cópia antiga dessa zona, deitá-la fora antes de as passar a usar.
    mrs x5, ctr_el0
    ubfx x5, x5, #16, #4            // log2 da linha de cache, em palavras de 4 bytes.
    mov x6, #4
    lsl x6, x6, x5                  // Tamanho da linha em bytes.
    sub x7, x6, #1
    bic x3, x3, x7
.Linvalidate:
    dc ivac, x3
    add x3, x3, x6
    cmp x3, x4
    b.lo .Linvalidate
    dsb sy

    msr mair_el1, x1                // Que tipos de memória existem.
    msr tcr_el1, x2                 // Tamanho dos endereços e das páginas.
    msr ttbr0_el1, x0               // Onde começa a tabela.
    isb
    tlbi vmalle1                    // Esquecer traduções e instruções antigas.
    ic iallu
    dsb nsh
    isb

    mrs x5, sctlr_el1
    mov x6, #0x1005                 // M (MMU), C (cache de dados), I (de instruções).
    movk x6, #0x8, lsl #16          // WXN: o que se pode escrever não se executa.
    orr x5, x5, x6
    msr sctlr_el1, x5
    isb                             // A partir daqui todos os endereços são traduzidos.
    ret

// use_table(ttbr0)
//
// Muda de espaço de endereços. O número dele (ASID) vai nos bits de cima, por
// isso as traduções dos outros espaços podem ficar guardadas. O kernel está nos
// mesmos endereços em todos.
use_table:
    msr ttbr0_el1, x0
    isb
    ret

// forget_space(asid): esquece todas as traduções deste espaço.
forget_space:
    dsb ishst
    lsl x0, x0, #48
    tlbi aside1is, x0               // Em todos os CPUs.
    dsb ish
    isb
    ret

// publish_code(início, fim)
//
// O que se escreveu como dados vai ser executado. Passar as linhas da cache de
// dados para onde a de instruções as vá buscar, e deitar fora as antigas desta.
publish_code:
    mrs x2, ctr_el0
    ubfx x2, x2, #16, #4
    mov x3, #4
    lsl x3, x3, x2                  // Tamanho da linha em bytes.
    sub x4, x3, #1
    bic x0, x0, x4
.Lclean:
    dc cvau, x0
    add x0, x0, x3
    cmp x0, x1
    b.lo .Lclean
    dsb ish
    ic ialluis                      // Em todos: o programa pode mudar de CPU.
    dsb ish
    isb
    ret
