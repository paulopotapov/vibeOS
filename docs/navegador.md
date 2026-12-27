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

## Pré-visualizar um projeto local

No terminal do vibeOS, abre um ficheiro com `open editor /projeto/index.html`. No Editor, carrega em **Pré-visualizar** ou usa **Ctrl+R**. A janela do navegador mostra a página guardada e atualiza-a quando guardares novas alterações, incluindo o CSS e os scripts dentro da mesma pasta do projeto.

Num ficheiro como `pagina.css`, **Ctrl+Shift+R** procura um `index.html` ao lado. Se estiveres a editar o HTML, também podes usar esse atalho. A página só acompanha a pasta enquanto estiveres a ver a página de entrada na janela de pré-visualização. Se guardaste o HTML diretamente na raiz do disco, só as alterações a esse ficheiro são acompanhadas.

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
| `pdf` | guarda a página em PDF; `pdf receita` dá-lhe esse nome |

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

- Os desenhos e os ícones aparecem, dentro e fora dos botões.
- Os menus que se abrem com o rato por cima abrem-se, e os botões mudam de cor. O rato fica uma mão em cima do que dá para carregar.
- As cores que se vão tornando noutras aparecem como o site as fez: a direito, em roda ou em leque, com as cores que ele quiser, no fundo, nas bordas e até nas letras. `/exemplos/cores.html` é uma página feita só assim, sem nenhuma imagem.
- As caixas têm os cantos, as bordas e as sombras que o site pede: cada canto com a sua curva, bordas às riscas, às bolinhas ou a dobrar, e sombras desfocadas, por fora, por dentro e nas letras. Uma fotografia num cartão redondo fica cortada pelos cantos dele. `/exemplos/sombras.html` tem de tudo um pouco: passa com o rato pelos botões.
- O vidro fosco também aparece: uma barra ou um cartão que desfoca o que está por trás, mesmo com a página a andar. As imagens podem ficar a preto e branco, com outras cores ou desfocadas, e recortadas em forma de estrela, de gota ou do que o site quiser. `/exemplos/vidro.html` mostra isso tudo.
- O que se mexe, mexe-se: cores que mudam devagar, caixas que entram a deslizar, coisas que rodam ou crescem. Quando está tudo parado, o computador descansa.
- Em cima de uma ligação, vê-se ao fundo para onde ela vai, antes de carregares.
- Uma página que não peça cor nenhuma aparece simples, com as cores do vibeOS.
- Se encolheres a janela, as colunas passam para baixo umas das outras, se o site estiver preparado para isso.
- `ler` continua a dar o mesmo texto limpo, seja qual for o aspeto da página.

## As letras de cada site

Uma página que não traga letras aparece com umas normais, parecidas com as dos outros navegadores: umas simples, umas com patilhas, como as dos livros, e umas de máquina de escrever para o código. Ocupam o mesmo espaço que as mais usadas na internet, e por isso o texto muda de linha onde o site estava à espera. Quem fizer uma página e quiser as letras do vibeOS pede `font-family: vibeOS`.

Um site pode trazer as letras dele: um jornal, umas que pareçam de jornal; um convite, umas à mão. O navegador vai buscá-las e escreve a página com elas. Enquanto não chegam, lês o texto com as normais, e depois troca-se tudo de uma vez.

![Um jornal escrito com as letras que vieram com ele](imagens/navegador-letras.png)

Para experimentar sem internet:

```
abrir /exemplos/jornal.html
```

O botão Engrossar mostra que o mesmo ficheiro sabe desenhar letras finas, grossas e tudo o que há no meio. As duas letras do jornal estão ao lado dele, em `/exemplos/fraunces.woff2` e `/exemplos/caveat.woff2`: podes usá-las nas tuas páginas. Foram feitas por outras pessoas, que as deixam usar a toda a gente (`/exemplos/letras-licenca.txt`).

## Formulários

Os campos dos sites funcionam todos com o rato e com o teclado: texto, números, datas, horas, barras de arrastar, cores e listas.

![Uma página para marcar uma festa, com o calendário aberto](imagens/navegador-campos.png)

Para experimentar sem internet:

```
abrir /exemplos/festa.html
```

O convite ao lado muda enquanto escolhes. O ficheiro é teu: abre-o no Editor e faz dele o que quiseres.

- **Datas e horas**: escreve os números de seguida, `31122026`, ou escolhe no calendário. As setas andam pelos dias, e `PageUp` e `PageDown` pelos meses. Os dias que o site não aceita aparecem mais claros.
- **Barras**: arrasta, ou usa as setas.
- **Números**: as setas para cima e para baixo somam e tiram.
- **Cores**: escolhe no quadrado, ou escreve o código da cor.
- **Listas onde podes escolher várias coisas**: cada clique junta uma ou tira-a.
- **Texto comprido**: o cursor põe-se com o rato onde quiseres, e anda com as setas.
- Alguns campos dão ideias enquanto escreves. Com as setas e `Enter` aceitas uma.
- Se faltar alguma coisa ou um valor não servir, o navegador leva-te ao campo e diz porquê.
- Há sites que abrem uma janela por cima da página. Enquanto ela lá está, o resto não responde. `Escape` fecha-a.

Pelo terminal é igual: `escrever 3 2026-12-31` põe a data, `escrever 5 24` põe a barra em 24, e `escrever 6 Bolo, Gelo` escolhe as duas coisas na lista.

## Fotografias e imagens que se mexem

Quase todos os sites guardam as fotografias num formato chamado WebP, que ocupa menos. O navegador abre-o, e as imagens animadas mexem-se.

![Uma noite na serra, com uma fogueira a arder, dentro do navegador](imagens/navegador-imagens.png)

Para experimentar sem internet:

```
abrir /exemplos/acampamento.html
```

A serra é uma fotografia WebP, a luz do fogo é outra, meio transparente, e a fogueira é um GIF.

- Abre fotografias PNG, JPEG, WebP e GIF. As animadas podem ser GIF, WebP ou PNG.
- Uma imagem só se mexe enquanto se vê. Se deslizares a página e ela sair do ecrã, para, e o computador descansa.
- Se um site tiver a mesma fotografia em vários tamanhos, só se pede a que serve para a tua janela.
- Também se mexem nos Ficheiros, quando carregas em `Espaço` para as espreitar, e nos teus programas `.vibe`.
- As fotografias AVIF ainda não abrem.

## Jogos e desenhos

Muitos sites têm um sítio onde os programas deles pintam o que quiserem: um jogo, um gráfico, um quadro para desenhar. Aqui também funciona.

![Um jogo de apanhar estrelas dentro do navegador](imagens/navegador-jogo.png)

Para experimentar sem internet:

```
abrir /exemplos/estrelas.html
```

Carrega no jogo para começar e leva a nave com o rato ou com as setas. O teu recorde fica guardado. O jogo inteiro está nesse ficheiro: abre-o no Editor, muda a velocidade ou o número de vidas logo ao princípio, guarda, e carrega no `R` do navegador.

- As teclas podem ficar em baixo, e o rato pode arrastar coisas.
- Só se volta a pintar o bocado que mudou, para o jogo andar fluido.
- Os jogos em três dimensões (WebGL) ainda não funcionam.

## O som

As músicas que os sites têm ouvem-se, e os jogos fazem barulhos.

![Um piano dentro do navegador, com uma música a tocar](imagens/navegador-som.png)

Para experimentar sem internet:

```
abrir /exemplos/piano.html
```

Toca com o rato ou com as teclas que estão escritas em cada nota. Em baixo há um leitor com uma música: carrega na seta para tocar, na linha para saltar para outro sítio, e no altifalante para a calar. O desenho em cima mostra as notas que se estão a ouvir. O jogo das estrelas também ganhou sons.

- **Calar tudo**: enquanto uma página faz barulho, aparece um altifalante ao lado do endereço. Carrega nele, ou em `Ctrl+M`. A música continua a andar, mas não se ouve.
- Nenhum site começa a tocar sozinho: só depois de carregares em alguma coisa na página.
- Quando sais da página, o som acaba.
- `ler` diz se a música está a tocar e em que ponto vai, e `clicar` com o número do leitor toca-a ou para-a:

```
[leitor 5] Caixinha de música: a tocar, 0:03 de 0:15
```

- Abre músicas em MP3 e WAV. Outros tipos, como OGG e AAC, ainda não.

## Guardar uma página em PDF

`Ctrl+P` passa a página que estás a ver a folhas A4 e abre-a logo no Leitor. Também dá no botão direito, com `pdf` no terminal, e nos botões "Imprimir" que os sites têm. O ficheiro fica em `/transferencias`, com o nome da página, e abre em qualquer computador ou telemóvel.

![Uma página no Navegador e a mesma página em PDF, no Leitor](imagens/navegador-pdf.png)

- As letras são letras a sério, e não uma fotografia: dá para as escolher, copiar e procurar.
- Nenhuma linha fica cortada ao meio entre duas folhas. O cabeçalho de uma tabela comprida aparece outra vez em cada folha.
- As ligações continuam a funcionar, e os títulos da página são os capítulos do PDF.
- Se o site preparou uma versão para o papel, é essa que vai: normalmente sem menus nem botões.
- Um site não consegue guardar nada sozinho. Só se tu carregares num botão dele.

Experimenta com `/exemplos/jornal.html`.

## O que os sites guardam

Muitos sites lembram-se de coisas: o tema escuro, o que puseste no carrinho, onde ias num jogo. No vibeOS isso fica na pasta `/sites`, num ficheiro de texto para cada site, que podes abrir e ler.

Na página do café, escolhe umas bebidas, fecha o navegador e abre-a outra vez: a conta ainda lá está.

- Para um site se esquecer de ti, apaga o ficheiro dele. Para todos se esquecerem, apaga a pasta.
- Um site nunca vê o que outro guardou, e os teus programas têm de te pedir para lá ler.
- As contas onde entraste costumam fechar-se quando fechas o navegador. Mas há sites que também as põem aqui: trata esta pasta como privada.

## O resto do navegador

- **Sites grandes.** O chatgpt.com e o anthropic.com já abrem, e no ChatGPT já se escreve a pergunta. No claude.ai aparece a página de entrar, mas o site pode pedir para provares que és uma pessoa, e essa prova ainda não passa. O vibeOS diz sempre aos sites quem é e não tenta enganá-los.
- **Respostas que vão aparecendo.** As conversas que chegam letra a letra, as caixas de texto com formatação e as páginas dentro de páginas também funcionam.
- **Páginas com programas.** Muitos sites são feitos com programas que correm dentro da página (JavaScript). O vibeOS corre-os com um motor próprio, e páginas feitas com React, Vue ou jQuery funcionam.
- **Imagens**, ligações e tabelas.
- **Procurar na página**: `Ctrl+F`.
- **Guardar em PDF**: `Ctrl+P`.
- **Copiar**: escolhe o texto com o rato e `Ctrl+C`.
- **Ficheiros**: um PDF abre no Leitor, e o que não é uma página fica guardado em `/transferencias`.
- **Uma página que nunca mais acaba**: `Escape` para-a.

## O que ainda falta

- Enviar ficheiros teus por um formulário.
- As letras de línguas que se escrevem da direita para a esquerda, ou em que cada letra muda com a do lado, como o árabe.
- Vídeo, músicas em OGG e AAC, e jogos em três dimensões.
- Entrar com a conta Google numa janela à parte.
- Alguns sites muito grandes ou muito recentes podem não abrir bem, e a página só aparece quando o texto dela chega todo.
- O cadeado das páginas seguras foi feito aqui e ninguém de fora o conferiu. Serve para ler e experimentar. **Não o uses com palavras-passe a sério.**
- A IA. Quando houver uma, és tu que decides o que ela pode fazer e que contas pode usar. Essa parte ainda não está feita.
