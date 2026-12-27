"""Smoke test do vibeOS unificado: volume na barra, centro de notificações, Python e Projetos."""

import sys
import tempfile
import time

from vm import Desktop, check

WARNING = 0xF2B84B
BUTTON = 0x363B4E
BAD = 0xFF6B6B
GOOD = 0x4FD18B

# Coordenadas em 1280x800, alinhadas com src/desktop.rs.
VOLUME_AREA = (738, 0, 102, 28)
VOLUME_CENTER = (789, 14)
NOTICES_AREA = (848, 0, 114, 28)
NOTICES_CENTER = (905, 14)
PANEL_AREA = (848, 34, 420, 78)
CLEAR_BUTTON = (1188, 41, 68, 24)
CLEAR_CENTER = (1222, 53)
NOTICE_ROW0_AREA = (848, 72, 420, 28)
NOTICE_ROW0_CENTER = (1058, 86)


def has_accent_tint(picture, area: tuple[int, int, int, int]) -> bool:
    x, y, width, height = area
    for row in range(y, y + height):
        for col in range(x, x + width):
            color = picture.at(col, row)
            r, g, b = (color >> 16) & 0xFF, (color >> 8) & 0xFF, color & 0xFF
            if b > r + 35 and b > g + 20:
                return True
    return False


def has_window(picture) -> bool:
    at = (0, 0)
    while True:
        try:
            x, y = at = picture.find(BAD, at)
        except SystemExit:
            return False
        if y >= 28 and picture.at(min(x + 3 + 22, picture.width - 1), y + 5) == GOOD:
            return True
        at = (x + 1, y)


def eventually(what: str, test, timeout: float = 5) -> None:
    deadline = time.monotonic() + timeout
    while not (result := test()):
        if time.monotonic() > deadline:
            check(what, False)
        time.sleep(0.05)
    check(what, result)


def main() -> None:
    if len(sys.argv) != 3:
        raise SystemExit("Uso: smoke_unified.py <qemu> <kernel>")
    with tempfile.TemporaryDirectory() as folder, Desktop(sys.argv[1], sys.argv[2], folder) as vm:
        check("arranca com ecrã", "\nECRA OK\n" in vm.boot())
        time.sleep(0.5)

        # 1. Python e Projetos no mesmo kernel unificado.
        py_out = vm.run("python -V", timeout=20)
        check("python -V responde no kernel unificado", "Python 3.12" in py_out, py_out)
        proj_out = vm.run("projeto listar", timeout=20)
        check(
            "projeto listar responde no kernel unificado",
            "desconhecid" not in proj_out.lower() and "nao conheco" not in proj_out.lower(),
            proj_out,
        )

        # 2. Controlo de volume e mudo na barra de cima + atalhos Alt+= / Alt+-.
        vm.run("volume 45")
        check("comando volume define 45", vm.run("volume").strip().startswith("45"))
        time.sleep(0.2)
        before_mute = vm.picture().part(VOLUME_AREA)
        check("volume inicialmente sem cruz de mudo", vm.picture().count(BAD, VOLUME_AREA) == 0)

        vm.click(*VOLUME_CENTER)
        eventually("clicar no volume ativa Mudo", lambda: vm.picture().count(BAD, VOLUME_AREA) > 0)
        check("aspeto da pill de volume mudou ao silenciar", vm.picture().part(VOLUME_AREA) != before_mute)

        vm.keys("alt-equal")
        eventually("Alt+= sobe volume para 50 e tira mudo", lambda: vm.run("volume").strip().startswith("50") and vm.picture().count(BAD, VOLUME_AREA) == 0)

        vm.keys("alt-minus")
        eventually("Alt+- baixa volume para 45", lambda: vm.run("volume").strip().startswith("45"))

        # 3. Centro de notificações: aviso via F12 -> Alt+N -> Escape -> clicar -> Limpar -> clicar fora.
        check("barra começa com Avisos (0) sem destaque", vm.picture().count(WARNING, NOTICES_AREA) == 0)
        before_panel = vm.picture().part(PANEL_AREA)

        vm.keys("f12")
        eventually("F12 gera aviso e destaca Avisos na barra", lambda: vm.picture().count(WARNING, NOTICES_AREA) > 0, timeout=10)
        captures = vm.run("ls /capturas", timeout=10)
        check("F12 guarda captura em /capturas", ".png" in captures, captures)

        vm.keys("alt-n")
        eventually(
            "Alt+N abre o centro de notificações",
            lambda: vm.picture().count(BUTTON, CLEAR_BUTTON) > 100 and vm.picture().part(PANEL_AREA) != before_panel,
        )
        check("aviso da captura mostra indicador clicável", has_accent_tint(vm.picture(), NOTICE_ROW0_AREA))

        vm.click(*NOTICE_ROW0_CENTER)
        eventually(
            "clicar no aviso da captura fecha o painel e abre a janela da captura",
            lambda: (pic := vm.picture()).count(BUTTON, CLEAR_BUTTON) == 0 and has_window(pic),
            timeout=15,
        )
        check("app Navegador abre para mostrar a captura", "Navegador" in vm.run("tasks", timeout=10))

        vm.keys("alt-f4")
        eventually("Alt+F4 fecha a janela da captura", lambda: not has_window(vm.picture()), timeout=10)

        vm.keys("alt-n")
        eventually(
            "Alt+N reabre o centro de notificações",
            lambda: vm.picture().count(BUTTON, CLEAR_BUTTON) > 100,
        )

        vm.keys("esc")
        eventually(
            "Escape fecha o centro de notificações",
            lambda: vm.picture().count(BUTTON, CLEAR_BUTTON) == 0,
        )

        vm.click(*NOTICES_CENTER)
        eventually("clicar em Avisos reabre o painel", lambda: vm.picture().count(BUTTON, CLEAR_BUTTON) > 100)

        vm.click(*CLEAR_CENTER)
        eventually("clicar em Limpar esvazia os avisos", lambda: vm.picture().count(WARNING, NOTICES_AREA) == 0)

        empty_panel = vm.picture().part(PANEL_AREA)
        check("painel continua aberto em estado vazio após Limpar", empty_panel != before_panel)

        vm.click(200, 400)
        eventually("clicar fora fecha o painel", lambda: vm.picture().part(PANEL_AREA) != empty_panel and vm.picture().count(BUTTON, CLEAR_BUTTON) == 0)

        check("nada falhou às escondidas", "KERNEL" not in vm.run("log"))


if __name__ == "__main__":
    main()
