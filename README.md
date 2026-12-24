# vibeOS

vibeOS é o projeto da potapov.AI para construir um sistema operativo de raiz, pensado para pessoas que programam com agentes de IA.

## Estado atual

O kernel para **ARM64 na máquina virtual `virt` do QEMU** arranca em Assembly e entra em Rust. O primeiro `boot.s`, que continha apenas `b .`, permanece no histórico Git.

- `boot.s` deixa só o CPU 0 continuar, bloqueia interrupções durante o arranque, entra em EL1 se necessário, permite FP/SIMD, limpa `.bss`, prepara a pilha e chama `kernel_main` com o endereço do DTB em `x0`.
- `exceptions.s` instala a tabela de exceções de EL1. Um `svc` guarda os registos gerais, chama `exception_dispatch` em Rust e regressa com `eret`. Qualquer exceção que o kernel não saiba resolver (memória inválida, pilha estragada, FIQ, SError, EL0) muda para uma pilha própria e chama `crash_dispatch`, que mostra o registo antes de parar. Um ciclo infinito ou uma pilha que transborda para memória válida não geram exceção e ainda não são detetados.
- `irq.s` preserva os registos gerais, SIMD e FP quando chega uma IRQ. `src/interrupts.rs` configura o GICv2 e o temporizador virtual para gerar 100 interrupções por segundo. `ticks` mostra quantas chegaram; `sleep <ms>` espera sem ocupar o CPU.
- `src/scheduler.rs` escolhe em rotação entre o terminal e duas tarefas Rust, cada uma com a sua pilha. O comando `tasks` mostra o progresso de ambas e o número de trocas. As tarefas cedem a vez explicitamente; a IRQ não força uma troca.
- `src/memory.rs` gere uma arena estática de 64 KiB. Reserva regiões alinhadas sem sobreposição e conta os bytes usados. Ainda não liberta memória nem gere toda a RAM da VM.
- `src/terminal.rs` comunica com a porta série PL011 da VM, mostra texto, lê linhas e trata Backspace.
- `src/clock.rs` lê o contador virtual ARM64 para medir o tempo decorrido desde o arranque. O contador avança mesmo quando o terminal espera por uma linha.
- `src/log.rs` guarda os últimos 64 acontecimentos em memória fixa: a hora, o que correu, se deu certo e, se falhou, o nome do erro e a razão. `log` mostra-os. Se o kernel parar por um erro, mostra sozinho os últimos 10; um comando que ficou a meio aparece como `NAO ACABOU`. O registo perde-se ao desligar a VM.
- `src/main.rs` testa uma chamada `svc #0`, a reserva de memória e apresenta um prompt com `help`, `log`, `mem`, `uptime`, `ticks`, `tasks`, `sleep <ms>` e `echo <texto>`. Exceções síncronas inesperadas mostram os registos de diagnóstico ESR e ELR e o fim do registo.
- `context_switch.s` contém a troca cooperativa de contexto do kernel, usada agora pelo escalonador Rust. `demo_kernel.s` continua disponível como demonstração anterior com `make smoke-asm`.
- `linker.ld` coloca a imagem em RAM a partir de `0x40100000` e reserva uma pilha de 64 KiB.

Isto **ainda não é um sistema operativo utilizável**. Só a IRQ do temporizador está habilitada; o escalonador é cooperativo e ainda não há preempção, memória virtual, teclado físico, interface gráfica ou aplicações. `uptime` mostra tempo decorrido, não a data e hora do calendário. O terminal funciona pela porta série da VM. Os endereços da UART e do GIC estão fixos para esta configuração do QEMU; o DTB já chega ao kernel, mas ainda não é interpretado para descobrir dispositivos.

Ver [O papel do Assembly](ASSEMBLY_SCOPE.md) para as peças que vale a pena manter nesta linguagem e o momento certo de acrescentar as próximas.

## Construir e testar

Requer `clang`, Rust com o alvo `aarch64-unknown-none`, `make` e `qemu-system-aarch64`.

```sh
rustup target add aarch64-unknown-none
make
make run
```

Na VM, escreve `help`, `log`, `mem`, `uptime`, `ticks`, `tasks`, `sleep 500` ou `echo ola` e carrega Enter. Usa `Ctrl+C` para sair. A configuração tem quatro CPUs e 128 MiB de RAM; o controlador de interrupções é GICv2.

```sh
make smoke       # arranque, memória, terminal, IRQ e tarefas Rust
make smoke-log   # erros com nome, registo e o que aparece num crash
make smoke-asm   # demonstração anterior: SVC e duas tarefas cooperativas
```

Os testes correm com a virtualização ARM desligada e ligada. A imagem principal fica em `build/vibeos.elf`; a demonstração antiga em `build/vibeos-asm.elf`.

O TSK e o Tsuki Code vivem no repositório [potapov.AI](https://github.com/paulopotapov/potapov.AI).
