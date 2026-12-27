"""Smoke test do sistema global de temas: comando theme, persistência e cores da barra."""

import sys
import tempfile
import time

from vm import Desktop, check

BAR_SAMPLE = (300, 14)


def eventually(what: str, test, timeout: float = 5) -> None:
    deadline = time.monotonic() + timeout
    while not (result := test()):
        if time.monotonic() > deadline:
            check(what, False)
        time.sleep(0.05)
    check(what, result)


def brightness(color: int) -> int:
    return ((color >> 16) & 0xFF) + ((color >> 8) & 0xFF) + (color & 0xFF)


def main() -> None:
    if len(sys.argv) != 3:
        raise SystemExit("Uso: smoke_theme.py <qemu> <kernel>")
    with tempfile.TemporaryDirectory() as folder, Desktop(sys.argv[1], sys.argv[2], folder) as vm:
        check("arranca com ecrã", "\nECRA OK\n" in vm.boot())
        time.sleep(0.3)

        check("tema inicial é escuro", vm.run("theme").strip() == "escuro")
        dark_bar = vm.picture().at(*BAR_SAMPLE)

        check("theme claro corre sem erro", vm.run("theme claro") == "")
        check("theme devolve claro", vm.run("theme").strip() == "claro")
        check("tema claro guardado em /definicoes.txt", "tema = claro" in vm.run("cat /definicoes.txt"))
        eventually("barra fica mais clara no tema claro", lambda: brightness(vm.picture().at(*BAR_SAMPLE)) > brightness(dark_bar) + 200)

        check("theme contraste corre sem erro", vm.run("theme contraste") == "")
        check("theme devolve contraste", vm.run("theme").strip() == "contraste")
        check("tema contraste guardado em /definicoes.txt", "tema = contraste" in vm.run("cat /definicoes.txt"))
        eventually("barra fica preta no tema contraste", lambda: vm.picture().at(*BAR_SAMPLE) == 0x000000)

        bad = vm.run("theme invalido")
        check("tema inválido devolve erro", "ERRO" in bad and vm.run("theme").strip() == "contraste", bad)

        check("theme escuro corre sem erro", vm.run("theme escuro") == "")
        check("theme volta a escuro", vm.run("theme").strip() == "escuro")
        check("tema escuro guardado em /definicoes.txt", "tema = escuro" in vm.run("cat /definicoes.txt"))
        eventually("barra volta à cor do tema escuro", lambda: vm.picture().at(*BAR_SAMPLE) == dark_bar)

        check("nada falhou às escondidas", "KERNEL" not in vm.run("log"))


if __name__ == "__main__":
    main()
