# A linguagem do vibeOS

Escreve-se num ficheiro acabado em .vibe. No editor corre-se com Ctrl+R; no
terminal, pelo nome do ficheiro. O programa é passado a código de máquina e corre
separado do resto do sistema: se correr mal, acaba só ele.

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

As variáveis de fora de tudo são vistas em todas as funções.

## Decidir e repetir

    if pontos > 10 and vivo { print("bem") } else { print("mal") }
    while pontos > 0 { pontos -= 1 }
    for i in 0..10 { print(i) }       # do 0 ao 9; com ..= vai até ao 10
    for nota in notas { print(nota) }
    loop { break }                    # break sai, continue passa à volta seguinte

## Funções e estruturas

    fn soma(a: int, b: int) -> int { return a + b }

    struct Ponto { x: int, y: int }
    let p = Ponto { x: 1, y: 2 }
    p.x = 5

Listas e estruturas não se copiam ao passar de um lado para o outro: muda-se a
mesma. Para ter outra lista há copy(lista). a.f(b) é o mesmo que f(a, b).

## O que já vem feito

Terminal: print, write (sem mudar de linha), input(pergunta), args()
Passar de um tipo a outro: int, float, text, is_number(texto), fixed(2.5, 1)
Números: abs min max sqrt sin cos tan atan exp ln pow floor round random(n) pi
Textos: len upper lower trim split join replace starts_with ends_with repeat
  contains find slice(texto, de, até) char(código) code(letra), texto[0]
Listas: len push pop insert(lista, lugar, valor) remove(lista, lugar) clear
  reverse sort copy contains find slice fill(quantos, valor)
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

## Janelas

    window("Título", 400, 300)
    let x = 0
    while frame(16) {                 # mostra e espera; falso quando se fecha
        x += 1
        clear(black)
        circle(x, 150, 20, red)
        label(10, 10, "olá", 16, white)
    }

Desenhar: clear(cor), rect e box (x, y, largura, altura, cor; box tem os cantos
  redondos), circle(x, y, raio, cor), line(x1, y1, x2, y2, cor),
  label(x, y, texto, tamanho, cor), image(x, y, largura, lista de cores)
Cores: black white gray red green blue yellow orange purple pink brown,
  rgb(255, 128, 0) ou 0xff8000
Teclas: key() dá a próxima, ou "" se não houver: "a", " ", "left", "enter", ...
Rato: clicked() mouse_down() mouse_x() mouse_y() wheel()
Tamanho: width() height()
