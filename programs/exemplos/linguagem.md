# A linguagem do vibeOS

Escreve-se num ficheiro acabado em .vibe. No editor corre-se com Ctrl+R; no
terminal, pelo nome do ficheiro. O programa é passado a código de máquina e corre
separado do resto do sistema: se correr mal, acaba só ele. O editor vai mostrando a
vermelho a linha onde há um erro, e Ctrl+E leva até lá. Também sugere nomes: Tab aceita
uma sugestão, as setas escolhem outra.

Com uma janela aberta, guardar o ficheiro (Ctrl+S) troca o código do programa sem o
recomeçar: as variáveis ficam como estavam, e só voltam ao princípio as que passaram a
começar com outro valor. Assim afina-se um jogo a jogá-lo.

Nem é preciso escrever: carrega num número e puxa o botão que aparece por baixo para um lado
ou para o outro. Numa cor, como 0x2060c0, aparecem as cores todas para escolher. Se o programa
estiver aberto, muda enquanto puxas. Ctrl+Z desfaz uma puxada de uma vez.

Com o programa a correr, o editor mostra ao lado de cada variável de fora das funções quanto
ela vale.

Ctrl+P, ou o botão Uma linha, corre o programa devagar: uma linha de cada vez, e à direita vês
quanto vale cada variável, com as que mudaram a amarelo. Num programa que já está a correr,
para-o onde estiver. Ctrl+Shift+P faz o mesmo sem entrar nas funções que a linha chamar. Um
clique no número de uma linha marca-a, e o programa para sempre que lá chegar. Ctrl+R deixa-o
seguir, e Ctrl+K leva-o até à linha onde está o cursor.

Ctrl+I arruma os espaços e as linhas do programa, sem mudar o que ele faz.

Ctrl+B vai ter com o sítio onde se escreveu o nome debaixo do cursor, e Ctrl+Shift+B
volta. Ctrl+T mostra quanto tempo gasta cada linha, mesmo com o programa a correr; no
terminal, profile diz o mesmo do último que correu.

Um programa que para com um erro diz a linha, quanto valia cada variável dela e que funções
estavam a meio:

    jogo.vibe, linha 8: não se pode dividir por zero
        return soma / len(notas)
        soma = 0, notas = []
      media foi chamada em jogo.vibe, linha 12:
        print(media([]))

## Valores

    let pontos = 10             # int, um número inteiro
    let peso = 2.5              # float, com vírgula
    let vivo = true             # bool
    let nome = "Ana"            # text
    let notas = [15, 18]        # [int], uma lista
    let nomes: [text] = []      # vazia, é preciso dizer de quê
    pontos += 5
    print("{nome} tem {pontos} pontos")

Um texto entre três aspas, """assim""", pode ter várias linhas.

    let idades = ["ana": 30, "rui": 25]       # um dicionário, [text: int]
    let precos: [text: float] = [:]           # vazio
    idades["eva"] = 41
    print(idades["ana"], idades.get("zé", 0)) # get diz o que dar quando falta

As chaves de um dicionário são textos ou inteiros.
As variáveis de fora de tudo são vistas em todas as funções.

## Decidir e repetir

    if pontos > 10 and vivo { print("bem") } else { print("mal") }
    while pontos > 0 { pontos -= 1 }
    for i in 0..10 { print(i) }       # do 0 ao 9; com ..= vai até ao 10
    for nota in notas { print(nota) }
    for i, nota in notas { print(i, nota) }        # com o lugar, do 0 em diante
    for nome, idade in idades { print(nome, idade) }
    match tecla {                     # um caso só, o primeiro que servir
        "left", "a" => x -= 1
        "right" => { x += 1 }
        else => print("?")
    }
    match nota { 0..10 => print("mau"); 10..=20 => print("bom") }
    loop { break }                    # break sai, continue passa à volta seguinte

## Funções e estruturas

    fn soma(a: int, b: int) -> int { return a + b }

    struct Ponto { x: int, y: int }
    let p = Ponto { x: 1, y: 2 }
    p.x = 5

Listas, dicionários e estruturas não se copiam ao passar de um lado para o outro: muda-se a
mesma. Para ter outra lista há copy(lista). a.f(b) é o mesmo que f(a, b).

## Escrever e ver logo

No terminal, vibe sem mais nada deixa escrever a linguagem linha a linha. Uma conta
solta mostra o resultado:

    vibe> let lado = 4
    vibe> lado * lado
    16

O que se guarda numa linha serve nas seguintes, as setas trazem as anteriores e uma
chaveta aberta continua na linha a seguir. Escrever outra vez uma função troca-a. Um
erro não estraga o que já lá estava. exit() sai.

## Vários ficheiros

    use "sons.vibe"

Traz tudo o que está no outro ficheiro, que se procura a partir da pasta deste.

## O que já vem feito

Terminal: print, write (sem mudar de linha), input(pergunta), args(),
  lines() (o que o comando anterior mostrou, como em ls | meu.vibe)
Passar de um tipo a outro: int, float, text, is_number(texto), fixed(2.5, 1)
Números: abs min max sqrt sin cos tan atan exp ln pow floor round random(n) pi
Textos: len upper lower trim split join replace starts_with ends_with repeat
  contains find slice(texto, de, até) char(código) code(letra), texto[0]
Listas: len push pop insert(lista, lugar, valor) remove(lista, lugar) clear
  reverse sort copy contains find slice fill(quantos, valor) sum min max
  get(lista, lugar, valor se faltar)
  E com uma seta, que faz uma conta a cada coisa da lista:
    notas.filter(n => n > 9)         # só as que interessam
    notas.map(n => n * 2)            # outra lista, com as contas feitas
    pessoas.sort(p => p.idade)       # por idade; com -p.idade, ao contrário
    notas.count(n => n > 9)          # quantas
    notas.any(n => n == 20)          # alguma? all(...) é se são todas
    notas.find(n => n < 5)           # o lugar da primeira, ou -1
    nomes.map((i, nome) => "{i}: {nome}")      # com o lugar
    nomes.map(upper)                 # o nome de uma função também serve
Dicionários: len get(dicionário, chave, valor se faltar) contains(dicionário, chave)
  remove(dicionário, chave) keys values clear copy
Ficheiros: read(nome) save(nome, texto) exists(nome)
Rede: fetch(endereço) traz uma página http; fetch(endereço, "outra coisa") não para
  o programa se correr mal. request(porta) espera que alguém peça uma página e
  diz qual; reply(texto) responde-lhe.
Som: play("do re mi:2") toca notas sem parar o programa; play(notas, 90) é a outra
  velocidade. Cada linha é uma voz, e tocam juntas:
    @square do mi sol - do5:2        # nota, oitava, e :2 são dois tempos
    bum ts tac ts                    # a bateria
  fa+la+do5 é um acorde, # e b sobem e descem meio tom, - é silêncio. @ muda o som
  (sine square triangle saw), o volume (@50) ou quanto dura cada nota (@:0.5).
  sound(440, 200) apita: hertz e milissegundos. playing() diz se ainda se ouve
  algo; silence() cala tudo.
Tempo: time() em milissegundos, date() em segundos desde 1970, sleep(ms), exit()

## O que um programa pode fazer

Na pasta onde está o ficheiro .vibe, tudo menos mudar outros programas. Também pode
usar os ficheiros que escreveres a seguir ao nome dele. Para o resto, ler e guardar
noutras pastas, fetch e request, o sistema pergunta-te. Se disseres que não, o
programa para com um erro; fetch(url, texto) fica com o texto.

## Janelas

    window("Título", 400, 300)
    let x = 0
    while frame(16) {                 # mostra e espera; falso quando se fecha
        x += 1
        clear(black)
        circle(x, 150, 20, red)
        label(10, 10, "olá", 16, white)
    }

### Botões e campos

Estes arrumam-se sozinhos, de cima para baixo, e pedem-se outra vez em cada imagem. Quem
recebe um valor devolve-o, talvez já mudado:

    let nome = ""
    let som = true
    let volume = 50
    window("Olá", 300, 240)
    while frame(16) {
        title("Olá!")
        nome = field("Nome", nome)
        som = check("Com som", som)
        volume = slider("Volume", volume, 0, 100)
        if button("Dizer") { print("olá {nome}") }
    }

title(texto) say(texto) button(texto) field(nome, texto) check(texto, sim ou não)
slider(nome, valor, de, até), com ints ou com floats
choose(["um", "dois"], 0) devolve o lugar da escolhida
list(textos, escolhido, 6) mostra seis linhas e anda com a roda do rato; -1 é nenhum
row(3) põe as três coisas seguintes lado a lado; gap(20) deixa um espaço
button(x, y, largura, altura, texto) é para pôr num sítio certo, por exemplo num jogo
Tab anda de umas para as outras. Enter num campo carrega no botão que vem a seguir.
Com isto na janela, key() só dá as teclas da imagem em que se está.

### Desenhar

Desenhar: clear(cor), rect e box (x, y, largura, altura, cor; box tem os cantos
  redondos), circle(x, y, raio, cor), line(x1, y1, x2, y2, cor),
  label(x, y, texto, tamanho, cor), image(x, y, largura, lista de cores)
Cores: black white gray red green blue yellow orange purple pink brown,
  rgb(255, 128, 0) ou 0xff8000
Imagens: draw("nave.png", x, y) desenha um ficheiro PNG, JPEG, GIF ou WebP, que se
  procura primeiro na pasta do programa. draw("nave.png", x, y, largura, altura) muda-lhe o
  tamanho; uma medida negativa vira-a ao contrário. O que é transparente deixa ver o que
  está por baixo: no Desenho, "Sem fundo" guarda só o que se pintou.
  Uma imagem das que se mexem anda sozinha, se a desenhares outra vez em cada volta.
  picture_width("nave.png") e picture_height("nave.png") dizem o tamanho.
Teclas: key() dá a próxima, ou "" se não houver: "a", " ", "left", "enter", ...
  held("left") diz se uma está em baixo agora; é o melhor para andar num jogo
Rato: clicked() right_clicked() mouse_down() mouse_x() mouse_y() wheel()
Menus: if right_clicked() { menu(["Abrir", "", "Apagar"]) } abre um ao pé do rato, e chosen()
  dá o que se escolheu, ou "" se nada. Um nome vazio é um risco
Tamanho: width() height()
