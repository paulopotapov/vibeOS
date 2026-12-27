"""O ambiente de trabalho: abre apps com o rato, escreve nelas com o teclado e
confirma, pela porta série, que o que se fez ficou mesmo feito."""

import re
import sys
import tempfile
import time
import zlib
from pathlib import Path

import gif
from vm import Desktop, Picture, check

TEXT = 0xE6E8F0
# Onde começa o texto no Editor, a contar do canto da janela.
FIRST_LINE = 48
# A largura, medida assim, do Terminal que se abre para correr um programa.
TERMINAL_WIDTH = 495
APPS = FILES, INTERNET, EDITOR, TERMINAL, CALCULATOR, SHEET, NOTES, PAINT, MUSIC, SNAKE, TASKS, SETTINGS, PROJECTS = range(13)


def eventually(what: str, test, timeout: float = 5) -> None:
    """Uma janela demora um bocadinho a reagir: tenta até dar ou passar o tempo."""
    deadline = time.monotonic() + timeout
    while not (result := test()):
        if time.monotonic() > deadline:
            check(what, False)
        time.sleep(0.05)
    check(what, result)


def corner(vm: Desktop) -> tuple[int, int] | None:
    """O canto da janela da frente, ou `None` se não houver janelas."""
    try:
        return vm.window()
    except SystemExit:
        return None


def front_width(vm: Desktop) -> int | None:
    """A largura da janela da frente, pela cor do cimo da barra do título."""
    place = corner(vm)
    if not place:
        return None
    (x, y), picture = place, vm.picture()
    ends = (at for at in range(x + 60, picture.width) if picture.at(at, y - 25) != picture.at(x + 60, y - 25))
    # Falta sempre um ponto, o do canto redondo.
    return next(ends, picture.width) - x


def opening(vm: Desktop, name: str, action) -> tuple[int, int]:
    """Faz algo que abre uma janela e espera por ela. Nunca abre no sítio da anterior."""
    before = corner(vm)
    action()

    def is_open() -> bool:
        if corner(vm) in (None, before) or name not in vm.run("tasks"):
            return False
        # Um programa corrido do Editor abre primeiro o Terminal, e só depois a janela dele. Isto
        # só se vê no fim: antes, a da frente ainda podia ser a do Editor.
        return name not in ("vibe", "asm") or front_width(vm) != TERMINAL_WIDTH

    eventually(f"abre {name}", is_open, timeout=10)
    time.sleep(0.2)
    return vm.window()


def open_app(vm: Desktop, index: int, name: str) -> tuple[int, int]:
    return opening(vm, name, lambda: vm.click(1280 // 2 - len(APPS) * 60 // 2 + index * 60 + 30, 756))


def close(vm: Desktop, name: str) -> None:
    # Outra janela pode estar mesmo a fechar-se: espera que a da frente seja sempre a mesma.
    place = None
    while place is None or corner(vm) != place:
        place = corner(vm)
        time.sleep(0.15)
    x, y = place
    vm.click(x + 18, y - 16)
    eventually(f"fecha {name}", lambda: name not in vm.run("tasks"))


def used_memory(vm: Desktop) -> int:
    return int(re.search(r"memoria: (\d+) KiB", vm.run("mem"))[1])


def calculator(vm: Desktop) -> None:
    x, y = open_app(vm, CALCULATOR, "Calculadora")
    display = (x + 100, y + 52, 220, 40)
    check("sem resultado antes da conta", vm.picture().count(TEXT, display) == 0)
    # 6 × 7 = com o rato: colunas de 66 e linhas de 61 pontos.
    for column, row in [(2, 2), (3, 2), (0, 1), (3, 5)]:
        vm.click(x + 8 + column * 66 + 29, y + 112 + row * 61 + 26)
    eventually("a calculadora mostra um resultado", lambda: vm.picture().count(TEXT, display) > 50)
    with_mouse = vm.picture()
    vm.keys("esc", "8", "4", "slash")
    vm.keys("backspace")
    vm.keys("shift-7", "2", "ret")  # shift-7 é "/" num teclado português
    time.sleep(0.3)
    same = lambda: crop(vm.picture(), display) == crop(with_mouse, display)
    eventually("6×7 com o rato e 84/2 com o teclado dão o mesmo", same)
    close(vm, "Calculadora")


def crop(picture: Picture, area: tuple[int, int, int, int]) -> bytes:
    x, y, width, height = area
    return b"".join(picture.pixels[(row * picture.width + x) * 3:][:width * 3] for row in range(y, y + height))


def terminal(vm: Desktop) -> None:
    open_app(vm, TERMINAL, "linha de comandos")
    vm.type("write janela.txt da janela\n")
    eventually("um comando escrito na janela funciona", lambda: vm.run("cat janela.txt") == "da janela\n")
    vm.type("loop\nsleep 9000\n")
    eventually("comando a correr na janela", lambda: "sleep 9000" in vm.run("tasks"))
    vm.keys("ctrl-c")
    eventually("Ctrl+C na janela", lambda: "sleep 9000" not in vm.run("tasks"), 2)
    number = re.search(r"^ *(\d+)  presa", vm.run("tasks"), re.M)
    vm.run(f"kill {number[1]}")
    vm.type("sleep 9000\n")
    close(vm, "linha de comandos")
    check("fechar o terminal acaba com o comando", "sleep 9000" not in vm.run("tasks"))


def editor(vm: Desktop) -> None:
    opening(vm, "Editor", lambda: vm.run("open janela.txt"))
    vm.keys("end", "ret")
    vm.type("segunda")
    vm.keys("semicolon")  # ç
    vm.keys("ctrl-s")
    eventually("o editor guarda", lambda: vm.run("cat janela.txt") == "da janela\nsegundaç\n")
    vm.keys("ctrl-a", "ctrl-c", "ctrl-v", "ctrl-v", "ctrl-s")
    eventually("copiar e colar", lambda: vm.run("cat janela.txt") == "da janela\nsegundaç\n" * 2)
    vm.keys("ctrl-z", "ctrl-z", "ctrl-s")
    eventually("desfazer", lambda: vm.run("cat janela.txt") == "da janela\nsegundaç\n")
    vm.type("x")
    time.sleep(0.2)
    x, y = vm.window()
    vm.click(x + 18, y - 16)
    time.sleep(0.4)
    check("não fecha com coisas por guardar", "Editor" in vm.run("tasks"))
    vm.click(x + 18, y - 16)
    eventually("fecha à segunda", lambda: "Editor" not in vm.run("tasks"))
    check("e não guardou", vm.run("cat janela.txt") == "da janela\nsegundaç\n")


def programs(vm: Desktop) -> None:
    """Escrever um programa no editor e corrê-lo dali."""
    vm.save("cor.vibe", 'window("Cores", 300, 200)\nlet x = 0\nwhile frame(16) {\nif clicked() { x = mouse_x() }\nclear(0x123456)\nrect(x, 0, 20, 200, 0xfedcba)\n}\nprint("adeus", x)\nsave("fim.txt", x)')
    opening(vm, "Editor", lambda: vm.run("open cor.vibe"))
    opening(vm, "vibe", lambda: vm.keys("ctrl-r"))
    eventually("o programa pinta a janela", lambda: vm.picture().count(0xFEDCBA, (0, 0, 1280, 700)) == 20 * 200)
    x, y = vm.window()
    vm.click(x + 100, y + 50)
    eventually("e recebe os cliques", lambda: vm.picture().at(x + 110, y + 100) == 0xFEDCBA)
    vm.click(x + 18, y - 16)
    eventually("fecha e segue até ao fim", lambda: "100" in vm.run("cat fim.txt"))
    eventually("o terminal passa para a frente", lambda: corner(vm) not in (None, (x, y)))
    close(vm, "Terminal")
    close(vm, "Editor")


def end_program(vm: Desktop) -> None:
    """Fecha um programa corrido do Editor, e o terminal que abriu com ele."""
    before = vm.window()
    close(vm, "vibe")
    eventually("fica o terminal", lambda: corner(vm) not in (None, before))
    close(vm, "Terminal")
    close(vm, "Editor")


def permissions(vm: Desktop) -> None:
    """Um programa numa janela que quer ler fora da pasta dele."""
    vm.run("mkdir perguntas")
    vm.run("mkdir fora")
    vm.run("write fora/a.txt mar")
    vm.save("perguntas/ver.vibe", 'save("leu.txt", "nada")\nwindow("Ver", 300, 200)\nclear(0x123456)\nframe(16)\nlet a = read("/fora/a.txt")\nsave("leu.txt", a)\nwhile frame(16) { clear(0xfedcba) }')

    def ask() -> tuple[int, int]:
        x, y = opening(vm, "vibe", lambda: vm.keys("ctrl-r"))
        eventually("abre a pergunta", lambda: vm.picture().at(x + 2, y + 5) == 0xF2B84B or vm.picture().at(*[a + b for a, b in zip(vm.window(), (2, 5))]) == 0xF2B84B)
        return vm.window()

    def finish() -> None:
        # O programa acaba e fica o terminal onde correu.
        close(vm, "Terminal")

    opening(vm, "Editor", lambda: vm.run("open perguntas/ver.vibe"))
    x, y = ask()
    vm.keys("ret")
    x, y = vm.window()
    check("carregar logo não conta", vm.picture().at(x + 2, y + 5) == 0xF2B84B)
    time.sleep(0.8)
    vm.keys("ret")
    eventually("Enter sem escolher é não", lambda: "vibe" not in vm.run("tasks"))
    check("e o programa não leu", vm.run("cat perguntas/leu.txt") == "nada\n", vm.run("cat perguntas/leu.txt"))
    finish()
    x, y = ask()
    time.sleep(0.8)
    vm.click(x + 420, y + 140)
    eventually("Sempre deixa ler", lambda: vm.run("cat perguntas/leu.txt") == "mar\n")
    check("e fica guardado", vm.run("permissions") == "/perguntas/ver.vibe = ler /fora\n", vm.run("permissions"))
    eventually("a janela do programa volta à frente", lambda: vm.picture().at(*[a + 20 for a in vm.window()]) == 0xFEDCBA)
    x, y = vm.window()
    vm.click(x + 18, y - 16)
    eventually("fecha o programa", lambda: "vibe" not in vm.run("tasks"))
    finish()
    close(vm, "Editor")


def browser(vm: Desktop) -> None:
    vm.run("mkdir aaa")
    vm.run("write aaa/dentro.txt x")
    x, y = open_app(vm, FILES, "Ficheiros")
    vm.click(x + 100, y + 60)
    vm.keys("delete")
    eventually("apagar uma pasta na janela", lambda: "aaa/" not in vm.run("ls"))
    versions = x + 10 + sum(len(name) * 8 + 32 for name in ["↑", "Nova pasta", "Novo ficheiro", "Mudar nome", "Apagar"]) + 20
    vm.click(versions, y + 20)
    vm.click(x + 100, y + 60)  # a versão mais recente: "antes de apagar aaa"
    vm.click(x + 10 + 104 + 144 + 20, y + 20)
    eventually("voltar atrás traz a pasta de volta", lambda: vm.run("cat aaa/dentro.txt") == "x\n")
    vm.click(x + 20, y + 20)
    vm.click(x + 100, y + 60)
    vm.click(x + 100, y + 60)
    # Dois cliques entram na pasta; Enter abre o ficheiro.
    opening(vm, "Editor", lambda: vm.keys("down", "ret"))
    close(vm, "Editor")
    close(vm, "Ficheiros")


def mistakes(vm: Desktop) -> None:
    vm.save("erro.vibe", 'print(1)\nlet a = 5\nprint(b)')
    x, y = opening(vm, "Editor", lambda: vm.run("open erro.vibe"))
    red = lambda line: vm.picture().at(x + 1, y + 48 + line * 19 + 9) == 0xFF6B6B
    eventually("o erro de um programa aparece logo ao abrir", lambda: red(2) and not red(0) and not red(1))
    tasks = vm.run("tasks")
    vm.keys("ctrl-r")
    vm.keys("shift-end")
    vm.type("print")
    vm.keys("shift-8", "a", "shift-9")
    eventually("com o erro corrigido, a marca sai", lambda: not any(map(red, range(4))))
    check("Ctrl+R com um erro só leva até ele", vm.run("cat erro.vibe").endswith("print(b)\n") and "vibe" not in tasks, tasks)
    opening(vm, "linha de comandos", lambda: vm.keys("ctrl-r"))
    check("e sem erros corre", vm.run("cat erro.vibe").endswith("print(a)\n"))
    close(vm, "Terminal")
    close(vm, "Editor")

    vm.save("para.vibe", 'let a = [1]\nlet n = 0\nwhile not exists("/ja.txt") { n += 1 }\nn = 3\nprint(a[n])')
    x, y = opening(vm, "Editor", lambda: vm.run("open para.vibe"))
    hot = lambda line: vm.picture().at(x + 700, y + 48 + line * 19 + 9)
    cold = hot(2)
    vm.keys("ctrl-t")
    vm.keys("ctrl-r")
    eventually("vê-se onde um programa gasta o tempo enquanto corre", lambda: hot(2) not in (cold, 0x1B1E2A) and hot(3) == cold)
    check("e ainda não há erro nenhum", not red(4))
    vm.run("write /ja.txt x")
    eventually("um programa que para mostra a linha onde foi", lambda: red(4))
    vm.keys("alt-f4")
    eventually("fecha Terminal", lambda: "Terminal" not in vm.run("tasks"))
    vm.type("a")
    eventually("ao mudar o texto, tudo isso desaparece", lambda: not red(4) and hot(2) == cold)
    vm.keys("backspace")
    vm.keys("ctrl-s")
    close(vm, "Editor")
    vm.run("rm ja.txt")


def guesses(vm: Desktop) -> None:
    vm.save("adivinha.vibe", "let largura = 5\n")
    opening(vm, "Editor", lambda: vm.run("open adivinha.vibe"))
    vm.keys("down")
    # A segunda sugestão para "re" é rect, e "la" só pode ser a variável.
    vm.type("re")
    vm.keys("down", "tab")
    vm.type(" la")
    vm.keys("tab", "ret", "ctrl-s")
    eventually("Tab completa os nomes", lambda: vm.run("cat adivinha.vibe") == "let largura = 5\nrect largura\n")
    vm.keys("up", "end", "ctrl-b", "end")
    vm.type("0")
    vm.keys("ctrl-shift-b", "end")
    vm.type("s")
    vm.keys("ctrl-s")
    eventually("Ctrl+B vai ao sítio de um nome e volta", lambda: vm.run("cat adivinha.vibe") == "let largura = 50\nrect larguras\n", 5)
    close(vm, "Editor")


def paint(vm: Desktop) -> None:
    x, y = open_app(vm, PAINT, "Desenho")
    sheet = (x + 118, y + 54)
    vm.click(x + 40, y + 44 + 8 + 3 * 30 + 12)  # retângulo
    vm.drag((sheet[0] + 50, sheet[1] + 50), (sheet[0] + 150, sheet[1] + 120))
    vm.click(x + 40, y + 44 + 8 + 5 * 30 + 12)  # balde
    vm.click(x + 18, y + 44 + 270 + 23 + 8)  # vermelho
    vm.click(sheet[0] + 100, sheet[1] + 80)
    inside = (sheet[0] + 60, sheet[1] + 60, 35, 50)
    eventually("o balde enche só o retângulo", lambda: vm.picture().count(0xE5484D, inside) == 35 * 50)
    check("e não sai dele", vm.picture().at(sheet[0] + 20, sheet[1] + 20) == 0xFFFFFF)
    vm.keys("ctrl-s")
    vm.keys(*["backspace"] * 3)
    vm.type("bmp\n")
    eventually("guarda uma imagem", lambda: "806454  desenho.bmp" in vm.run("ls"))
    close(vm, "Desenho")
    opening(vm, "Desenho", lambda: vm.run("open desenho.bmp"))
    x, y = vm.window()
    sheet = (x + 118, y + 54)
    check("e volta a abri-la", vm.picture().at(sheet[0] + 100, sheet[1] + 80) == 0xE5484D)

    vm.click(x + 40, y + 44 + 8 + 6 * 30 + 12)  # recortar
    vm.drag((sheet[0] + 60, sheet[1] + 60), (sheet[0] + 99, sheet[1] + 89))
    eventually("recorta", lambda: vm.picture().count(0xE5484D, (sheet[0], sheet[1], 100, 100)) == 40 * 30)
    vm.keys("ctrl-shift-s")
    vm.keys(*["backspace"] * 11)
    vm.type("corte\n")
    eventually("guarda em PNG", lambda: "corte.png" in vm.run("ls"))
    vm.keys("ctrl-z")
    eventually("desfaz o recorte", lambda: vm.picture().count(0xE5484D, (sheet[0], sheet[1], 160, 125)) > 5000)
    vm.click(x + 40, y + 44 + 370 + 12)  # sem fundo
    vm.keys("ctrl-shift-s")
    vm.keys(*["backspace"] * 9)
    vm.type("exemplos")
    vm.keys("shift-7")
    vm.type("solto\n")
    eventually("guarda sem o papel à volta", lambda: "solto.png" in vm.run("ls exemplos"))
    vm.keys("ctrl-o")
    vm.type("corte.png\n")
    vm.keys("ctrl-o")
    vm.type("corte.png\n")
    eventually("e abre o PNG", lambda: vm.picture().count(0xE5484D, (sheet[0], sheet[1], 160, 125)) == 40 * 30)

    close(vm, "Desenho")


def sprites(vm: Desktop) -> None:
    """Imagens com partes transparentes, desenhadas por um programa."""
    vm.save("exemplos/imagens.vibe", 'window("Imagens", 420, 300)\nlet n = 0\nwhile frame(16) {\nif held("a") and n < 100 { n += 1 }\nclear(0x2060c0)\nrect(0, 0, 420, 90, 0xf0e010)\ndraw("explosao.png", 13, 50, 72, -72)\ndraw("explosao.png", 401, 10)\ndraw("nave.png", 200 + n, 200)\ndraw("solto.png", 40, 130, 320, 210)\nlabel(10, 260, "{picture_width("nave.png")}", 16, white)\n}')
    opening(vm, "Editor", lambda: vm.run("open exemplos/imagens.vibe"))
    x, y = opening(vm, "vibe", lambda: vm.keys("ctrl-r"))
    time.sleep(0.3)
    # Está guardada sem filtros: cada linha é um zero e os pontos.
    data = Path("programs/exemplos/explosao.png").read_bytes()
    start = data.index(b"IDAT")
    raw = zlib.decompress(data[start + 4:start + 4 + int.from_bytes(data[start - 4:start], "big")])
    boom = [[raw[row * 97 + 1 + column * 4:][:4] for column in range(24)] for row in range(24)]

    def mixed(under: int, dot: bytes) -> int:
        return sum((dot[index] * dot[3] + (under >> shift & 255) * (255 - dot[3]) + 127) // 255 << shift for index, shift in enumerate((16, 8, 0)))

    def wrong(left: int, top: int, size: int, flipped: bool) -> int:
        shown, bad = vm.picture(), 0
        for row in range(size):
            for column in range(min(size, 420 - left)):
                across, down = column * 24 // size, row * 24 // size
                under = 0xF0E010 if top + row < 90 else 0x2060C0
                bad += shown.at(x + left + column, y + top + row) != mixed(under, boom[23 - down if flipped else down][across])
        return bad

    check("mistura uma imagem com o que está por baixo", wrong(13, 50, 72, True) == 0, wrong(13, 50, 72, True))
    check("e corta-a na beira da janela", wrong(401, 10, 24, False) == 0)
    shown = vm.picture()
    check("do Desenho vem só o que se pintou", (shown.at(x + 45, y + 135), shown.at(x + 90, y + 170)) == (0x2060C0, 0xE5484D), hex(shown.at(x + 90, y + 170)))
    ship = lambda left: vm.picture().at(x + left + 7, y + 200)
    check("desenha no sítio", ship(200) == 0xECF0FF)
    vm.hold("a", True)
    eventually("uma tecla em baixo conta enquanto lá estiver", lambda: ship(300) == 0xECF0FF)
    vm.hold("a", False)
    end_program(vm)
    vm.run("rm exemplos/imagens.vibe exemplos/solto.png")


def invaders(vm: Desktop) -> None:
    opening(vm, "Editor", lambda: vm.run("open exemplos/invasores.vibe"))
    x, y = opening(vm, "vibe", lambda: vm.keys("ctrl-r"))
    vm.hold("spc", True)
    vm.hold("left", True)
    points = (x + 12, y + 8, 30, 20)
    empty = vm.picture().count(0xFFFFFF, points)
    eventually("a nave dispara e faz pontos", lambda: vm.picture().count(0xFFFFFF, points) not in (0, empty), 20)
    vm.hold("spc", False)
    vm.hold("left", False)
    end_program(vm)


def maze(vm: Desktop) -> None:
    opening(vm, "Editor", lambda: vm.run("open exemplos/labirinto.vibe"))
    x, y = opening(vm, "vibe", lambda: vm.keys("ctrl-r"))
    middle = (x + 140, y + 100, 200, 200)
    eventually("o labirinto tem paredes", lambda: len(set(crop(vm.picture(), middle))) > 30)
    before = crop(vm.picture(), middle)
    vm.hold("right", True)
    eventually("e dá para olhar à volta", lambda: crop(vm.picture(), middle) != before)
    vm.hold("right", False)
    end_program(vm)


def music(vm: Desktop) -> None:
    x, y = open_app(vm, MUSIC, "Música")
    vm.click(x + 81, y + 66)  # A nota mais aguda, no primeiro tempo.
    close(vm, "Música")
    written = vm.run("cat /batida.musica")
    check("a batida fica escrita em notas", "\n@110bpm\n" in written, written)
    check("com a nota que se marcou", re.search(r"@:0\.25 mi5 ", written), written)
    x, y = opening(vm, "Música", lambda: vm.run("open /batida.musica"))
    vm.click(x + 81, y + 66)
    close(vm, "Música")
    check("e volta a abrir como estava", vm.run("cat /batida.musica") == written.replace("mi5", "-  ", 1))


def photograph(vm: Desktop) -> None:
    vm.keys("f12")
    eventually("F12 guarda uma fotografia do ecrã", lambda: ".png" in vm.run("ls /capturas"))
    check("screenshot também", vm.run("screenshot foto.png") == "/foto.png\n")
    x, y = opening(vm, "avegador", lambda: vm.run("open foto.png"))
    paper = vm.picture().at(x + 20, y + 100)
    eventually("e abre-se no Navegador", lambda: vm.picture().count(paper, (x + 100, y + 100, 600, 300)) == 0)
    close(vm, "avegador")


def filmed(vm: Desktop, outside: Path) -> None:
    """Grava-se o ecrã num GIF, que outro programa lê, e no fim tem de se ver o mesmo."""
    sign = (690, 0, 200, 28)
    count = lambda: vm.picture().count(0xFF6B6B, sign)
    vm.keys("shift-f12")
    eventually("um sinal diz que se está a gravar", lambda: count() > 40)
    began = time.time()
    x, y = open_app(vm, CALCULATOR, "Calculadora")
    for key in "12.5+3":
        vm.type(key) if key != "+" else vm.keys("shift-equal")
        time.sleep(0.15)
    time.sleep(0.5)
    shown = vm.picture()
    vm.keys("shift-f12")
    eventually("e desaparece quando se para", lambda: count() == 0)
    lasted = (time.time() - began) * 1000
    eventually("fica em /capturas", lambda: ".gif" in vm.run("ls /capturas"))
    vm.run("share put capturas")
    path = next((outside / "capturas").glob("*.gif"))
    width, height, all = gif.frames(path.read_bytes())
    check("tem o tamanho do ecrã", (width, height) == (shown.width, shown.height), (width, height))
    check("tem muitas imagens e o tempo certo", len(all) >= 5 and lasted - 1500 < sum(wait for wait, _ in all) < lasted + 2500, (len(all), lasted, sum(wait for wait, _ in all)))
    # Sem a barra de cima, onde o relógio anda e está o sinal.
    ours, theirs = all[-1][1][28 * width * 3:], shown.pixels[28 * width * 3:]
    away = sorted(abs(a - b) for a, b in zip(ours, theirs))
    check("e no fim vê-se o mesmo", away[len(away) * 99 // 100] <= 12 and away[-1] <= 90, (away[len(away) * 99 // 100], away[-1]))
    last = Picture(b"P6\n%d %d\n255\n" % (width, height) + all[-1][1])
    check("menos o sinal", last.count(0xFF6B6B, sign) == 0 and max(last.pixels[:3]) < 60)
    close(vm, "Calculadora")
    # Só uma janela, com o menu dela, e o ficheiro que se quiser no terminal.
    check("record começa", "record outra vez" in vm.run("record curto.gif"))
    check("e record outra vez guarda", vm.run("record") == "/curto.gif\n")
    check("e não se engana com o nome", vm.run("ls /curto.gif") != "" and "ERRO" not in vm.run("record /nao/existe.gif") and vm.run("record").startswith("ERRO"))


def snake(vm: Desktop) -> None:
    open_app(vm, SNAKE, "Cobra")
    before = vm.picture().pixels
    vm.keys("up")
    eventually("a cobra anda", lambda: vm.picture().pixels != before)
    time.sleep(1.8)  # Nove casas até à parede, a 140 ms cada.
    x, y = vm.window()
    check("bate na parede", vm.picture().at(x + 145, y + 200) not in (0x1A2A22, 0x1D2F26))
    close(vm, "Cobra")


def crashes(qemu: str, image: str, folder: str) -> None:
    for kind in ["excecao", "recursao tarefa"]:
        with Desktop(qemu, image, folder) as vm:
            vm.boot()
            vm.run("open calculadora")
            vm.send(f"crash {kind}\r")
            vm.until("Fim do log.\n")
            eventually(f"crash {kind}: o ecrã diz o que aconteceu", lambda: vm.picture().count(0x3A1B2B, (100, 400, 100, 100)) == 10_000)


def sheet(vm: Desktop) -> None:
    vm.save("gastos.csv", "pão;2;3\nleite;1,5;4\nchá;;")
    x, y = opening(vm, "Folha", lambda: vm.run("open gastos.csv"))
    # Escreve =B1*C1 em D1, carregando nas células, e repete a conta nas linhas de baixo.
    vm.click(x + 48 + 3 * 88 + 40, y + 106)
    vm.keys("shift-0")
    vm.click(x + 48 + 88 + 40, y + 106)
    vm.keys("shift-bracket_left")
    vm.click(x + 48 + 2 * 88 + 40, y + 106)
    vm.keys("ret", "up", "shift-down", "ctrl-d", "down")
    vm.keys("shift-0")
    vm.type("soma")
    vm.keys("shift-8")
    vm.drag((x + 48 + 3 * 88 + 40, y + 106), (x + 48 + 3 * 88 + 40, y + 130))
    vm.keys("shift-9", "ret", "ctrl-s")
    eventually("a folha guarda as contas", lambda: vm.run("cat gastos.csv") == "pão;2;3;=B1*C1\nleite;1,5;4;=B2*C2\nchá;;;=soma(D1:D2)\n")
    vm.keys("ctrl-z", "ctrl-s")
    eventually("e desfaz", lambda: "soma" not in vm.run("cat gastos.csv"))
    vm.keys("ctrl-a")
    bars = lambda: vm.picture().count(0x7C6CFF, (x, y + 560 - 28 - 190, 800, 190))
    before = bars()
    vm.click(x + 10 + sum(len(name) * 8 + 32 for name in ["Novo", "Guardar", "Guardar como", "Desfazer", "Refazer", "Ordenar"]) + 20, y + 20)
    eventually("o gráfico tem barras", lambda: bars() > before + 100)
    close(vm, "Folha")


def notes(vm: Desktop) -> None:
    left, buttons = 216 + 30, ["←", "Nova", "Hoje", "Mudar nome", "Apagar", "Título", "Lista", "Tarefa", "Negrito", "Código", "Exportar HTML"]
    place = lambda name: 10 + sum(len(other) * 8 + 32 for other in buttons[: buttons.index(name)]) + 14
    file = lambda name: vm.run(f'cat "notas/{name}.md"')
    x, y = open_app(vm, NOTES, "Notas")
    # Na faixa do fundo está o nome da nota aberta.
    name = lambda: crop(vm.picture(), (x, y + 572, 400, 28))
    check("a primeira vez traz uma nota", "- [ ] Carregar nesta caixa" in file("Bem-vindo"))
    # Também se aprende Assembly, com código que corre ali mesmo.
    vm.click(x + 60, y + 103)
    line = lambda: vm.picture().at(x + left - 11, y + 530)
    time.sleep(0.5)
    before = line()
    vm.click(x + left + 620, y + 337)
    eventually("o Assembly de uma nota corre", lambda: line() not in (before, 0xFF6B6B, 0xF2B84B))
    check("e fica num .s", "Aprender Assembly.s" in vm.run("ls notas/codigo"))
    vm.click(x + 60, y + 155)
    time.sleep(0.5)
    vm.click(x + left + 8, y + 272)
    eventually("um clique na caixa marca a tarefa", lambda: "- [x] Carregar nesta caixa" in file("Bem-vindo"))
    # O texto que se escreve guarda-se sozinho, e Enter continua a lista.
    vm.click(x + place("Nova"), y + 20)
    vm.type("compras\n")
    vm.click(x + place("Tarefa"), y + 20)
    vm.type("ovos\nsabonete\n\n")
    eventually("escreve uma lista", lambda: file("compras") == "# compras\n\n- [ ] ovos\n- [ ] sabonete\n")
    shopping = name()
    vm.save("notas/Casa.md", "ver [[Compras]]\n```vibe\nfor i in 0..3 { print(i * 111) }\nprint(1 / 0)\n```")
    time.sleep(1.3)  # Vai espreitando o disco de segundo a segundo.
    vm.click(x + 60, y + 181)
    eventually("a coluna da esquerda muda de nota", lambda: name() != shopping)
    house = name()
    vm.click(x + left + 5 * 8, y + 68)
    eventually("uma ligação abre a outra nota", lambda: name() == shopping)
    vm.click(x + place("Mudar nome"), y + 20)
    vm.type(" de hoje\n")
    eventually("mudar o nome acerta as ligações", lambda: "[[compras de hoje]]" in file("Casa"))
    vm.click(x + place("←"), y + 20)
    eventually("a seta volta atrás", lambda: name() == house)
    # Correr mostra por baixo três linhas e o erro.
    bad = lambda: vm.picture().count(0xFF6B6B, (x + left - 12, y + 160, 600, 200))
    check("ainda não correu nada", bad() == 0)
    vm.click(x + left + 620, y + 90)
    eventually("o código corre dentro da nota", lambda: bad() > 100)
    check("e fica guardado ao lado", vm.run("ls notas/codigo").strip().endswith("Casa.vibe"))
    vm.click(x + place("Apagar"), y + 20)
    eventually("apagar", lambda: "Casa.md" not in vm.run("ls notas"))
    vm.click(x + place("Exportar HTML"), y + 20)
    eventually("exporta uma nota em HTML", lambda: ".html" in vm.run("ls notas") or ".html" in vm.run("ls /notas"))
    vm.run("write /python-nota.py print(\"ola python\")")
    check("corre um bloco Python pelo runtime da nota", "ola python" in vm.run("python /python-nota.py"), vm.run("python /python-nota.py"))
    vm.keys("ctrl-f")
    vm.type("sabonete\n")
    eventually("procura em todas as notas", lambda: vm.picture().count(0x3F3A78, (x + left, y + 60, 600, 100)) > 100)
    vm.type("x")
    close(vm, "Notas")
    check("fechar também guarda", "- [ ] x" in file("compras de hoje"))


def search(vm: Desktop) -> None:
    """Ctrl+Espaço procura em todo o lado."""
    looking = lambda: "Procurar" in vm.run("tasks")
    def look(text: str) -> None:
        vm.keys("ctrl-spc")
        eventually("abre a procura", looking)
        vm.type(text)
        time.sleep(0.5)
    vm.save("receita.txt", "Bolo da avó: quatro ovos e chocolate")
    # Quem já sabe o que quer não espera que a janela abra.
    vm.keys("ctrl-spc")
    vm.type("calcul")
    time.sleep(0.5)
    vm.keys("ret")
    eventually("Enter abre uma app", lambda: "Calculadora" in vm.run("tasks") and not looking())
    look("6-48")
    vm.keys("ret")
    eventually("ou copia uma conta", lambda: not looking())
    vm.keys("ctrl-v")
    time.sleep(0.2)
    close(vm, "Calculadora")
    look("chocolate\n")
    eventually("encontra o que está escrito num ficheiro", lambda: "Editor" in vm.run("tasks"))
    vm.keys("ctrl-a", "ctrl-v", "ctrl-s")
    eventually("e a conta cola-se", lambda: vm.run("cat receita.txt") == "-42\n")
    close(vm, "Editor")
    vm.save("script.py", "mensagem = 'painel'")
    look("painel")
    vm.keys("ret")
    eventually("a pesquisa encontra conteúdo em scripts Python", lambda: "Editor" in vm.run("tasks"))
    close(vm, "Editor")
    close(vm, "linha de comandos")
    look("receita")
    vm.keys("ctrl-spc")
    eventually("a mesma tecla fecha-a", lambda: not looking())
    look("exemplos")
    vm.click(20, 500)
    eventually("carregar fora também", lambda: not looking())


def shared(qemu: str, image: str, folder: str) -> None:
    """A pasta partilhada com o computador, na janela dos Ficheiros."""
    outside = Path(folder) / "partilha"
    (outside / "fotos").mkdir(parents=True)
    (outside / "fotos" / "praia.txt").write_text("sol\n")
    share = ("-fsdev", f"local,id=partilha,path={outside},security_model=none", "-device", "virtio-9p-device,fsdev=partilha,mount_tag=partilha")
    with Desktop(qemu, image, folder, extra=share) as vm:
        vm.boot()
        vm.run("write aaa.txt daqui")
        x, y = open_app(vm, FILES, "Ficheiros")
        button = lambda *before: vm.click(x + 10 + sum(len(name) * 8 + 32 for name in before) + 20, y + 20)
        vm.click(x + 100, y + 60)
        button("↑", "Nova pasta", "Novo ficheiro", "Mudar nome", "Apagar", "Versões")
        button("Ficheiros", "↑", "Trazer")
        eventually("Mandar põe um ficheiro no computador", lambda: (outside / "aaa.txt").exists() and (outside / "aaa.txt").read_text() == "daqui\n")
        # Entra na pasta das fotografias e traz o que lá está.
        time.sleep(0.5)
        vm.keys("down", "ret")
        vm.keys("down")
        button("Ficheiros", "↑")
        eventually("Trazer põe um ficheiro no vibeOS", lambda: vm.run("cat praia.txt") == "sol\n")
        button()
        close(vm, "Ficheiros")
        filmed(vm, outside)


def preferences(vm: Desktop) -> None:
    far = (2, 400)
    night = vm.picture().at(*far)
    x, y = open_app(vm, SETTINGS, "Definições")
    vm.click(x + 112 + 45, y + 21)
    vm.click(x + 16 + 60, y + 340)
    check("mostra o painel Sistema e Atualizar", "Definições" in vm.run("tasks"), vm.run("tasks"))
    vm.click(x + 16 + 45, y + 21)
    vm.click(x + 16 + 2 * 90 + 40, y + 60)
    eventually("muda o fundo", lambda: vm.picture().at(*far) != night)
    vm.click(x + 150 + 120 + 50, y + 220)
    vm.click(x + 200, y + 260)
    saved = lambda: vm.run("cat definicoes.txt")
    eventually("guarda as escolhas", lambda: all(line in saved() for line in ("fundo = Poente", "teclado = us", "hora = Açores")), 5)
    vm.click(x + 150 + 50, y + 220)
    eventually("e volta a mudá-las", lambda: "teclado = pt" in saved())
    before = vm.run("permissions")
    check("há uma autorização guardada", before.startswith("/perguntas/ver.vibe"), before)
    vm.click(x + 564 - 60, y + 354 + 10)
    eventually("esquece uma autorização", lambda: vm.run("permissions") == "")
    vm.click(x + 200, y + 140)
    vm.type("desenho.bmp\n")
    eventually("uma imagem também serve de fundo", lambda: vm.picture().at(*far) == 0xFFFFFF)
    close(vm, "Definições")
    check("e um nome errado não estraga nada", "nao existe" in vm.run("wallpaper nada.png") and vm.picture().at(*far) == 0xFFFFFF)
    vm.run("wallpaper noite")
    eventually("wallpaper faz o mesmo", lambda: vm.picture().at(*far) == night)


def widgets(vm: Desktop) -> None:
    """Os botões, campos e listas que a linguagem já traz."""
    opening(vm, "Editor", lambda: vm.run("open exemplos/despesas.vibe"))
    x, y = opening(vm, "vibe", lambda: vm.keys("ctrl-r"))
    saved = lambda: vm.run("cat exemplos/despesas.txt").split()
    vm.keys("tab")
    for what, cost in (("pizza", "12.5"), ("livro", "9"), ("cinema", "95")):
        # O teclado da QEMU só guarda 16 letras à espera: não vale a pena ir mais depressa.
        for part in (what, "\t", cost, "\n"):
            vm.keys("tab") if part == "\t" else vm.type(part)
            time.sleep(0.1)
    eventually("Tab e Enter chegam para preencher", lambda: saved() == ["pizza;12.5", "livro;9.0", "cinema;95.0"])
    vm.click(x + 80, y + 190)
    time.sleep(0.2)
    vm.keys("up")
    time.sleep(0.2)
    vm.click(x + 60, y + 339)
    eventually("um botão apaga a linha escolhida", lambda: saved() == ["livro;9.0", "cinema;95.0"])
    end_program(vm)


def pinned(vm: Desktop) -> None:
    """Um programa .vibe na barra de baixo, como se fosse uma app."""
    vm.save("meu.vibe", 'let a = [1]\nwindow("Meu", 300, 200)\nwhile frame(16) {\nif button("Rebenta") { print(a[5]) }\n}')
    x, y = open_app(vm, 0, "Ficheiros")
    vm.type("m")
    vm.click(x + 10 + sum(len(name) * 8 + 32 for name in ("↑", "Nova pasta", "Novo ficheiro", "Mudar nome", "Apagar", "Versões", "Lixeira")) + 20, y + 20)
    eventually("os Ficheiros põem-no na barra", lambda: "barra = /meu.vibe" in vm.run("cat definicoes.txt"))
    close(vm, "Ficheiros")
    vm.run("mv meu.vibe exemplos/teu.vibe")
    check("se mudar de sítio a barra vai atrás", "barra = /exemplos/teu.vibe" in vm.run("cat definicoes.txt"))
    # Com mais um ícone e o risco, a barra cresceu para os dois lados.
    x, y = opening(vm, "vibe", lambda: vm.click(1280 // 2 + len(APPS) * 60 // 2 + 6, 756))
    check("abre sem terminal", "Terminal" not in vm.run("tasks"))
    vm.click(x + 40, y + 30)
    eventually("um erro fecha-o", lambda: "programa da barra" not in vm.run("tasks"))
    vm.run("pin exemplos/minas.vibe")
    icon = lambda index: (1280 // 2 + len(APPS) * 60 // 2 - 24 + index * 60, 756)
    vm.drag(icon(0), icon(1))
    eventually("arrastar na barra troca a ordem", lambda: "barra = /exemplos/minas.vibe | /exemplos/teu.vibe" in vm.run("cat definicoes.txt"))
    vm.drag(icon(0), (700, 400))
    eventually("arrastar para fora tira da barra", lambda: "barra = /exemplos/teu.vibe\n" in vm.run("cat definicoes.txt"))
    check("sem o abrir", "programa da barra" not in vm.run("tasks"))
    vm.run("unpin exemplos/teu.vibe")
    check("e sai da barra", vm.run("cat definicoes.txt").endswith("barra = \n"))


def memory(vm: Desktop) -> None:
    # Só agora, com tudo já usado uma vez: o disco e a cache dele também gastam RAM.
    before = used_memory(vm)
    for index, name in enumerate(["Ficheiros", "avegador", "Editor", "linha de comandos", "Calculadora", "Folha", "Notas", "Desenho", "Música", "Cobra", "Tarefas", "Definições"]):
        open_app(vm, index, name)
        close(vm, name)
    check("fechar as janelas devolve a memória", used_memory(vm) - before < 230, used_memory(vm) - before)


def windows(vm: Desktop) -> None:
    x, y = open_app(vm, TASKS, "Tarefas")
    vm.keys("down", "down")
    vm.click(x + 540, y + 138)
    time.sleep(0.5)
    check("Terminar selecciona e protege tarefas críticas", "Tarefas" in vm.run("tasks"), vm.run("tasks"))
    vm.drag((x + 200, y - 16), (x + 300, y + 34))
    time.sleep(0.2)
    check("arrastar pelo título", vm.window() == (x + 100, y + 50))
    x, y = vm.window()
    vm.drag((x + 640 - 5, y + 500 - 5), (x + 420, y + 300))
    time.sleep(0.4)
    check("mudar o tamanho pelo canto", vm.picture().count(0x1E212C, (x + 430, y + 100, 60, 100)) == 0)
    x, y = open_app(vm, CALCULATOR, "Calculadora")
    vm.drag((x + 200, y - 16), (0, 300))
    eventually("encostar à esquerda", lambda: corner(vm) == (0, 60))
    vm.keys("alt-right")
    eventually("Alt+seta encosta à direita", lambda: corner(vm) == (641, 60))
    vm.keys("alt-up")
    eventually("e ao ecrã todo", lambda: corner(vm) == (0, 60))
    vm.keys("alt-down")
    eventually("e volta ao que era", lambda: corner(vm) == (x, y))
    vm.drag((x + 200, y - 16), (700, 0))
    eventually("largar em cima ocupa o ecrã", lambda: corner(vm) == (0, 60))
    vm.drag((640, 44), (640, 344))
    eventually("puxar o título descola-a", lambda: corner(vm) == (640 - 170, 360))
    vm.keys("alt-tab", "alt-f4")
    eventually("Alt+Tab e Alt+F4", lambda: "Tarefas" not in vm.run("tasks") and "Calculadora" in vm.run("tasks"))
    number = re.search(r"^ *(\d+)  Calculadora", vm.run("tasks"), re.M)
    vm.run(f"kill {number[1]}")
    time.sleep(0.8)
    picture = vm.picture()
    check("a janela de uma tarefa morta desaparece", 0xFF6B6B not in (picture.at(px, py) for px in range(0, 1280, 3) for py in range(30, 700, 3)))


def menus(vm: Desktop) -> None:
    """O botão direito."""
    vm.right(100, 600)
    x, y = opening(vm, "Ficheiros", lambda: vm.keys("down", "down", "ret"))
    vm.save("zz-copy.txt", "texto")
    time.sleep(0.5)
    vm.keys("home", "z", "ctrl-c", "ctrl-v")
    eventually("Ficheiros copia e cola sem sobrescrever", lambda: "zz-copy - copia.txt" in vm.run("ls"))
    vm.keys("ctrl-f")
    vm.type("zz-copy")
    vm.keys("esc")
    vm.right(x + 200, y + 400)
    vm.keys("up", "ret")
    vm.type("menu.vibe\n")
    eventually("nos Ficheiros faz um novo", lambda: "menu.vibe" in vm.run("ls"))
    vm.keys("esc", "home", "m")
    vm.right(x + 200, y + 400)
    vm.keys("esc")
    check("Escape não faz nada", "menu.vibe" in vm.run("ls"))
    vm.click(1280 // 2 - len(APPS) * 60 // 2 + 30, 40)
    vm.right(1280 // 2 - len(APPS) * 60 // 2 + 30, 756)
    vm.keys("up", "ret")
    eventually("na barra de baixo, fecha", lambda: "Ficheiros" not in vm.run("tasks"))
    vm.run("write menu.txt abc")
    x, y = opening(vm, "Editor", lambda: vm.run("open menu.txt"))
    vm.keys("ctrl-a")
    vm.right(x + 300, y + 200)
    vm.keys("down", "down", "ret", "end", "ctrl-v", "ctrl-s")
    eventually("no Editor, copia", lambda: vm.run("cat menu.txt") == "abc\nabc\n")
    vm.right(x + 300, y - 16)
    vm.keys("down", "ret")
    eventually("no título, ocupa o ecrã", lambda: corner(vm) == (0, 60))
    close(vm, "Editor")


def peek(vm: Desktop) -> None:
    """Espaço nos Ficheiros mostra o que está escolhido, sem abrir nenhuma app."""
    x, y = opening(vm, "Ficheiros", lambda: vm.run("open exemplos"))
    vm.keys("n", "spc")
    # A nave tem 16 × 13 pontos, e cada um fica com 8 de lado.
    left, top = x + (820 - 16 * 8) // 2, y + 40 + (392 - 13 * 8) // 2
    eventually("espreitar uma imagem", lambda: vm.picture().at(left + 7 * 8 + 4, top + 4) == 0xECF0FF)
    PROGRAM = 0xB7A5FF
    middle = (x + 10, y + 60, 700, 350)
    vm.keys("home")
    eventually("as setas passam ao ficheiro seguinte", lambda: vm.picture().at(left + 7 * 8 + 4, top + 4) != 0xECF0FF)
    # O primeiro com esta letra é o despesas.txt, que outro teste deixou; o segundo é o programa.
    vm.keys("d", "d")
    eventually("um programa aparece com cores", lambda: vm.picture().count(PROGRAM, middle) > 50)
    vm.keys("spc")
    eventually("Espaço fecha", lambda: vm.picture().count(PROGRAM, middle) == 0)
    close(vm, "Ficheiros")
    # Uma imagem das que se mexem, aqui e num programa.
    vm.run("mkdir lume")
    vm.run("cp /exemplos/fogueira.gif /lume/fogueira.gif")
    x, y = opening(vm, "Ficheiros", lambda: vm.run("open lume"))
    vm.keys("f", "spc")
    seen = set()
    eventually("espreitar uma imagem que se mexe", lambda: seen.add(vm.picture().part((x + 10, y + 60, 700, 350))) or len(seen) > 3)
    vm.keys("spc")
    close(vm, "Ficheiros")
    vm.save("lume/ver.vibe", 'window("Lume", 300, 200)\nwhile frame(16) {\nclear(0x123456)\ndraw("fogueira.gif", 20, 20)\n}')
    opening(vm, "Editor", lambda: vm.run("open lume/ver.vibe"))
    opening(vm, "vibe", lambda: vm.keys("ctrl-r"))
    x, y = vm.window()
    seen.clear()
    eventually("num programa também se mexe", lambda: seen.add(vm.picture().part((x, y, 300, 200))) or len(seen) > 3)
    vm.click(x + 18, y - 16)
    eventually("e fecha-se", lambda: "vibe" not in vm.run("tasks"))
    close(vm, "Terminal")
    close(vm, "Editor")


def values(vm: Desktop) -> None:
    """O Editor mostra quanto valem as variáveis com o programa a correr."""
    vm.save("vivo.vibe", 'let n = 1\nlet nomes = ["ana"]\nwindow("Vivo", 200, 100)\nwhile frame(16) {\nif clicked() { nomes.push("rui") }\n}')
    x, y = opening(vm, "Editor", lambda: vm.run("open vivo.vibe"))
    # À direita da segunda linha: só o fundo, ou também letras.
    seen = lambda: len(set(crop(vm.picture(), (x + 200, y + 69, 300, 13)))) > 3
    check("antes de correr não há valores", not seen())
    left, top = opening(vm, "vibe", lambda: vm.keys("ctrl-r"))
    # As linhas em que se vê já quanto vale não o repetem.
    time.sleep(0.8)
    check("o que está à vista não se repete", not seen())
    vm.click(left + 50, top + 60)
    eventually("quando muda, aparece ao lado", seen)
    end_program(vm)


def swapped(vm: Desktop) -> None:
    """Guardar um programa que está a correr troca-lhe o código sem o recomeçar."""
    source = 'let n = 0\nlet cor = 0x2060c0\nwindow("Troca", 200, 100)\nn += 1\nfn pinta() {\nrect(0, 0, n * 20, 100, cor)\n}\nwhile frame(16) {\nif clicked() { n += 1 }\nclear(black)\npinta()\n}'
    vm.save("troca.vibe", source)
    opening(vm, "Editor", lambda: vm.run("open troca.vibe"))
    x, y = opening(vm, "vibe", lambda: vm.keys("ctrl-r"))
    for _ in range(3):
        vm.click(x + 150, y + 50)
        time.sleep(0.1)
    wide = lambda color: vm.picture().count(color, (x, y + 20, 200, 1))
    eventually("o programa conta os cliques", lambda: wide(0x2060C0) == 80)
    vm.save("outra.vibe", source.replace("0x2060c0", "0xe05020").replace("n * 20", "n * 30"))
    vm.run("cp outra.vibe troca.vibe")
    eventually("muda a cor e a função, e continua onde ia", lambda: wide(0xE05020) == 120)
    vm.run("append troca.vibe let let")
    time.sleep(0.6)
    vm.click(x + 180, y + 50)
    eventually("com um erro fica o que estava", lambda: wide(0xE05020) == 150)
    end_program(vm)


def pulled(vm: Desktop) -> None:
    """Puxar por um número ou por uma cor no Editor muda o programa que está a correr."""
    vm.save("puxa.vibe", 'let cor = 0x2060c0\nlet largo = 50\nwindow("Puxa", 200, 100)\nwhile frame(16) {\nclear(black)\nrect(0, 0, largo, 100, cor)\n}')
    left, top = opening(vm, "Editor", lambda: vm.run("open puxa.vibe"))
    x, y = opening(vm, "vibe", lambda: vm.keys("ctrl-r"))
    # A janela do programa sai de cima do texto.
    vm.drag((x + 100, y - 16), (1180, 500))
    time.sleep(0.2)
    x, y = vm.window()
    letter = lambda line, column: (left + 40 + column * 8 + 4, top + FIRST_LINE + line * 19 + 9)
    wide = lambda color: vm.picture().count(color, (x, y + 90, 200, 1))
    check("o programa está à vista", wide(0x2060C0) == 50, wide(0x2060C0))
    # O risco fica por baixo do número: 40 pontos são 12 passos.
    handle = (left + 40 + 12 * 8 - 8 + 85, top + FIRST_LINE + 2 * 19 + 4 + 14)
    around = (handle[0] - 40, handle[1] - 8, 80, 16)
    before = vm.picture().part(around)
    vm.click(*letter(1, 12))
    eventually("carregar num número mostra o risco", lambda: vm.picture().part(around) != before)
    vm.drag(handle, (handle[0] + 40, handle[1]))
    eventually("puxar pelo número alarga-o", lambda: wide(0x2060C0) == 62)
    eventually("e fica guardado", lambda: "let largo = 62\n" in vm.run("cat puxa.vibe"))
    # O canto de cima à direita do quadrado é a cor mais viva; o risco de baixo muda o tom.
    corner = (left + 40 + 10 * 8 - 8 + 10, top + FIRST_LINE + 19 + 4 + 10)
    around = (corner[0], corner[1], 192, 128)
    before = vm.picture().part(around)
    vm.click(*letter(0, 12))
    eventually("e numa cor mostra as cores", lambda: vm.picture().part(around) != before)
    vm.click(corner[0] + 191, corner[1])
    eventually("escolher a cor pinta-o", lambda: wide(0x0066FF) == 62)
    vm.click(corner[0], corner[1] + 128 + 10 + 8)
    eventually("e o tom também", lambda: wide(0xFF0000) == 62)
    vm.keys("ctrl-z", "ctrl-s")
    eventually("uma puxada desfaz-se de uma vez", lambda: wide(0xFF0000) == 0)
    vm.click(x + 150, y + 50)
    close(vm, "vibe")
    close(vm, "Editor")
    close(vm, "Terminal")


def hurried(vm: Desktop) -> None:
    """Uma mudança que chega enquanto a anterior ainda se compila também conta."""
    long = "".join(f"fn f{i}(a: int) -> int {{\nlet b = a * {i} + 1\nreturn b - a\n}}\n" for i in range(1200))
    for name, color in ("longo", "0x2060c0"), ("um", "0x30a040"), ("dois", "0xc02060"):
        vm.save(f"{name}.vibe", f'{long}let cor = {color}\nwindow("Longo", 200, 100)\nwhile frame(16) {{\nclear(cor)\n}}')
    opening(vm, "Editor", lambda: vm.run("open longo.vibe"))
    x, y = opening(vm, "vibe", lambda: vm.keys("ctrl-r"))
    shown = lambda color: vm.picture().count(color, (x, y + 20, 200, 1)) == 200
    eventually("o programa comprido corre", lambda: shown(0x2060C0))
    # O programa vê se mudou quatro vezes por segundo, e não se sabe quando.
    for wait in range(0, 300, 25):
        vm.run("cp um.vibe longo.vibe")
        time.sleep(wait / 1000)
        vm.run("cp dois.vibe longo.vibe")
        time.sleep(0.8)
        eventually(f"fica a última de duas mudanças, com {wait} ms entre elas", lambda: shown(0xC02060))
    close(vm, "vibe")
    close(vm, "Terminal")
    close(vm, "Editor")


def own_menus(vm: Desktop) -> None:
    """Um programa .vibe com um menu dele no botão direito."""
    vm.save("menu.vibe", 'let cor = 0x123456\nwindow("Menu", 300, 200)\nwhile frame(16) {\nclear(cor)\nif right_clicked() { menu(["Azul", "", "Verde"]) }\nmatch chosen() {\n"Azul" => cor = 0x2060c0\n"Verde" => cor = 0x20c060\n}\n}')
    vm.run("pin menu.vibe")
    x, y = opening(vm, "vibe", lambda: vm.click(1280 // 2 + len(APPS) * 60 // 2 + 6, 756))
    seen = lambda color: vm.picture().at(x + 10, y + 100) == color
    for row, color in ((20, 0x2060C0), (20 + 28 + 9, 0x20C060)):
        vm.right(x + 60, y + 40)
        time.sleep(0.2)
        vm.click(x + 60 + 30, y + 40 + row)
        eventually("o que se escolhe chega ao programa", lambda: seen(color))
    close(vm, "vibe")
    vm.run("unpin menu.vibe")


def assembly(vm: Desktop) -> None:
    """Escrever e correr Assembly no Editor."""
    vm.save("erro.s", "main: mov x0, #6\nmov x1, #7\nmul x2, x0, 1\nbrk #1\nldr x3, [x2]\nret")
    x, y = opening(vm, "Editor", lambda: vm.run("open erro.s"))
    red = lambda line: vm.picture().at(x + 1, y + FIRST_LINE + line * 19 + 9) == 0xFF6B6B
    eventually("um erro em Assembly fica logo a vermelho", lambda: red(2) and not red(0))
    vm.keys("ctrl-r")
    vm.keys("end", "backspace")
    vm.type("x1")
    eventually("e deixa de estar", lambda: not red(2))
    beside = lambda: crop(vm.picture(), (x + 40 + 9 * 8, y + FIRST_LINE + 3 * 19, 300, 19))
    before = beside()
    opening(vm, "linha de comandos", lambda: vm.keys("ctrl-r"))
    close(vm, "Terminal")
    eventually("ao correr, vê-se a linha onde rebentou", lambda: red(4))
    check("e os registos ao lado do brk", beside() != before)
    close(vm, "Editor")
    vm.run("pin exemplos/bola.s")
    x, y = opening(vm, "asm", lambda: vm.click(1280 // 2 + len(APPS) * 60 // 2 + 6, 756))
    ball = lambda: vm.picture().count(0xF5A623, (x, y, 480, 320))
    eventually("uma janela feita em Assembly", lambda: ball() > 1500)
    vm.keys("esc")
    eventually("que fecha com Escape", lambda: "asm" not in vm.run("tasks"))
    vm.run("unpin exemplos/bola.s")
    # Um jogo com macros, noutro ficheiro.
    vm.run("pin exemplos/raquete.s")
    x, y = opening(vm, "asm", lambda: vm.click(1280 // 2 + len(APPS) * 60 // 2 + 6, 756))
    best = lambda: crop(vm.picture(), (x + 336, y + 10, 40, 40))
    before = best()
    vm.hold("right", True)
    eventually("a raquete acerta na bola e faz um ponto", lambda: best() != before)
    vm.hold("right", False)
    vm.keys("esc")
    eventually("e fecha", lambda: "asm" not in vm.run("tasks"))
    vm.run("unpin exemplos/raquete.s")


def walking(vm: Desktop) -> None:
    """Andar num programa em Assembly linha a linha."""
    source = '''main: mov x19, #0
        ldr x20, =conta
        volta: add x19, x19, #1
        bl dobra
        1: ldxr x1, [x20]
        add x1, x1, #1
        stxr w2, x1, [x20]
        cbnz w2, 1b
        cmp x19, #5
        b.lt volta
        mov x0, x19
        mov x8, #EXIT
        svc #0
        dobra: lsl x0, x19, #1
        ret
        .data
        conta: .quad 0'''
    vm.save("passo.s", source)
    x, y = opening(vm, "Editor", lambda: vm.run("open passo.s"))

    def stops_at(what: str, line: int, *keys: str) -> None:
        vm.keys(*keys)
        eventually(what, lambda: vm.window() == (x, y) and vm.picture().at(x + 1, y + FIRST_LINE + line * 19 + 9) == 0x4FD18B)

    stops_at("Ctrl+P para no princípio, com o Editor à frente", 0, "ctrl-p")
    for line in (1, 2, 3):
        stops_at(f"e anda até à linha {line + 1}", line, "ctrl-p")
    for line in (13, 14, 4):
        stops_at(f"entra na função e volta: linha {line + 1}", line, "ctrl-p")
    stops_at("passa um ldxr e o stxr dele de uma vez", 7, "ctrl-p")
    for line in (8, 9, 2, 3):
        stops_at(f"dá a volta: linha {line + 1}", line, "ctrl-p")
    stops_at("com shift não entra na função", 4, "ctrl-shift-p")
    vm.click(x + 20, y + FIRST_LINE + 10 * 19 + 9)
    stops_at("continua até à linha marcada", 10, "ctrl-r")
    vm.keys("ctrl-r")
    eventually("e daí até ao fim", lambda: "asm" not in vm.run("tasks"))
    check("corre tudo como se ninguém estivesse a ver", "acabou com o codigo 5" in vm.run("log"))
    close(vm, "Editor")
    close(vm, "Terminal")
    # Um que nunca mais acaba.
    vm.save("fica.s", "main: add x0, x0, #1\nadd x1, x1, #1\nb main")
    x, y = opening(vm, "Editor", lambda: vm.run("open fica.s"))
    vm.keys("ctrl-r")
    eventually("fica a correr", lambda: re.search(r"asm +a correr", vm.run("tasks")))
    vm.click(x + 100, y + 400)
    here = lambda: [line for line in range(3) if vm.picture().at(x + 1, y + FIRST_LINE + line * 19 + 9) == 0x4FD18B]
    vm.keys("ctrl-p")
    eventually("Ctrl+P para-o a meio", lambda: len(here()) == 1)
    vm.keys("ctrl-r")
    eventually("e segue", lambda: not here())
    vm.click(x + 20, y + FIRST_LINE + 1 * 19 + 9)
    eventually("marcar uma linha para-o lá", lambda: here() == [1])
    vm.click(x + 760 - 268 + 60, y + 44 + 8 + 2 * 36 + 14)
    eventually("e Acabar acaba com ele", lambda: "asm" not in vm.run("tasks"))
    close(vm, "Editor")
    close(vm, "Terminal")


def helping_assembly(vm: Desktop) -> None:
    """O Editor completa os nomes de um programa em Assembly e diz o que cada linha faz."""
    vm.save("nomes.s", "main: ldr x19, =conta_voltas\nret\n// Conta uma volta.\nconta_voltas: ret")
    x, y = opening(vm, "Editor", lambda: vm.run("open nomes.s"))
    explained = lambda: vm.picture().count(0x7C6CFF, (x + 8, y + 494, 500, 25))
    eventually("diz em baixo o que faz a linha", lambda: explained() > 20)
    vm.keys("down", "down")
    eventually("e nada num comentário", lambda: explained() == 0)
    vm.keys("up", "end")
    vm.type("\ncbz x19, cont")
    eventually("sugere os nomes do programa", lambda: vm.picture().count(0x4A4680, (x, y + 40, 760, 450)) > 1000)
    vm.keys("tab", "ctrl-s")
    eventually("Tab completa o nome", lambda: "\ncbz x19, conta_voltas\n" in vm.run("cat nomes.s"))
    vm.keys("ctrl-b")
    vm.type("a")
    vm.keys("ctrl-s")
    eventually("Ctrl+B vai ter com o sítio onde foi escrito", lambda: "\naconta_voltas: ret" in vm.run("cat nomes.s"))
    close(vm, "Editor")


def many_at_once(vm: Desktop) -> None:
    """Assembly que faz a mesma conta a vários números de uma vez."""
    vm.save("varios.s", "main: movi v1.4s, #5\nadd v2.4s, v1.4s, v1.4s\nmov v2.s[1], wzr\nscvtf v3.2d, v3.2d\nfmov v3.2d, #2.5\nbrk #1\nret")
    said = vm.run("varios.s")
    check("mostra os vetores com a forma deles", all(part in said for part in ("v1.4s 4 × 5", "v2.4s 10 0 10 10", "v3.2d 2 × 2.5")), said)
    vm.run("open exemplos/fogo.s")
    eventually("abre o fogo.s", lambda: "Editor" in vm.run("tasks"))
    x, y = opening(vm, "asm", lambda: vm.keys("ctrl-r"))
    # O amarelo é o ponto mais quente antes de o azul começar.
    hot = lambda top: vm.picture().count(0xFFFF00, (x, y + top, 432, 60))
    eventually("o fogo arde em baixo", lambda: hot(240) > 100)
    check("e não em cima", hot(0) == 0)
    vm.drag((x + 100, y + 30), (x + 200, y + 30))
    eventually("o rato acende-o", lambda: vm.picture().count(0x000000, (x, y, 432, 60)) < 432 * 60 - 200)
    vm.keys("esc")
    eventually("Escape apaga-o", lambda: "asm" not in vm.run("tasks"))
    close(vm, "Terminal")
    close(vm, "Editor")


def walking_vibe(vm: Desktop) -> None:
    """O mesmo num programa em .vibe, com as variáveis à vista."""
    source = '''let notas = [12, 15, 9]
        let total = 0
        fn dobro(n: int) -> int {
            let r = n * 2
            return r
        }
        fn fib(n: int) -> int {
            if n < 2 { return n }
            return fib(n - 1) + fib(n - 2)
        }
        for nota in notas {
            total = total + dobro(nota)
        }
        total = total + fib(12)
        let altas = notas.filter(n => n > 10)
        print("{total} {altas}")'''
    vm.save("passo.vibe", source)
    x, y = opening(vm, "Editor", lambda: vm.run("open passo.vibe"))

    def is_at(line: int) -> bool:
        return vm.window() == (x, y) and vm.picture().at(x + 1, y + FIRST_LINE + line * 19 + 9) == 0x4FD18B

    def stops_at(what: str, line: int, *keys: str) -> None:
        vm.keys(*keys)
        eventually(what, lambda: is_at(line), timeout=10)

    stops_at("um .vibe também para no princípio", 0, "ctrl-p")
    for line in (1, 10, 11):
        stops_at(f"e anda até à linha {line + 1}", line, "ctrl-p")
    for line in (3, 4, 10, 11):
        stops_at(f"entra na função e volta: linha {line + 1}", line, "ctrl-p")
    # A linha amarela das variáveis que acabaram de mudar.
    check("a coluna mostra a variável que mudou", vm.picture().count(0x3A3222, (x + 760 - 268, y + 150, 268, 200)) > 1000)
    for line in (10, 11, 10, 13):
        stops_at(f"com shift não entra: linha {line + 1}", line, "ctrl-shift-p")
    stops_at("nem numa que se chama a si própria", 14, "ctrl-shift-p")
    vm.keys("ctrl-r")
    eventually("sem mais paragens, chega ao fim", lambda: not re.search(r"vibe +a espera", vm.run("tasks")))
    check("com o resultado certo", vm.run("vibe passo.vibe") == "216 [12, 15]\n")
    vm.click(x + 20, y + FIRST_LINE + 7 * 19 + 9)
    vm.keys("ctrl-r")
    eventually("para na linha marcada, dentro da função", lambda: is_at(7), timeout=10)
    vm.click(x + 20, y + FIRST_LINE + 7 * 19 + 9)
    vm.click(x + 200, y + FIRST_LINE + 14 * 19 + 9)
    stops_at("vai até ao cursor", 14, "ctrl-k")
    vm.keys("ctrl-r")
    eventually("e daí até ao fim", lambda: "vibe" not in vm.run("tasks"))
    close(vm, "Editor")
    # Correu-se duas vezes, e cada uma abriu o seu.
    before = corner(vm)
    vm.click(before[0] + 18, before[1] - 16)
    eventually("fecha um Terminal", lambda: corner(vm) not in (None, before))
    close(vm, "Terminal")
    # Um jogo passa o tempo à espera da imagem seguinte.
    vm.save("anda.vibe", '''window("Anda", 200, 100)
        let x = 0
        while frame(60) {
            x = x + 1
            clear(0)
            circle(x % 200, 50, 10, 0xffffff)
        }''')
    x, y = opening(vm, "Editor", lambda: vm.run("open anda.vibe"))
    vm.keys("ctrl-r")
    eventually("um jogo fica a correr", lambda: "Anda" in vm.run("tasks") or corner(vm) not in (None, (x, y)))
    vm.click(x + 300, y - 16)
    vm.keys("ctrl-p")
    eventually("Ctrl+P para-o a meio", lambda: any(is_at(line) for line in range(2, 6)), timeout=10)
    vm.keys("ctrl-r")
    eventually("e segue", lambda: not any(is_at(line) for line in range(7)))
    vm.click(x + 20, y + FIRST_LINE + 3 * 19 + 9)
    eventually("marcar uma linha para-o lá", lambda: is_at(3), timeout=10)
    vm.click(x + 760 - 268 + 60, y + 44 + 8 + 2 * 36 + 14)
    eventually("e Acabar acaba com ele", lambda: "vibe" not in vm.run("tasks"))
    close(vm, "Editor")
    close(vm, "Terminal")


def tidy(vm: Desktop) -> None:
    """Ctrl+I arruma o programa que se está a escrever."""
    vm.run("write torto.vibe if 1<2{")
    vm.run("append torto.vibe print(3*4 , 5)")
    vm.run("append torto.vibe }")
    opening(vm, "Editor", lambda: vm.run("open torto.vibe"))
    vm.keys("ctrl-i", "ctrl-s")
    eventually("arruma os espaços", lambda: vm.run("cat torto.vibe") == "if 1 < 2 {\n    print(3 * 4, 5)\n}\n")
    vm.keys("ctrl-z", "ctrl-s")
    eventually("e volta atrás", lambda: vm.run("cat torto.vibe").startswith("if 1<2{"))
    close(vm, "Editor")


def tables(vm: Desktop) -> None:
    """Três mesas, cada uma com as suas janelas."""
    open_app(vm, CALCULATOR, "Calculadora")
    vm.keys("ctrl-alt-right")
    eventually("outra mesa está vazia", lambda: corner(vm) is None and "Calculadora" in vm.run("tasks"))
    open_app(vm, FILES, "Ficheiros")
    vm.keys("ctrl-alt-shift-left")
    eventually("traz-se a janela da frente", lambda: corner(vm) is not None)
    close(vm, "Ficheiros")
    eventually("e por baixo está a que lá ficou", lambda: corner(vm) is not None)
    vm.click(1280 // 2 + 26, 14)
    eventually("a barra de cima também muda", lambda: corner(vm) is None)
    vm.click(1280 // 2 - 26, 14)
    eventually("e volta", lambda: corner(vm) is not None)
    close(vm, "Calculadora")


def main() -> None:
    if len(sys.argv) != 4:
        raise SystemExit("Uso: smoke_desktop.py <qemu> <kernel> <kernel_que_falha>")
    with tempfile.TemporaryDirectory() as folder, Desktop(sys.argv[1], sys.argv[2], folder) as vm:
        check("arranca com ecrã", "\nECRA OK\n" in vm.boot())
        time.sleep(0.5)
        calculator(vm)
        terminal(vm)
        editor(vm)
        programs(vm)
        permissions(vm)
        mistakes(vm)
        guesses(vm)
        browser(vm)
        paint(vm)
        sprites(vm)
        widgets(vm)
        pinned(vm)
        invaders(vm)
        maze(vm)
        music(vm)
        photograph(vm)
        sheet(vm)
        notes(vm)
        search(vm)
        snake(vm)
        preferences(vm)
        memory(vm)
        tables(vm)
        menus(vm)
        tidy(vm)
        values(vm)
        swapped(vm)
        pulled(vm)
        hurried(vm)
        own_menus(vm)
        assembly(vm)
        walking(vm)
        walking_vibe(vm)
        helping_assembly(vm)
        many_at_once(vm)
        peek(vm)
        windows(vm)
        check("nada falhou às escondidas", "KERNEL" not in vm.run("log"))
    with tempfile.TemporaryDirectory() as folder:
        shared(sys.argv[1], sys.argv[2], folder)
        crashes(sys.argv[1], sys.argv[3], folder)


if __name__ == "__main__":
    main()
