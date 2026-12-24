OUTPUT_FORMAT("elf64-littleaarch64")
OUTPUT_ARCH(aarch64)
ENTRY(_start)

PHDRS {
    text PT_LOAD FLAGS(5);
    data PT_LOAD FLAGS(6);
}

SECTIONS {
    /* QEMU virt começa a RAM em 0x40000000. Reservamos o primeiro MiB para o DTB. */
    . = 0x40100000;

    .text : ALIGN(4096) {
        KEEP(*(.text.boot))
        KEEP(*(.text.vectors))
        *(.text .text.*)
    } :text

    .rodata : ALIGN(4096) {
        *(.rodata .rodata.*)
    } :text

    .data : ALIGN(4096) {
        *(.data .data.*)
    } :data

    .bss (NOLOAD) : ALIGN(4096) {
        __bss_start = .;
        *(.bss .bss.* COMMON)
        . = ALIGN(16);
        __bss_end = .;
        /* Pilha só para crashes. Fica por baixo da principal: se esta
           transbordar, estraga primeiro esta zona e não os dados do kernel. */
        . += 16K;
        __crash_stack_top = .;
        __stack_bottom = .;
        . += 64K;
        __stack_top = .;
    } :data
}
