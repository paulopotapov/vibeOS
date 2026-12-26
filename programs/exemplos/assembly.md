# Assembly no vibeOS

É Assembly de ARM64, escrito como o clang o lê. Um ficheiro acabado em `.s` corre-se no Editor com Ctrl+R ou, no terminal, pelo nome. O Editor mostra a vermelho a linha onde há um erro enquanto escreves. Para fazer dele um programa que já não precisa do ficheiro:

    asm -o jogo jogo.s
    ./jogo

O programa começa em `_start`, em `main` ou, se não houver nenhum, na primeira instrução. Acaba com `ret` ou com o pedido `EXIT`. Atenção: um `bl` estraga o `x30`, que é de onde o `ret` tira o caminho de volta.

## A escrever

- Em baixo, o Editor diz em português o que faz a linha onde está o cursor, com os nomes que lá puseste: em `b.le conta`, depois de `cmp x19, #5`, diz "se x19 <= 5, salta para conta".
- Enquanto escreves aparecem as instruções, os nomes do teu programa, as macros e os pedidos ao vibeOS que começam por essas letras, cada um com um exemplo. As setas escolhem e **Tab** completa.
- O comentário que puseres por cima de uma função ou de uma macro aparece ao lado do nome dela.
- **Ctrl+B** em cima de um nome vai ter com o sítio onde o escreveste, mesmo que seja noutro ficheiro, e num `1b` ou `1f` com esse 1. Ctrl+Shift+B volta. Em cima de uma instrução, explica-a.

## Ver o que se passa

- **Ctrl+P** corre uma linha de cada vez: à direita estão os registos, com os que mudaram a amarelo, e ao lado de cada linha o que ela fez. Com um programa já a correr, para-o onde estiver.
- Ctrl+Shift+P faz o mesmo sem entrar nas funções que a linha chamar.
- Um clique no número de uma linha marca-a, e o programa para sempre que lá chegar. Ctrl+R deixa-o seguir, e Ctrl+K leva-o até à linha onde está o cursor.
- `brk #1` mostra os registos que não estão a zero, e continua. O Editor mostra-os ao lado da linha.
- `brk #0` para o programa ali.
- Se ele rebentar, aparece a linha, a razão e os registos.
- Ctrl+T mostra em que linhas se gasta o tempo.

## Registos

- `x0` a `x30`: 64 bits. `w0` é a metade de baixo do `x0`.
- `sp`: a pilha. Tem de ser sempre múltiplo de 16.
- `xzr`: lê-se sempre zero.
- `d0` a `d31`: números com vírgula. `s0` é igual, com metade do tamanho.
- `v0` a `v31`: os mesmos `d`, mas inteiros, com 128 bits. Levam vários números e fazem-lhes a mesma conta de uma vez. O ponto diz quantos são e de que tamanho: `v0.4s` são 4 de 32 bits, `v0.16b` são 16 bytes, `v0.8h` são 8 de 16 bits, `v0.2d` são 2 de 64. `v0.s[1]` é só o segundo. Para ler e guardar um inteiro chama-se `q0`.

Numa função tua faz como toda a gente: o que lhe dão vem em `x0`, `x1`..., a resposta sai em `x0`, pode estragar até ao `x18`, e do `x19` ao `x30` deixa como estava. Um pedido ao vibeOS só muda o `x0`.

    funcao: stp x19, x30, [sp, #-16]!   // guarda-os na pilha
            ...
            ldp x19, x30, [sp], #16     // e repõe-os
            ret

## Várias contas de uma vez

    ldr q0, [x0]                    // 4 números de 32 bits
    ldr q1, [x1]
    add v2.4s, v0.4s, v1.4s         // 4 somas
    fmul v3.4s, v3.4s, v4.s[0]      // com vírgula, e todos vezes o mesmo número
    uqadd v5.16b, v5.16b, v6.16b    // 16 somas de bytes que não passam de 255
    addv s7, v2.4s                  // soma os 4 e fica com um só
    st4 {v0.16b-v3.16b}, [x2], #64  // guarda um byte de cada registo à vez

O Editor completa estas instruções e explica-as como às outras. `fogo.s` é um fogo com 130 mil pontos feito assim.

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
    .equ nome, conta             um nome para um número; também se pode escrever nome = conta
    .ascii "texto"               letras; \n muda de linha. .asciz põe um zero no fim
    .byte .hword .word .quad     números de 1, 2, 4 e 8 bytes
    .double .float               números com vírgula
    .space 100                   tantos bytes a zeros
    .balign 16                   salta até um múltiplo de 16
    1:                           um sítio sem nome: 1b é o de trás, 1f o da frente
    ldr x0, =conta               um número grande, ou onde fica um nome

Um nome de `.equ` ou de `=` pode mudar pelo programa abaixo; cada linha usa o valor que ele tinha ali.

## Escrever menos

    contador .req x19            um nome teu para um registo
    .include "ajuda.s"           junta outro ficheiro, como se estivesse escrito aqui
    .incbin "dados.bin"          o mesmo com um ficheiro qualquer, byte a byte
    .rept 10 ... .endr           repete estas linhas
    .irp r, x19, x20 ... .endr   repete-as com \r a valer uma coisa de cada vez
    .if CONTA ... .else ... .endif     só monta um dos lados

Uma macro é um nome para várias linhas. Os valores que lhe dás entram onde está a barra, e `\@` é um número diferente de cada vez que se usa, para dar nomes que não se repetem:

    .macro soma3 onde, a, b, c=0
            add \onde, \a, \b
            add \onde, \onde, #\c
    .endm

            soma3 x0, x1, x2, 5

Se houver um erro lá dentro, fica a vermelho a linha onde a usaste, e a mensagem diz de que linha da macro vem.

`ajuda.s` tem macros para o mais comum: `escreve`, `janela`, `forma`, `texto`, `numero`, `evento`, `toca`... `raquete.s` é um jogo feito com elas.
