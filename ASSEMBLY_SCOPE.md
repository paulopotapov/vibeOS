# O papel do Assembly no vibeOS

Quase tudo *pode* ser escrito em Assembly. Esta é a lista das peças em que Assembly ajuda a construir o kernel ARM64 sem prender o resto do sistema a uma linguagem difícil de manter.

| Peça | Estado | Porquê Assembly / quando avançar |
| --- | --- | --- |
| Entrada inicial, modos do processador, pilha e limpeza de `.bss` | Feito em `boot.s` | Antes de existir Rust, alguém tem de preparar o ambiente em que ele corre. |
| Tabela de exceções e gravação dos registos gerais | Feito em `exceptions.s` | O processador salta para endereços e formatos definidos pela arquitetura. `svc #0` já foi testado. As entradas inesperadas passam para uma pilha de crash e mostram o registo. |
| Troca de contexto do kernel | Feito em `context_switch.s` | Muda pilha e registos num ponto de chamada. O escalonador Rust escolhe quem corre. |
| Entrada de IRQ e retorno | Feito em `irq.s` | Preserva registos gerais, SIMD e FP; o tratamento fica em Rust. |
| Estado completo para preempção | Feito em `irq.s` | Guarda também ELR e SPSR na pilha da tarefa interrompida, que assim pode ficar parada e ser retomada mais tarde na instrução exata. |
| Entrada e saída de EL0, chamadas de sistema | Depois de haver processos e proteção de memória | O limite entre aplicações e kernel exige transições de privilégio e validação rigorosa. |
| Arranque dos outros CPUs | Depois de existir estado por CPU | Cada CPU precisará de pilha e dados próprios antes de correr Rust. Hoje os CPUs secundários ficam parados. |
| Ativar MMU, invalidar TLB, barreiras e manutenção de cache | Quando houver tabelas de páginas e dispositivos que precisem disto | São instruções privilegiadas pequenas. A política e a construção das tabelas ficam em Rust. |
| Espera, despertar e chamadas de firmware (WFE/SEV, PSCI) | `WFI` usado em `sleep`; resto mais tarde | Instruções inline pequenas bastam para esperar por uma IRQ. |

O escalonador, alocador de memória, drivers, teclado, terminal, ficheiros, rede, interface gráfica e integração do TSK devem ficar em Rust ou noutra linguagem de nível superior. Aritmética, cópias de memória e locks devem começar com código e primitivas normais da linguagem; só faria sentido substituí-los por Assembly depois de medir um problema real.

## Contrato da troca atual

`init_kernel_context(contexto, topo_da_pilha, função, argumento)` prepara uma tarefa. `switch_kernel_context(atual, próximo)` troca entre tarefas de EL1 que cooperam explicitamente. O contexto ocupa 192 bytes: `x19–x30` em 0–95, `SP` em 96, os 64 bits inferiores de `v8–v15` em 104–167, `FPCR` em 168 e `FPSR` em 176. A pilha tem de estar alinhada a 16 bytes. As funções seguem a convenção de chamadas AAPCS64; os registos voláteis são responsabilidade do chamador.

O escalonador usa esta troca nos dois casos. Quando uma tarefa espera ou cede a vez, chama-a diretamente. Quando é o relógio a obrigar, `irq.s` guarda primeiro o estado completo (800 bytes) na pilha da tarefa interrompida e só depois `irq_dispatch` faz a troca; o resto da reposição acontece quando a tarefa voltar a ser escolhida. Aplicações em EL0 vão precisar ainda de pilhas separadas. O código Assembly deverá mudar apenas no mecanismo; a escolha de qual tarefa executar continuará fora dele.
