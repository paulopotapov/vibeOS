# Assembly no vibeOS

É Assembly de ARM64, escrito como o clang o lê. Um ficheiro acabado em `.s` corre-se no Editor com Ctrl+R ou, no terminal, pelo nome. O Editor mostra a vermelho a linha onde há um erro enquanto escreves. Para fazer dele um programa que já não precisa do ficheiro:

    asm -o jogo jogo.s
    ./jogo

O programa começa em `_start`, em `main` ou, se não houver nenhum, na primeira instrução. Acaba com `ret` ou com o pedido `EXIT`. Atenção: um `bl` estraga o `x30`, que é de onde o `ret` tira o caminho de volta.

## Ver o que se passa

- `brk #1` mostra os registos que não estão a zero, e continua. O Editor mostra-os ao lado da linha.
- `brk #0` para o programa ali.
- Se ele rebentar, aparece a linha, a razão e os registos.
- Ctrl+T mostra em que linhas se gasta o tempo.

## Registos

- `x0` a `x30`: 64 bits. `w0` é a metade de baixo do `x0`.
- `sp`: a pilha. Tem de ser sempre múltiplo de 16.
- `xzr`: lê-se sempre zero.
- `d0` a `d31`: números com vírgula. `s0` é igual, com metade do tamanho.

Numa função tua faz como toda a gente: o que lhe dão vem em `x0`, `x1`..., a resposta sai em `x0`, pode estragar até ao `x18`, e do `x19` ao `x30` deixa como estava. Um pedido ao vibeOS só muda o `x0`.

    funcao: stp x19, x30, [sp, #-16]!   // guarda-os na pilha
            ...
            ldp x19, x30, [sp], #16     // e repõe-os
            ret

## Pedir coisas ao vibeOS

O pedido vai em `x8`, o resto a partir de `x0`, e depois `svc #0`. A resposta vem em `x0`; se for um número negativo, correu mal. Estes nomes já vêm feitos:

    EXIT           código
    WRITE          texto, tamanho
    READ_LINE      destino, espaço, pergunta, tamanho    devolve o tamanho
    ARGUMENTS      destino, espaço                       o que se escreveu a seguir ao nome
    SLEEP          milissegundos
    TIME           devolve os milissegundos desde que se ligou
    DATE           devolve os segundos desde 1970
    RANDOM         devolve um número ao acaso
    MEMORY         bytes                                 devolve onde fica
    FILE_READ      nome, tamanho, destino, espaço        devolve o tamanho do ficheiro
    FILE_WRITE     nome, tamanho, dados, tamanho
    WINDOW_OPEN    título, tamanho, largura, altura
    WINDOW_TITLE   título, tamanho
    WINDOW_EVENT   milissegundos a esperar               devolve o que aconteceu, ou zero
    WINDOW_SHOW    mostra o que se desenhou
    DRAW           forma, sítio, tamanho, cor, dados, quantos

O sítio leva o x nos 32 bits de baixo e o y nos de cima, e o tamanho a largura e a altura. As cores são 0xRRGGBB.

    FILL           retângulo
    ROUNDED        retângulo de cantos redondos
    CIRCLE         o sítio é o centro e a largura é o raio
    LINE           do sítio até ao ponto que vai no tamanho
    TEXT           os dados são o texto; a altura é a das letras, e com 1 na largura são grossas
    PIXELS         os dados são as cores, 32 bits cada uma, linha a linha

O que aconteceu na janela vem num só número: o quê a partir do bit 56, `a` a partir do 28 e `b` nos 28 de baixo.

    EVENT_KEY      a: a letra, ou KEY_UP, KEY_ENTER, KEY_ESCAPE...
    EVENT_LIFT     a: a tecla que se largou
    EVENT_PRESS    a: x, b: y; também EVENT_DRAG e EVENT_RELEASE
    EVENT_CLOSE    carregaram na cruz

## O que não são instruções

    .text, .data, .bss           onde vai o que se segue: código, valores, só zeros
    .equ nome, conta             um nome para um número
    .ascii "texto"               letras; \n muda de linha. .asciz põe um zero no fim
    .byte .hword .word .quad     números de 1, 2, 4 e 8 bytes
    .double .float               números com vírgula
    .space 100                   tantos bytes a zeros
    .balign 16                   salta até um múltiplo de 16
    1:                           um sítio sem nome: 1b é o de trás, 1f o da frente
    ldr x0, =conta               um número grande, ou onde fica um nome

Faltam os registos `v` e `q` (várias contas ao mesmo tempo).
