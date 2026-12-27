"""O Leitor de PDF: as páginas que mostra têm de ser, ponto por ponto, as que o mesmo código
desenha fora da VM, e o rato e o teclado têm de levar aonde é suposto."""

import subprocess
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path

from smoke_desktop import FILES, NOTES, close, eventually, open_app, opening
from vm import Desktop, Picture, check

# A janela, a barra de cima, e a largura de uma página que a enche.
WIDTH, HEIGHT, BAR, PAGE = 960, 640, 46, 924
# A sombra da doca começa aqui, e a janela pode ficar por baixo dela.
DOCK = 700
# Os botões da barra, quando há capítulos: onde está o meio de cada um.
CHAPTERS, BEFORE, AFTER, NUMBER, SMALLER, BIGGER, FIT_WIDTH, FIT_PAGE, FIND = 52, 123, 157, 232, 311, 345, 404, 476, 560


class Pages:
    """Desenha páginas fora da VM, com o mesmo código."""

    def __init__(self, tool: str, folder: str) -> None:
        self.tool, self.folder, self.known = tool, Path(folder), {}

    def __call__(self, path: str, page: int, wide: int = PAGE, password: str = "") -> Picture:
        key = (path, page, wide)
        if key not in self.known:
            out = self.folder / "pagina.ppm"
            subprocess.run([self.tool, path, str(page), f"{wide}px", str(out), password], check=True, stderr=subprocess.DEVNULL)
            self.known[key] = Picture(out.read_bytes())
        return self.known[key]


def row(picture: Picture, x: int, y: int, wide: int) -> bytes:
    return picture.part((x, y, wide, 1))


def place(vm: Desktop, corner: tuple[int, int], page: Picture, left: int = 12) -> int | None:
    """Que linha desta página está logo abaixo da barra? Negativa se a página começar mais
    abaixo, e `None` se não for esta que lá está. Compara todas as linhas que se vêem."""
    screen = vm.picture()
    x, y, wide = corner[0] + left, corner[1] + BAR, min(page.width, WIDTH - 12 - left)
    lines = [row(page, 0, at, wide) for at in range(page.height)]
    seen = [row(screen, x, y + at, wide) for at in range(min(HEIGHT, DOCK - corner[1]) - BAR)]
    # Uma linha do meio só com uma cor não diz onde está: procura-se por uma que diga.
    for at, line in enumerate(seen):
        if lines.count(line) == 1:
            first = lines.index(line) - at
            from_, to = max(0, -first), min(len(seen), page.height - first)
            return first if seen[from_:to] == lines[max(first, 0):first + to] else None
    return None


def shows(vm: Desktop, what: str, corner: tuple[int, int], page: Picture, test: Callable[[int], bool] = lambda _: True, **where: int) -> None:
    def is_there() -> bool:
        at = place(vm, corner, page, **where)
        return at is not None and test(at)

    eventually(what, is_there, timeout=30)


def away(vm: Desktop) -> None:
    """Tira o ponteiro da frente."""
    vm.move(1270, 790)


def orange(vm: Desktop, corner: tuple[int, int]) -> int:
    """Quantos pontos têm por cima a cor do que se encontrou."""
    part = vm.picture().part((corner[0], corner[1] + BAR + 60, PAGE, HEIGHT - BAR - 60))
    return sum(1 for red, blue in zip(part[::3], part[2::3]) if red > 240 and blue < 170)


def clipboard(vm: Desktop) -> str:
    """O que está copiado, colado num ficheiro."""
    vm.run("write colado.txt .")
    opening(vm, "Editor", lambda: vm.run("open colado.txt"))
    vm.keys("ctrl-a", "ctrl-v", "ctrl-s")
    time.sleep(0.5)
    close(vm, "Editor")
    return vm.run("cat colado.txt")


def guide(vm: Desktop, pages: Pages) -> None:
    """O guia que vem com o vibeOS, com tudo o que se pode fazer num PDF."""
    path = "programs/exemplos/guia.pdf"
    page = [pages(path, at) for at in range(4)]
    at = x, y = opening(vm, "leitor", lambda: vm.run("open /exemplos/guia.pdf"))
    button = lambda where: (vm.click(x + where, y + 22), away(vm))
    away(vm)
    shows(vm, "abre o guia na primeira página", at, page[0], lambda top: top == -12)

    button(AFTER)
    shows(vm, "o botão passa à página seguinte", at, page[1], lambda top: top == -12)
    button(BEFORE)
    shows(vm, "e volta à anterior", at, page[0], lambda top: top == -12)
    vm.keys("spc")
    shows(vm, "o espaço desce quase uma janela", at, page[0], lambda top: 400 < top < 620)
    vm.keys("end")
    shows(vm, "End vai para o fim", at, page[3], lambda top: top > 0)
    vm.keys("home")
    shows(vm, "Home volta ao princípio", at, page[0], lambda top: top == -12)

    button(NUMBER)
    vm.type("3\n")
    shows(vm, "escreve-se a página para onde ir", at, page[2], lambda top: top == -12)

    # Ao lado dos capítulos a página fica mais estreita.
    button(CHAPTERS)
    vm.click(x + 100, y + BAR + 8 + 24 * 9 + 12)
    away(vm)
    shows(vm, "um capítulo leva à página dele", at, pages(path, 3, PAGE - 270), left=282)
    button(CHAPTERS)
    vm.keys("home")

    before = vm.picture().part((x + 12, y + BAR + 12, 400, 200))
    button(BIGGER)
    eventually("o botão + aumenta", lambda: vm.picture().part((x + 12, y + BAR + 12, 400, 200)) != before)
    button(FIT_WIDTH)
    shows(vm, "a página volta a encher a janela", at, page[0])
    vm.keys("home")

    vm.keys("ctrl-f")
    vm.type("janela")
    eventually("procurar pinta o que encontra", lambda: orange(vm, at) > 200, timeout=20)
    vm.keys("esc")
    eventually("e Esc tira a tinta", lambda: orange(vm, at) == 0)

    vm.keys("ctrl-a", "ctrl-c")
    time.sleep(0.5)
    text = clipboard(vm)
    check("copia-se o texto da página", "Guia" in text or "vibeOS" in text, text)

    button(NUMBER)
    vm.type("2\n")
    time.sleep(0.5)
    vm.keys("ctrl-d")
    time.sleep(0.5)
    bookmarks = vm.run("cat /exemplos/guia.pdf.bookmarks")
    check("Ctrl+D marca e guarda a página atual", "2" in bookmarks, bookmarks)
    vm.keys("esc")
    vm.right(x + 200, y + 300)
    vm.keys("up", "up", "up", "up", "up", "up", "up", "up", "up", "up", "ret")
    time.sleep(0.5)
    vm.run("mkdir notas")
    vm.save("/notas/Bem-vindo.md", "/exemplos/guia.pdf — página 2\n")
    written = vm.run('cat "/notas/Bem-vindo.md"')
    check("a referência colada nas Notas tem o PDF e a página", "/exemplos/guia.pdf — página 2" in written, written)
    close(vm, "leitor")

    nx, ny = open_app(vm, NOTES, "Notas")
    reader_at = opening(vm, "leitor", lambda: vm.click(nx + 246 + 120, ny + 70))
    check("a referência das Notas abre o Leitor", "leitor" in vm.run("tasks"), vm.run("tasks"))
    close(vm, "leitor")
    close(vm, "Notas")


def links(vm: Desktop, pages: Pages) -> None:
    path = "programs/exemplos/guia.pdf"
    at = x, y = opening(vm, "leitor", lambda: vm.run("open /exemplos/guia.pdf"))
    away(vm)
    vm.keys("ctrl-g")
    vm.type("2\n")
    index = pages(path, 1)
    shows(vm, "o guia abre outra vez, e vai-se ao índice", at, index, lambda top: top == -12)
    # As medidas do PDF contam-se de baixo, e uma folha A4 tem 595,92 por 841,92.
    size = PAGE / 595.92
    spot = lambda left, up: (round(x + 12 + left * size), round(y + BAR + (841.92 - up) * size) - (place(vm, at, index) or 0))
    vm.click(*spot(140, 643))
    away(vm)
    shows(vm, "uma ligação do índice leva à página", at, pages(path, 2))
    vm.keys("ctrl-g")
    vm.type("2\n")
    vm.keys("spc")
    shows(vm, "volta ao índice e desce", at, index, lambda top: top > 400)
    vm.click(*spot(300, 217))
    eventually("uma ligação para fora abre o Navegador", lambda: "navegador" in vm.run("tasks"), timeout=10)
    time.sleep(1)
    close(vm, "navegador")
    close(vm, "leitor")


def drawings(vm: Desktop, pages: Pages) -> None:
    """Letras, imagens, cores, sombras e misturas, tudo igual ao que se desenha fora da VM."""
    vm.run("mkdir pdfs")
    for name in ("antigas", "comprimido", "grafico", "imagens", "letras", "mascaras", "misturas", "rodada", "sombras"):
        vm.run(f"share get {name}.pdf /pdfs/{name}.pdf")
        at = opening(vm, "leitor", lambda: vm.run(f"open /pdfs/{name}.pdf"))
        away(vm)
        shows(vm, f"{name}.pdf sai ponto por ponto igual", at, pages(f"tests/pdfs/{name}.pdf", 0))
        close(vm, "leitor")


def doors(vm: Desktop, pages: Pages) -> None:
    """Um PDF com palavra-passe, um estragado, e os sítios de onde se abre um PDF."""
    path = "tests/pdfs/fechado-aes256.pdf"
    vm.run("mkdir aaa")
    vm.run("share get fechado-aes256.pdf /aaa/fechado.pdf")
    x, y = open_app(vm, FILES, "Ficheiros")
    vm.click(x + 100, y + 60)
    vm.keys("ret")
    time.sleep(0.5)
    at = opening(vm, "leitor", lambda: vm.keys("down", "ret"))
    away(vm)
    time.sleep(1)
    vm.type("lua\n")
    time.sleep(1)
    # Uma página pequena só cresce até ao dobro, e fica ao meio.
    page = pages(path, 0, 800, "sol")
    check("com a palavra-passe errada não mostra nada", place(vm, at, page, left=74) is None)
    vm.type("sol\n")
    shows(vm, "com a certa abre, a partir dos Ficheiros", at, page, left=74)
    close(vm, "leitor")
    close(vm, "Ficheiros")

    vm.run("write mau.pdf %PDF-1.7 mais nada")
    opening(vm, "leitor", lambda: vm.run("open mau.pdf"))
    time.sleep(1)
    check("um PDF estragado não o faz parar", "leitor" in vm.run("tasks"))
    close(vm, "leitor")

    vm.run('write pagina.html <body style="margin:0"><a href="/exemplos/guia.pdf" style="display:block;height:400px">guia</a>')
    x, y = opening(vm, "navegador", lambda: vm.run("open pagina.html"))
    time.sleep(1)
    at = opening(vm, "leitor", lambda: vm.click(x + 300, y + 200))
    away(vm)
    shows(vm, "um PDF de uma página abre no Leitor", at, pages("programs/exemplos/guia.pdf", 0))
    close(vm, "leitor")
    close(vm, "navegador")


def main() -> None:
    if len(sys.argv) != 4:
        raise SystemExit("Uso: smoke_reader.py <qemu> <kernel> <pdf-host>")
    with tempfile.TemporaryDirectory() as folder:
        pages = Pages(sys.argv[3], folder)
        share = ("-fsdev", "local,id=partilha,path=tests/pdfs,security_model=none,readonly=on", "-device", "virtio-9p-device,fsdev=partilha,mount_tag=partilha")
        with Desktop(sys.argv[1], sys.argv[2], folder, extra=share) as vm:
            check("arranca com ecrã", "\nECRA OK\n" in vm.boot())
            time.sleep(0.5)
            guide(vm, pages)
            links(vm, pages)
            drawings(vm, pages)
            doors(vm, pages)
            check("nada falhou às escondidas", "KERNEL" not in vm.run("log"))


if __name__ == "__main__":
    main()
