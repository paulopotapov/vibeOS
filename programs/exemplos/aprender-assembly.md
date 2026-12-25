# Aprender Assembly

Isto é o que o processador percebe mesmo: cada linha é uma instrução, e ele faz uma de cada vez. Carrega em **Correr** e vê o que aparece por baixo. Depois muda qualquer coisa. Se estragares algo, ninguém se magoa.

## 1. Registos

O processador tem 31 gavetas para números, de `x0` a `x30`. `mov` põe um número numa gaveta. `brk #1` não é para o programa: mostra-te o que está nelas nesse momento.

```asm
mov x0, #6
mov x1, #7
mul x2, x0, x1      // x2 = x0 vezes x1
brk #1
add x2, x2, #100
brk #1
ret                 // acabou
```

- [ ] Troca `mul` por `sub`
- [ ] Usa `x5` em vez de `x2`

## 2. Saltos

Um nome com dois pontos marca um sítio. `cmp` compara, e o salto a seguir só se faz se a comparação tiver dado o que ele quer: `b.eq` igual, `b.ne` diferente, `b.lt` menor, `b.le` menor ou igual, `b.gt` maior, `b.ge` maior ou igual. `b` sozinho salta sempre.

```asm
        mov x0, #0          // a soma
        mov x1, #1          // o número
outra:  add x0, x0, x1
        add x1, x1, #1
        cmp x1, #100
        b.le outra
        brk #1              // x0 é a soma de 1 a 100
        ret
```

- [ ] Soma só os números pares
- [ ] Em vez de somar, multiplica de 1 a 10

## 3. Falar com o vibeOS

O processador não sabe o que é um ecrã. Quem sabe é o sistema, e pede-se-lhe com `svc #0`: em `x8` vai o que se quer, e em `x0`, `x1` e por aí fora o resto. `WRITE` mostra um texto: quer saber onde ele está e quantos bytes tem.

```asm
        .text
        ldr x0, =texto
        mov x1, #tamanho
        mov x8, #WRITE
        svc #0
        ret

        .data
texto:  .ascii "Olá do fundo da máquina!\n"
        .equ tamanho, . - texto
```

- [ ] Mostra o teu nome

## 4. Memória

As gavetas são poucas, por isso o resto fica na memória. `ldr` lê de lá e `str` escreve; entre parênteses retos vai o endereço. `[x1], #8` quer dizer: usa este endereço, e depois soma-lhe 8, para ficar no número seguinte.

```asm
        .text
        ldr x1, =notas
        ldr x2, =fim
        mov x0, #0
soma:   ldr x3, [x1], #8
        add x0, x0, x3
        cmp x1, x2
        b.lo soma
        brk #1              // x0 é a soma, x3 a última nota
        ret

        .data
notas:  .quad 15, 18, 12, 9
fim:
```

- [ ] Junta mais notas
- [ ] Descobre a maior: `csel x0, x3, x0, gt` escolhe `x3` se a última comparação deu maior

## 5. Quando corre mal

Este mexe onde não deve. O vibeOS para-o e diz a linha, e o que estava em cada registo. No resto do sistema não acontece nada.

```asm
mov x5, #1234
ldr x0, [x5]
ret
```

- [ ] Põe `brk #0` no lugar de `ldr`: para sempre ali

## 6. Devagar, linha a linha

Abre [bola.s](/exemplos/bola.s) no Editor e carrega em Ctrl+P, ou no botão **Uma linha**, várias vezes. O programa só faz a linha verde quando carregas, e à direita vês as gavetas a mudar. É a melhor maneira de perceber um programa, ou porque é que ele não faz o que querias.

- [ ] Clica no número da linha do primeiro `bl anda` e depois em **Continuar**: a bola só dá um passo de cada vez

## E agora?

Em [bola.s](/exemplos/bola.s) está uma janela com uma bola aos saltos, em [raquete.s](/exemplos/raquete.s) um jogo inteiro, e em [assembly.md](/exemplos/assembly.md) está tudo o que se pode usar. Escreve o teu no Editor, com um nome acabado em `.s`, e carrega em Ctrl+R.
