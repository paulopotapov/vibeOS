.section .text, "ax"
.balign 4
.global take_lock
.type take_lock, %function
.global release_lock
.type release_lock, %function
.global call_firmware
.type call_firmware, %function
.global cpu_entry
.type cpu_entry, %function

// take_lock(cadeado, valor): espera que o cadeado esteja a zero e põe lá o valor.
//
// LDAXR lê e fica de olho no endereço; STXR só escreve se mais ninguém lhe mexeu
// entretanto. Enquanto está fechado, WFE deixa o CPU a descansar: a escrita de quem o
// abre acorda-o. O "A" e o "L" (acquire, release) impedem que o que se faz com o
// cadeado na mão pareça, visto dos outros CPUs, ter acontecido fora dele.
take_lock:
    sevl                            // O primeiro WFE não espera por nada.
.Lwait:
    wfe
.Ltry:
    ldaxr w2, [x0]
    cbnz w2, .Lwait
    stxr w2, w1, [x0]
    cbnz w2, .Ltry
    ret

// release_lock(cadeado)
release_lock:
    stlr wzr, [x0]
    ret

// call_firmware(função, a, b, c, usa_smc): um pedido PSCI. É o firmware, ou a VM por
// ele, que liga os outros CPUs.
call_firmware:
    cbnz x4, .Lsmc
    hvc #0
    ret
.Lsmc:
    smc #0
    ret

// Onde começa cada um dos outros CPUs, com a MMU e as caches desligadas. x0 aponta
// para o que o CPU 0 lhe deixou escrito (Start, em src/cpus.rs):
//  0: MAIR; 8: TCR; 16: TTBR0; 24: SCTLR; 32: topo da pilha; 40: função Rust.
cpu_entry:
    msr daifset, #0xf
    mov x9, x0
    mrs x1, CurrentEL
    cmp x1, #0x8                    // Como em boot.s: de EL2 desce-se para EL1h.
    b.ne .Lin_el1
    movz x2, #0x8000, lsl #16
    msr hcr_el2, x2
    msr cptr_el2, xzr
    mov x2, #3
    msr cnthctl_el2, x2
    msr cntvoff_el2, xzr
    mov x2, #0x3c5
    msr spsr_el2, x2
    adr x2, .Lin_el1
    msr elr_el2, x2
    eret
.Lin_el1:
    mrs x2, cpacr_el1
    orr x2, x2, #(3 << 20)
    msr cpacr_el1, x2

    ldp x1, x2, [x9]
    ldp x3, x4, [x9, #16]
    ldp x5, x6, [x9, #32]
    msr mair_el1, x1
    msr tcr_el1, x2
    msr ttbr0_el1, x3
    isb
    tlbi vmalle1
    ic iallu
    dsb nsh
    isb
    msr sctlr_el1, x4               // As mesmas regras do CPU 0. O código está mapeado
    isb                             // no próprio endereço, por isso continua aqui.
    mov sp, x5
    adrp x2, exception_vectors
    add x2, x2, :lo12:exception_vectors
    msr vbar_el1, x2
    isb
    msr daifclr, #5
    mov x29, xzr
    mov x30, xzr
    br x6
