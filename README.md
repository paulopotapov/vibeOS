# vibeOS

vibeOS é o projeto da potapov.AI para construir um sistema operativo de raiz, pensado para pessoas que programam com agentes de IA.

## Estado atual

O ficheiro `boot.s` contém a primeira instrução ARM64: um salto para a própria instrução. É uma experiência inicial em Assembly, **não é ainda um bootloader nem um sistema operativo que arranque numa VM**.

Para confirmar que o ficheiro produz um objeto ELF AArch64:

```sh
clang -target aarch64-unknown-none-elf -c boot.s -o boot.o
llvm-objdump -d boot.o
```

A próxima etapa é definir uma plataforma de arranque e produzir uma imagem executável para testar numa VM. O TSK e o Tsuki Code vivem no repositório [potapov.AI](https://github.com/paulopotapov/potapov.AI).
