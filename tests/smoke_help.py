"""Smoke test do painel rápido de atalhos (F1): abrir, fechar com Escape, alternar com F1 e clique fora."""

import sys
import tempfile
import time

from vm import Desktop, check

# Cartão centrado de 480x340 em 1280x800, alinhado com src/desktop.rs.
HELP_AREA = (400, 230, 480, 340)
CENTER_PATCH = (580, 360, 120, 80)
NOTICES_PANEL = (848, 34, 420, 78)
CLEAR_BUTTON = (1188, 41, 68, 24)
EMPTY_BUTTON = 0x2D3142


def eventually(what: str, test, timeout: float = 5) -> None:
    deadline = time.monotonic() + timeout
    while not (result := test()):
        if time.monotonic() > deadline:
            check(what, False)
        time.sleep(0.05)
    check(what, result)


def main() -> None:
    if len(sys.argv) != 3:
        raise SystemExit("Uso: smoke_help.py <qemu> <kernel>")
    with tempfile.TemporaryDirectory() as folder, Desktop(sys.argv[1], sys.argv[2], folder) as vm:
        check("arranca com ecrã", "\nECRA OK\n" in vm.boot())
        time.sleep(0.3)

        before_pic = vm.picture()
        before_help = before_pic.part(HELP_AREA)
        before_center = before_pic.part(CENTER_PATCH)

        # Ctrl+F1 e Alt+F1 não devem abrir o painel.
        vm.keys("ctrl-f1")
        time.sleep(0.15)
        check("Ctrl+F1 não abre os atalhos", vm.picture().part(HELP_AREA) == before_help)
        vm.keys("alt-f1")
        time.sleep(0.15)
        check("Alt+F1 não abre os atalhos", vm.picture().part(HELP_AREA) == before_help)

        # 1. F1 abre o painel e muda os pixels do centro.
        vm.keys("f1")
        eventually(
            "F1 abre o painel de atalhos no centro",
            lambda: (pic := vm.picture()).part(HELP_AREA) != before_help and pic.part(CENTER_PATCH) != before_center,
        )

        # 2. Escape fecha o painel e devolve os pixels originais.
        vm.keys("esc")
        eventually("Escape fecha o painel e restaura o fundo", lambda: vm.picture().part(HELP_AREA) == before_help)

        # 3. F1 alterna abrir e fechar de forma limpa.
        vm.keys("f1")
        eventually("F1 volta a abrir o painel", lambda: vm.picture().part(CENTER_PATCH) != before_center)
        vm.keys("f1")
        eventually("F1 fecha o painel e restaura o fundo", lambda: vm.picture().part(HELP_AREA) == before_help)

        # 4. Clicar dentro mantém aberto; clicar fora fecha.
        vm.click(100, 200)
        time.sleep(0.15)
        clean_help = vm.picture().part(HELP_AREA)
        vm.keys("f1")
        eventually("F1 abre o painel com o rato fora", lambda: vm.picture().part(HELP_AREA) != clean_help)
        vm.click(640, 400)
        time.sleep(0.15)
        check("clicar dentro do painel mantém-no aberto", vm.picture().part(HELP_AREA) != clean_help)
        vm.click(100, 200)
        eventually("clicar fora fecha o painel", lambda: vm.picture().part(HELP_AREA) == clean_help)

        # 5. F1 fecha o centro de notificações se estiver aberto.
        before_notices = vm.picture().part(NOTICES_PANEL)
        vm.keys("alt-n")
        eventually(
            "Alt+N abre o centro de notificações",
            lambda: (pic := vm.picture()).count(EMPTY_BUTTON, CLEAR_BUTTON) > 100 and pic.part(NOTICES_PANEL) != before_notices,
        )
        vm.keys("f1")
        eventually(
            "F1 fecha as notificações e abre os atalhos",
            lambda: (pic := vm.picture()).count(EMPTY_BUTTON, CLEAR_BUTTON) == 0 and pic.part(NOTICES_PANEL) == before_notices and pic.part(HELP_AREA) != clean_help,
        )
        vm.keys("esc")
        eventually("Escape fecha os atalhos após Alt+N", lambda: vm.picture().part(HELP_AREA) == clean_help)

        check("nada falhou às escondidas", "KERNEL" not in vm.run("log"))


if __name__ == "__main__":
    main()
