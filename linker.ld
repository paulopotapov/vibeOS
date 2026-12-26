OUTPUT_FORMAT("elf64-littleaarch64")
OUTPUT_ARCH(aarch64)
ENTRY(_start)

PHDRS {
    text PT_LOAD FLAGS(5);
    rodata PT_LOAD FLAGS(4);
    data PT_LOAD FLAGS(6);
}

/* Cada secção começa numa página nova: src/paging.rs dá a cada uma só as
   permissões de que precisa. */
SECTIONS {
    /* QEMU virt começa a RAM em 0x40000000. Reservamos o primeiro MiB para o DTB. */
    . = 0x40100000;
    __image_start = .;

    .text : ALIGN(4096) {
        KEEP(*(.text.boot))
        KEEP(*(.text.vectors))
        *(.text .text.*)
    } :text

    .rodata : ALIGN(4096) {
        __rodata_start = .;
        *(.rodata .rodata.*)
    } :rodata

    .data : ALIGN(4096) {
        __data_start = .;
        *(.data .data.*)
    } :data

    .bss (NOLOAD) : ALIGN(4096) {
        __bss_start = .;
        *(.bss .bss.* COMMON)
        . = ALIGN(16);
        __bss_end = .;
        /* Uma pilha só para crashes por CPU, até oito, depois uma página que ninguém pode tocar, depois
           a pilha principal. Se esta transbordar, bate na página do meio. */
        . = ALIGN(4096);
        . += 128K;
        __crash_stack_top = .;
        __stack_guard = .;
        . += 4K;
        __stack_bottom = .;
        . += 64K;
        __stack_top = .;
    } :data
    __image_end = .;
}
