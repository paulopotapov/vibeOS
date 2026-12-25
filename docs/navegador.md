# O navegador do vibeOS

O navegador abre páginas da internet, como o Chrome ou o Safari, mas foi feito todo aqui, de raiz. E tem uma coisa que os outros não têm: foi pensado para ser usado por pessoas **e** por uma IA, ao mesmo tempo e na mesma janela.

Uma IA não vê uma página como nós. Precisa de a ler em texto, de saber em que coisas pode carregar e de saber se o que fez resultou. É isso que está explicado aqui. A IA ainda não vive no vibeOS, mas tudo isto já funciona, e podes ser tu a usá-lo.

![O navegador com os números à vista, ao lado do terminal](imagens/navegador-numeros.png)

## Experimentar já, sem internet

O vibeOS traz uma loja a fingir. Abre o Terminal e escreve:

```
abrir /exemplos/loja.html
ler
clicar 3
```

O navegador abre-se ao lado do terminal, e vês cada coisa a acontecer na página à medida que a pedes.

## Ler a página em texto limpo

`ler` mostra a página só com o que interessa: o título, os textos e as coisas que se podem usar. Fica de fora o que não se vê, como os programas da página.

```
PÁGINA: Loja de ténis
ENDEREÇO: /exemplos/loja.html

# Loja de ténis

[campo 1] Procurar: (vazio)

Tamanho: [escolha 2]: "39" (37, 38, 39, 40, 41)

- Ténis azuis, 49,90 euros [botão 3] Juntar ao carrinho
- Chinelos, 12,50 euros [botão 6] Juntar ao carrinho

[link 7] Ver o carrinho (0)
```

A janela não muda: a pessoa continua a ver a página normal. Se quiseres levar este texto para outro lado, carrega na página com o botão direito e escolhe "Copiar em texto limpo, para uma IA".

O que está escrito num campo de palavra-passe nunca aparece: diz só `(escondido)`.

## Os números

Cada botão, ligação e campo tem um número. É por ele que se diz em que se quer mexer.

- Normalmente estão escondidos. `Ctrl+N` mostra-os por cima da página, e outra vez esconde-os. Também dá no botão direito, ou com `numeros` no terminal.
- Enquanto estás numa página, um número é sempre da mesma coisa. Se ela desaparecer, o número não passa para outra. Assim ninguém carrega no botão errado por engano.
- Se abrires a página outra vez, a contagem recomeça.

## Os comandos

| Escreves | O que acontece |
| --- | --- |
| `abrir site.com` | abre essa página; se não for um endereço, procura essas palavras |
| `ler` | mostra a página em texto limpo |
| `clicar 3` | carrega na coisa com o número 3 |
| `escrever 1 ténis` | escreve "ténis" no campo 1, no lugar do que lá estava |
| `escrever 2 41` | numa lista de escolhas, escolhe a opção "41" |
| `enviar 1` | é como carregar em Enter nesse campo |
| `voltar` e `avancar` | a página anterior e a seguinte |
| `numeros` | mostra ou esconde os números |

A página anda sozinha até ao sítio certo, e aquilo em que se mexeu fica marcado a amarelo durante um instante. Podes misturar: carregas tu com o rato, escreves um comando, e continuas com o rato.

Também dá para procurar no que a página diz: `ler | find euros` mostra só as linhas com "euros".

## A resposta

Cada comando espera para ver no que deu e responde com a verdade.

![Os comandos e as respostas](imagens/navegador-comandos.png)

**Se abriu uma página**, diz qual:

```
Abriu "Carrinho"
```

**Se a página mudou**, diz o que apareceu (`+`) e o que desapareceu (`-`):

```
Carreguei no botão 3 "Juntar ao carrinho". Mudou na página:
+ [link 8] Ver o carrinho (1)
- [link 7] Ver o carrinho (0)
```

**Se não deu**, diz porquê:

```
falhou: o botão 10 está desligado
falhou: esse site não existe
falhou: não há a opção "50"; há 37, 38, 39, 40, 41
```

Se o clique não fez nada, também o diz. É melhor saber do que ficar a pensar que resultou.

## As cores e a arrumação dos sites

Cada site diz como quer aparecer: as cores, os tamanhos, o que fica ao lado de quê. O navegador segue esses pedidos, e a página fica como quem a fez a pensou.

![Uma página com cores, caixas e um menu](imagens/navegador-cores.png)

Para experimentar sem internet, escreve no terminal:

```
abrir /exemplos/cafe.html
```

É uma página de um café a fingir. Abre o mesmo ficheiro no Editor, muda uma das cores que estão logo ao princípio, guarda, e carrega no `R` do navegador. Assim também dá para fazeres aqui os teus próprios sites.

- Uma página que não peça cor nenhuma aparece simples, com as letras e as cores do vibeOS.
- Se encolheres a janela, as colunas passam para baixo umas das outras, se o site estiver preparado para isso.
- `ler` continua a dar o mesmo texto limpo, seja qual for o aspeto da página.

## O resto do navegador

- **Páginas com programas.** Muitos sites são feitos com programas que correm dentro da página (JavaScript). O vibeOS corre-os com um motor próprio, e páginas feitas com React, Vue ou jQuery funcionam.
- **Imagens**, ligações, tabelas e formulários.
- **Procurar na página**: `Ctrl+F`.
- **Copiar**: escolhe o texto com o rato e `Ctrl+C`.
- **Ficheiros**: o que não é uma página fica guardado em `/transferencias`.
- **Uma página que nunca mais acaba**: `Escape` para-a.

## O que ainda falta

- As coisas que se mexem sozinhas ou mudam quando o rato lhes passa por cima.
- Alguns desenhos e ícones (os que vêm em SVG), e as letras próprias de cada site: aqui usam-se sempre as do vibeOS.
- Vídeo e som dentro das páginas.
- Alguns sites muito grandes ou muito recentes podem não abrir bem.
- O cadeado das páginas seguras foi feito aqui e ninguém de fora o conferiu. Serve para ler e experimentar. **Não o uses com palavras-passe a sério.**
- A IA. Quando houver uma, és tu que decides o que ela pode fazer e que contas pode usar. Essa parte ainda não está feita.
