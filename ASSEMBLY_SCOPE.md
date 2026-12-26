# O papel do Assembly no vibeOS

Quase tudo *pode* ser escrito em Assembly. Esta é a lista das peças em que Assembly ajuda a construir o kernel ARM64 sem prender o resto do sistema a uma linguagem difícil de manter.

| Peça | Estado | Porquê Assembly / quando avançar |
| --- | --- | --- |
| Entrada inicial, modos do processador, pilha e limpeza de `.bss` | Feito em `boot.s` | Antes de existir Rust, alguém tem de preparar o ambiente em que ele corre. |
| Tabela de exceções e gravação dos registos gerais | Feito em `exceptions.s` | O processador salta para endereços e formatos definidos pela arquitetura. `svc #0` já foi testado. As entradas inesperadas passam para uma pilha de crash e mostram o registo. |
| Troca de contexto do kernel | Feito em `context_switch.s` | Muda pilha e registos num ponto de chamada. O escalonador Rust escolhe quem corre. |
| Entrada de IRQ e retorno | Feito em `irq.s` | Preserva registos gerais, SIMD e FP; o tratamento fica em Rust. |
| Estado completo para preempção | Feito em `irq.s` | Guarda também ELR e SPSR na pilha da tarefa interrompida, que assim pode ficar parada e ser retomada mais tarde na instrução exata. |
| Entrada e saída de EL0, chamadas de sistema | Feito em `irq.s`; os pedidos são tratados em Rust, em `syscalls.rs` | O limite entre aplicações e kernel exige transições de privilégio e validação rigorosa. |
| Arranque dos outros CPUs e cadeado do kernel | Feito em `cpus.s` | Cada CPU começa sem MMU nem pilha, tal como o primeiro. O cadeado usa LDAXR/STXR e WFE para os outros esperarem a descansar. |
| Mistura do som | Feito em `sound.s` | Não é obrigatório: está aqui só por rapidez. As instruções NEON somam oito amostras de cada vez e cortam sozinhas o que passa do máximo. As notas são feitas em Rust. |
| Misturar imagens com transparência | Feito em `canvas.s` | Também só por rapidez: um jogo pinta muitas imagens em cada volta. As instruções NEON fazem oito pontos de cada vez. |
| Cifra AES-GCM | Feito em `aes.s` | As instruções AESE e PMULL demoram sempre o mesmo. Feito com tabelas, em Rust, o tempo de cada conta podia deixar adivinhar a chave. Só se usa se o processador as tiver. |
| Ativar a MMU, invalidar TLB, barreiras | Feito em `mmu.s` e em instruções inline | São instruções privilegiadas pequenas. A construção das tabelas fica em Rust, em `paging.rs`. |
| Espera, despertar e chamadas de firmware (WFE/SEV, PSCI) | Feito em `cpus.s` e em instruções inline | O firmware (PSCI) liga os outros CPUs; um CPU sem trabalho dorme com `WFI`. |

O escalonador, alocador de memória, drivers, teclado, terminal, ficheiros, rede, interface gráfica e integração do TSK ficam ou devem ficar em Rust ou noutra linguagem de nível superior. Aritmética e cópias de memória devem começar com código e primitivas normais da linguagem; só faria sentido substituí-los por Assembly depois de medir um problema real.

## Contrato da troca atual

`init_kernel_context(contexto, topo_da_pilha, função, argumento)` prepara uma tarefa. `switch_kernel_context(atual, próximo)` troca entre tarefas de EL1 que cooperam explicitamente. O contexto ocupa 192 bytes: `x19–x30` em 0–95, `SP` em 96, os 64 bits inferiores de `v8–v15` em 104–167, `FPCR` em 168 e `FPSR` em 176. A pilha tem de estar alinhada a 16 bytes. As funções seguem a convenção de chamadas AAPCS64; os registos voláteis são responsabilidade do chamador.

O escalonador usa esta troca nos dois casos. Quando uma tarefa espera ou cede a vez, chama-a diretamente. Quando é o relógio a obrigar, `irq.s` guarda primeiro o estado completo (800 bytes) na pilha da tarefa interrompida e só depois `irq_dispatch` faz a troca; o resto da reposição acontece quando a tarefa voltar a ser escolhida. Um programa em EL0 tem duas pilhas: a dele, e a da sua tarefa no kernel, onde se guarda o estado dele. O código Assembly deverá mudar apenas no mecanismo; a escolha de qual tarefa executar continuará fora dele.
