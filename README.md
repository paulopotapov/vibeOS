# vibeOS

vibeOS é o projeto da potapov.AI para construir um sistema operativo de raiz, pensado para pessoas que programam com agentes de IA.

## Estado atual

Este é o primeiro arranque para **ARM64 na máquina virtual `virt` do QEMU**. O primeiro `boot.s`, que continha apenas `b .`, permanece no histórico Git.

- `boot.s` deixa só o CPU 0 continuar, bloqueia interrupções, entra em EL1 se necessário, permite FP/SIMD, limpa `.bss`, prepara a pilha e chama `kernel_main` com o endereço do DTB em `x0`.
- `exceptions.s` instala a tabela de exceções de EL1. A entrada síncrona guarda os registos gerais, chama `exception_dispatch` e regressa com `eret`.
- `linker.ld` coloca a imagem em RAM a partir de `0x40100000` e reserva uma pilha de 64 KiB.
- `demo_kernel.s` é apenas a demonstração provisória: envia `vibeOS`, executa `svc #0` e confirma o regresso com `SVC OK`. O futuro kernel em Rust substituirá este ficheiro e fornecerá `kernel_main` e `exception_dispatch`.

Isto **ainda não é um sistema operativo utilizável**. As interrupções continuam bloqueadas; só a chamada síncrona `svc #0` é tratada. Não há gestor de memória, teclado, tarefas ou aplicações. O endereço da UART da demonstração está fixo para esta configuração do QEMU; um kernel real terá de ler o device tree para descobrir os dispositivos. Esta entrada guarda os registos gerais, mas ainda não preserva estado FP/SIMD para troca de tarefas.

## Construir e testar

Requer `clang`, Rust (para `rust-lld`), `make` e `qemu-system-aarch64`.

```sh
make
make run
make smoke
```

A imagem ELF fica em `build/vibeos.elf`. A VM escreve `vibeOS` e `SVC OK` no terminal e fica parada; usa `Ctrl+C` para sair. A configuração de teste tem quatro CPUs e 128 MiB de RAM.

`make smoke` confirma automaticamente a saída com a virtualização ARM desligada e ligada. Ambos os modos foram verificados no QEMU 11.2.0.

O TSK e o Tsuki Code vivem no repositório [potapov.AI](https://github.com/paulopotapov/potapov.AI).
