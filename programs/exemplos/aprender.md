# Aprender a programar

Cada bocado escuro é um programa a sério. Carrega em **Correr** e vê o que aparece por baixo. Depois muda qualquer coisa e corre outra vez: é assim que se aprende. Se estragares algo, ninguém se magoa.

## 1. Mostrar coisas

`print` mostra o que lhe puseres dentro dos parênteses. Um texto vai entre aspas, uma conta não.

```vibe
print("Olá!")
print(7 * 6)
print("7 vezes 6 são {7 * 6}")
```

- [ ] Põe o teu nome no lugar de Olá
- [ ] Descobre quantos segundos tem um dia

## 2. Guardar coisas

`let` dá um nome a um valor. Depois usa-se o nome, e o valor pode mudar.

```vibe
let pontos = 10
pontos = pontos + 5
pontos += 1
print("Tens {pontos} pontos")
```

- [ ] Faz os pontos descerem com `-=`

## 3. Repetir

O que está entre chavetas repete-se. `1..6` quer dizer do 1 até antes do 6.

```vibe
for andar in 1..6 {
    print(" ".repeat(6 - andar) + "*".repeat(andar * 2 - 1))
}
print("     |")
```

- [ ] Faz uma árvore com 10 andares

## 4. Decidir

`if` só faz o que está dentro se a pergunta der verdade. `==` pergunta se são iguais.

```vibe
let dado = 1 + random(6)
print("Saiu {dado}")
if dado == 6 {
    print("Boa!")
} else if dado > 3 {
    print("Nada mau")
} else {
    print("Outra vez...")
}
```

- [ ] Corre até sair um 6
- [ ] Faz com que 1 dê uma mensagem só dele

## 5. Listas

Uma lista guarda muitas coisas por ordem. A primeira está no lugar 0.

```vibe
let compras = ["pão", "leite", "ovos"]
compras.push("chocolate")
print(compras[0])
for i, coisa in compras {
    print("{i + 1}. {coisa}")
}
```

- [ ] Junta mais duas coisas
- [ ] Põe `compras.sort()` antes do `for`

## 6. As tuas funções

Uma função é um bocado de programa com nome. Recebe valores e pode devolver um.

```vibe
fn idade(ano: int) -> int {
    return 2026 - ano
}

for ano in [1990, 2008, 2020] {
    print("Quem nasceu em {ano} faz {idade(ano)} anos")
}
```

Quando um programa não faz o que querias, corre-o devagar: abre-o no Editor e carrega em Ctrl+P, ou no botão **Uma linha**, várias vezes. Só se faz a linha verde quando carregas, e à direita vês quanto vale cada variável.

- [ ] Escreve uma função que dobre um número

## 7. Uma janela

`frame` mostra a imagem e espera um bocadinho. Enquanto a janela estiver aberta, o que está dentro do `while` repete-se 60 vezes por segundo.

```vibe
window("Bola", 400, 300)
let x = 50.0
let y = 50.0
let dx = 3.0
let dy = 2.0
while frame(16) {
    x += dx
    y += dy
    if x < 20 or x > 380 { dx = -dx }
    if y < 20 or y > 280 { dy = -dy }
    clear(black)
    circle(x, y, 20, red)
}
```

- [ ] Muda a cor e a velocidade
- [ ] Tira o `clear` e vê o que acontece

## 8. Uma app

Botões, campos de texto e barras já vêm feitos.

```vibe
let nome = ""
let festa = 3
window("Festa", 340, 220)
while frame(16) {
    title("Festa")
    nome = field("Quem faz anos?", nome)
    festa = slider("Palmas", festa, 1, 10)
    if nome != "" {
        say("Parabéns, {nome}! " + "clap ".repeat(festa))
    }
}
```

- [ ] Junta um botão que apague o nome

## E agora?

[O manual](/exemplos/linguagem.md) tem o resto da linguagem. Em `/exemplos` há jogos inteiros para abrir e estragar: [os invasores](/exemplos/invasores.vibe), [os tijolos](/exemplos/tijolos.vibe) e [o labirinto](/exemplos/labirinto.vibe).

Quando tiveres um programa teu, escolhe-o nos Ficheiros e carrega em **Pôr na barra**. Fica ao lado das apps.
