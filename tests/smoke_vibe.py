"""A linguagem do vibeOS, a correr lá dentro. Cada ficheiro de tests/vibe traz ao
lado de cada linha, depois de #=, o que ela mostra."""

import re
import sys
import tempfile
from pathlib import Path

from vibe_random import program
from vm import VM, check

# Programas errados, em que linha e porquê.
MISTAKES = [
    ("let a = 1\nprint(b)", 2, "não conheço b"),
    ("a = 1", 1, "a ainda não existe; escreve let a = ..."),
    ("let a = 1\nlet a = 2", 2, "a já existe; para mudar o valor, tira o let"),
    ("let a = 1\na = 1.5", 2, "aqui é preciso int e isto é float; usa int(...) ou round(...)"),
    ("let a = \"x\" + 1", 1, "para juntar outra coisa a um texto usa chavetas: \"tens {pontos} pontos\""),
    ("if 1 { }", 1, "aqui é preciso verdadeiro ou falso e isto é int"),
    ("let a = []", 1, "não sei o que esta lista vai ter; escreve por exemplo let nomes: [text] = []"),
    ("let a = [1]\na.push(\"x\")", 2, "push recebe ([T], T) e aqui tem ([int], text)"),
    ("sqrt(1, 2)", 1, "sqrt recebe 1 e aqui tem 2"),
    ("fn f(a: int) -> int { if a > 0 { return 1 } }", 1, "a função f pode chegar ao fim sem devolver nada"),
    ("fn f() { }\nlet a = f()", 2, "isto não dá nenhum valor para guardar"),
    ("struct P { x: int }\nlet p = P { }", 2, "falta dizer x"),
    ("struct P { x: int }\nlet p = P { x: 1 }\nprint(p.y)", 3, "P não tem y; tem x"),
    ("break", 1, "isto só se usa dentro de um ciclo"),
    ("let a = 1\na == 2", 2, "== compara; para mudar uma variável usa só um ="),
    ("while true {\nprint(1)", 1, "falta fechar esta chaveta"),
    ("print(\"olá)", 1, "falta fechar as aspas"),
    ("let 5 = 3", 1, "esperava um nome e apareceu 5"),
    ("print(1 < 2 < 3)", 1, "não se podem comparar três coisas de uma vez; usa and"),
    ("let a = [:]", 1, "não sei o que este dicionário vai ter; escreve por exemplo let idades: [text: int] = [:]"),
    ("let a = [1.5: 2]", 1, "a chave de um dicionário é um text ou um int, não float"),
    ("let a = [\"x\": 1]\na[2] = 3", 2, "as chaves deste dicionário são text e isto é int"),
    ("let a = [\"x\": 1]\na.get(1, 2)", 2, "get recebe ([K: V], K, V) ou ([T], int, T) e aqui tem ([text: int], int, int)"),
    ("for i, j in 0..3 { }", 1, "ao contar só há um nome, como em for i in 0..10"),
    ("let a = [1].map(n => \"{n}\")\nprint(a[0] + 1)", 2, "para juntar outra coisa a um texto usa chavetas: \"tens {pontos} pontos\""),
    ("let a = n => n + 1", 1, "uma seta só se dá a map, filter, sort, any, all, count ou find, a seguir à lista"),
    ("print([1].filter(n => n + 1))", 1, "aqui é preciso verdadeiro ou falso e isto é int"),
    ("[1].map(n => print(n))", 1, "isto não dá nenhum valor; para só fazer algo com cada coisa usa for"),
    ("print([1].map())", 1, "map recebe uma lista e o que fazer a cada coisa, como em map(notas, nota => nota > 9)"),
    ("struct P { x: int }\nlet a = [P { x: 1 }]\na.sort(p => p)", 3, "só se ordena por números ou por textos e isto é P"),
    ("match 3 { }", 1, "este match não tem nenhum caso, como 1 => print(\"um\")"),
    ("match 3 {\n1 => print(1)\n\"a\" => print(2)\n}", 3, "não se pode fazer esta conta entre int e text"),
    ("match 3 {\nelse => print(1)\n1 => print(2)\n}", 3, "esperava o fim do match, porque else é o último caso, e apareceu 1"),
    ("fn f(n: int) -> int { match n { 1 => return 2 } }", 1, "a função f pode chegar ao fim sem devolver nada"),
    ("match 1 {\n1 => print(1)", 1, "falta fechar a chaveta deste match"),
    # Estes só se veem a correr.
    ("let a = [\"x\": 1]\nprint(a[\"y\"])", 2, "não há \"y\" neste dicionário; get(dicionário, chave, valor) dá outro valor quando falta"),
    ("let a = 0\nprint(1)\nprint(1 / a)", 3, "não se pode dividir por zero"),
    ("let a = [1, 2]\nlet i = 2\na[i] = 5", 3, "não há lugar 2; a lista tem 2, do 0 ao 1"),
    ("let a = [1, 2]\nprint(a[-1])", 2, "não há lugar -1; a lista tem 2, do 0 ao 1"),
    ("let a: [int] = []\npop(a)", 2, "a lista está vazia"),
    ("fn f(n: int) -> int {\nreturn f(n + 1) + 1\n}\nprint(f(0))", 1, "a função chamou-se a si própria vezes a mais"),
    ("fn f() { print(a) }\nf()\nlet a = \"x\"", 1, "esta variável ainda não tem valor"),
    ("print(int(\"x\"))", 1, "\"x\" não é um número inteiro"),
    ("print(read(\"nada\"))", 1, "não consegui ler nada: não existe"),
    ("let t = \"abc\"\nfor i in 0..40 { t += t }", 2, "acabou-se a memória"),
    ("let l = [1]\nwhile true { l.push(1) }", 2, "acabou-se a memória"),
]


AUTOPSIES = [
    (
        """let nomes = ["Ana", "Rui"]
struct P { x: int, nome: text }
fn media(v: [int], p: P) -> int {
let soma = 0
for n in v { soma += n }
if soma == 0 { let n = "de dentro" }
return soma / len(v) + p.x
}
fn mostra(nome: text) {
let p = P { x: 1, nome: nome }
print(nome, media([], p))
}
for i, nome in nomes { mostra(nome.upper()) }
let fim = 3""",
        """7: não se pode dividir por zero
    return soma / len(v) + p.x
    soma = 0, v = [], p = P { x: 1, nome: "ANA" }
  media foi chamada em morto.vibe, linha 11:
    print(nome, media([], p))
    nome = "ANA", p = P { x: 1, nome: "ANA" }
  mostra foi chamada em morto.vibe, linha 13:
    for i, nome in nomes { mostra(nome.upper()) }
    i = 0, nome = "Ana", nomes = ["Ana", "Rui"]
""",
    ),
    (
        "fn f(n: int) -> int {\nif n == 9 { return 1 / fim }\nreturn f(n + 1)\n}\nprint(f(0))\nlet fim = 0",
        """2: não se pode dividir por zero
    if n == 9 { return 1 / fim }
    n = 9
"""
        + "".join(f"  f foi chamada em morto.vibe, linha 3:\n    return f(n + 1)\n    n = {n}\n" for n in (8, 7))
        + "  ... e mais 6 chamadas pelo meio\n  f foi chamada em morto.vibe, linha 3:\n    return f(n + 1)\n    n = 0\n  f foi chamada em morto.vibe, linha 5:\n    print(f(0))\n",
    ),
    ('let d = ["x": 1.5]\nlet nomes = fill(50, "ana")\nprint(d["y"], nomes)', """3: não há "y" neste dicionário; get(dicionário, chave, valor) dá outro valor quando falta
    print(d["y"], nomes)
    d = ["x": 1.5], nomes = ["ana", "ana", "ana", "ana", "ana", "ana", "ana", "ana", "an...
"""),
]


LIVE = [
    ("2 + 3 * 4", "14\n"),
    ("let x = 5", ""),
    ("x == 5", "true\n"),
    ("x += 1; x", "6\n"),
    ("y", "não conheço y\n"),
    ("fn dobro(n: int) -> int {\nreturn n * 2\n}", ""),
    ("dobro(x)", "12\n"),
    ("fn quatro(n: int) -> int { return dobro(dobro(n)) }", ""),
    # Trocar uma função muda-a também para quem já a usava.
    ("fn dobro(n: int) -> int { return n * 3 }", ""),
    ("quatro(1)", "9\n"),
    ("fn dobro(n: text) { }", "a função dobro já existe e recebia ou devolvia outra coisa; dá-lhe outro nome\n"),
    ("let nomes = [\"ana\"]", ""),
    ("nomes.push(\"rui\"); nomes", "[\"ana\", \"rui\"]\n"),
    # Um erro a correr não acaba com o resto.
    ("nomes[7]", "não há lugar 7; a lista tem 2, do 0 ao 1\n"),
    ("let z = nomes[9]", "não há lugar 9; a lista tem 2, do 0 ao 1\n"),
    ("z", "esta variável ainda não tem valor\n"),
    ("let x = \"agora texto\"", ""),
    ("x", "agora texto\n"),
    ("for i in 0..200000 { nomes = [\"n{i}\"] }", ""),
    ("nomes", "[\"n199999\"]\n"),
    ("fn fundo(n: int) -> int { return fundo(n + 1) + 1 }", ""),
    ("fundo(0)", "a função chamou-se a si própria vezes a mais\n"),
    ("struct P { x: int }", ""),
    ("[P { x: 1 }, P { x: 2 }]", "[P { x: 1 }, P { x: 2 }]\n"),
    ("use \"/jogo/contas.vibe\"", ""),
    ("mais(1)", "11\n"),
    ("mal()", "/jogo/contas.vibe, linha 3: não se pode dividir por zero\n"),
    ("print(\"olá\")", "olá\n"),
]


def by_chance(qemu: str, image: str, folder: Path, seeds: range) -> None:
    """Programas ao calhas, que vão para lá pela pasta partilhada. Têm de mostrar o mesmo
    que em Python."""
    programs = {seed: program(seed) for seed in seeds}
    for seed, (source, _) in programs.items():
        (folder / f"{seed}.vibe").write_text(source)
    share = ("-global", "virtio-mmio.force-legacy=false", "-fsdev", f"local,id=partilha,path={folder},security_model=none", "-device", "virtio-9p-device,fsdev=partilha,mount_tag=partilha")
    with VM(qemu, image, extra=share) as vm:
        vm.boot()
        vm.run("share get / /acaso", timeout=60)
        for seed, (_, wanted) in programs.items():
            shown = vm.run(f"/acaso/{seed}.vibe", timeout=60)
            wrong = [pair for pair in zip(wanted.splitlines(), shown.splitlines()) if pair[0] != pair[1]]
            check(f"programa ao calhas {seed}", shown == wanted, wrong[:3] or shown[-300:])


def language(qemu: str, image: str) -> None:
    with VM(qemu, image) as vm:
        vm.boot()
        for path in sorted(Path(__file__).with_name("vibe").glob("*.vibe")):
            source = path.read_text()
            vm.save(path.name, source)
            wanted = [line + "\n" for line in re.findall("#= (.*)", source)]
            shown = vm.run(path.name, timeout=60).splitlines(keepends=True)
            wrong = [pair for pair in zip(wanted + [""], shown + [""]) if pair[0] != pair[1]]
            check(path.name, wanted == shown, wrong)

        vm.run("mkdir /jogo")
        vm.save("/jogo/contas.vibe", "let base = 10\nfn mais(n: int) -> int { return base + n }\nfn mal() { print(1 / (base - 10)) }")
        vm.save("/jogo/a.vibe", 'use "contas.vibe"\nprint(mais(5))\nmal()')
        shown = vm.run("/jogo/a.vibe")
        check("use traz outro ficheiro, e um erro diz em qual foi", "15\n" in shown and "/jogo/contas.vibe, linha 3: não se pode dividir por zero" in shown, shown)
        shown = vm.run("/exemplos/palavras.vibe") + vm.run("/exemplos/palavras.vibe /exemplos/ola.vibe")
        check("o exemplo das palavras conta-as", "palavras diferentes" in shown and "= " in shown, shown)

        # Sem ficheiro, escreve-se linha a linha e vê-se logo o resultado.
        vm.send("vibe\r")
        vm.until("vibe> ")
        for written, wanted in LIVE:
            for line in written.split("\n"):
                vm.send(line + "\r")
                vm.until(line + "\n")
                shown = vm.until("> " if line == written.split("\n")[-1] else "... ")
            check(f"no terminal: {written.splitlines()[0]}", shown == wanted + "vibe> ", shown)
        # A seta para cima traz a linha anterior.
        vm.send("7 * 6\r")
        vm.until("42\nvibe> ")
        vm.send("\x1b[A\r")
        vm.until("42\nvibe> ")
        print("OK: no terminal, a seta para cima")
        vm.send("exit()\r")
        vm.until("vibeOS> ")

        # O relógio vai vendo em que linha o programa está; a dormir não conta.
        vm.save("lento.vibe", "fn pouco() { sleep(300) }\nlet soma = 0\nfor i in 0..1500000 {\nsoma += int(sin(i) * 5)\nsoma += int(cos(i) * 5)\n}\npouco()\nprint(1 / 0)")
        vm.run("lento.vibe")
        shown = vm.run("profile")
        busy, total = (float(part.replace(",", ".")) for part in re.search(r"/lento.vibe: (\S+) s a trabalhar em (\S+) s", shown).groups())
        shares = {int(line): int(share) for share, line in re.findall(r"(\d+)%  linha (\d+)", shown)}
        check("profile diz onde se gastou o tempo", min(shares.get(4, 0), shares.get(5, 0)) >= 25 and shares.get(4, 0) + shares.get(5, 0) >= 80, shown)
        check("e não conta o que se dormiu", total - busy > 0.2, shown)
        vm.run("append lento.vibe print(2)")
        check("se o programa mudar, já não serve", "mudou entretanto" in vm.run("profile"))

        for source, line, reason in MISTAKES:
            vm.save("mau.vibe", source)
            shown = vm.run("mau.vibe")
            check(reason, f"mau.vibe, linha {line}: {reason}\n" in shown and "codigo 1\n" in shown, shown)

        # Um erro mostra a linha, o que lá valia cada variável, e quem chamou.
        for source, wanted in AUTOPSIES:
            vm.save("morto.vibe", source)
            shown = vm.run("morto.vibe")
            check(f"explica: {wanted.splitlines()[1].strip()}", shown.startswith("morto.vibe, linha " + wanted + "ERRO"), shown)

        vm.save("ficheiros.vibe", 'save("/a b.txt", "um\\ndois")\nprint(read("/a b.txt"), exists("/a b.txt"), exists("/c"))\nprint(args())')
        check("ficheiros e argumentos", vm.run("ficheiros.vibe x y") == 'um\ndois true false\n["x", "y"]\n')
        vm.send("exemplos/ola.vibe\r")
        vm.until("Como te chamas? ")
        vm.send("Zé\r")
        check("um exemplo", vm.until("vibeOS> ").endswith("Olá, Zé! O teu nome tem 2 letras.\nZ\nÉ\nvibeOS> "))
        check("sem ecrã não há janelas", "só há janelas no ambiente de trabalho" in vm.run("exemplos/bolas.vibe"))


if __name__ == "__main__":
    language(sys.argv[1], sys.argv[2])
    with tempfile.TemporaryDirectory() as folder:
        by_chance(sys.argv[1], sys.argv[2], Path(folder), range(20))
