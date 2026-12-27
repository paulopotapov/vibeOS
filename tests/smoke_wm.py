"""Testa a gestão de janelas: Alt+Tab/Ctrl+Tab, encostar à esquerda/direita, maximizar e minimizar."""

import sys
import tempfile
import time

from vm import Desktop, check

EDITOR = 2
TERMINAL = 3
NUM_APPS = 13
ICON_Y = 756
MINIMIZE_COLOR = 0xF2B84B
BAR_Y = 28
TITLE_HEIGHT = 32
SNAP_Y = BAR_Y + TITLE_HEIGHT


def dock_center(index: int) -> tuple[int, int]:
    return 1280 // 2 - NUM_APPS * 60 // 2 + index * 60 + 30, ICON_Y


def eventually(what: str, test, timeout: float = 5) -> None:
    deadline = time.monotonic() + timeout
    while not (result := test()):
        if time.monotonic() > deadline:
            check(what, False)
        time.sleep(0.05)
    check(what, result)


def corner(vm: Desktop) -> tuple[int, int] | None:
    try:
        return vm.window()
    except SystemExit:
        return None


def front_width(vm: Desktop) -> int | None:
    place = corner(vm)
    if not place:
        return None
    (x, y), picture = place, vm.picture()
    color = picture.at(x + 120, y - 25)
    ends = (at for at in range(x + 120, picture.width) if picture.at(at, y - 25) != color)
    return next(ends, picture.width) - x


def open_app(vm: Desktop, index: int, task_name: str) -> tuple[int, int]:
    before = corner(vm)
    vm.click(*dock_center(index))
    eventually(f"abre {task_name}", lambda: corner(vm) not in (None, before) and task_name in vm.run("tasks"), timeout=10)
    time.sleep(0.2)
    return vm.window()


def close_front(vm: Desktop, task_name: str) -> None:
    x, y = vm.window()
    vm.click(x + 18, y - 16)
    eventually(f"fecha {task_name}", lambda: task_name not in vm.run("tasks"))


def main() -> None:
    if len(sys.argv) != 3:
        raise SystemExit("Uso: smoke_wm.py <qemu> <kernel>")
    with tempfile.TemporaryDirectory() as folder, Desktop(sys.argv[1], sys.argv[2], folder) as vm:
        check("arranca com ecrã", "\nECRA OK\n" in vm.boot())
        time.sleep(0.5)

        term_pos = open_app(vm, TERMINAL, "linha de comandos")
        term_width = front_width(vm)
        ed_pos = open_app(vm, EDITOR, "Editor")
        ed_width = front_width(vm)
        check("duas janelas com tamanhos distintos", term_pos != ed_pos and term_width != ed_width, (term_pos, term_width, ed_pos, ed_width))

        # 1. Window switching (Alt+Tab and Ctrl+Tab).
        vm.keys("alt-tab")
        eventually("Alt+Tab muda para o Terminal", lambda: corner(vm) == term_pos and front_width(vm) == term_width)
        vm.keys("alt-tab")
        eventually("Alt+Tab volta para o Editor", lambda: corner(vm) == ed_pos and front_width(vm) == ed_width)
        vm.keys("ctrl-tab")
        eventually("Ctrl+Tab muda para o Terminal", lambda: corner(vm) == term_pos and front_width(vm) == term_width)
        vm.keys("ctrl-tab")
        eventually("Ctrl+Tab volta para o Editor", lambda: corner(vm) == ed_pos and front_width(vm) == ed_width)

        # 2. Split-screen snapping and maximize toggle.
        vm.keys("alt-left")
        eventually("Alt+Left encosta à esquerda", lambda: corner(vm) == (0, SNAP_Y) and 630 <= (front_width(vm) or 0) <= 645)
        vm.keys("alt-right")
        eventually("Alt+Right encosta à direita", lambda: corner(vm) == (641, SNAP_Y) and 630 <= (front_width(vm) or 0) <= 645)
        vm.keys("alt-up")
        eventually("Alt+Up maximiza", lambda: corner(vm) == (0, SNAP_Y) and (front_width(vm) or 0) >= 1270)
        vm.keys("alt-up")
        eventually("Alt+Up restaura", lambda: corner(vm) == ed_pos and front_width(vm) == ed_width)
        vm.keys("alt-up")
        eventually("Alt+Up volta a maximizar", lambda: corner(vm) == (0, SNAP_Y) and (front_width(vm) or 0) >= 1270)
        vm.keys("alt-left")
        eventually("Alt+Left a partir de maximizada encosta à esquerda", lambda: corner(vm) == (0, SNAP_Y) and 630 <= (front_width(vm) or 0) <= 645)
        vm.keys("alt-down")
        eventually("Alt+Down restaura", lambda: corner(vm) == ed_pos and front_width(vm) == ed_width)

        # 3. Minimize button, dock restore, Alt+M, and Alt+Tab/Ctrl+Tab restore.
        ex, ey = ed_pos
        check("botão de minimizar amarelo na barra de título", vm.picture().at(ex + 62, ey - 16) == MINIMIZE_COLOR)
        vm.click(ex + 62, ey - 16)
        eventually("clicar em minimizar esconde o Editor e foca o Terminal", lambda: corner(vm) == term_pos and front_width(vm) == term_width)
        tasks = vm.run("tasks")
        check("Editor continua vivo após minimizar", tasks.count("Editor") == 1, tasks)
        dock_x, _ = dock_center(EDITOR)
        check("ponto amarelo na doca para janela minimizada", vm.picture().at(dock_x, 786) == MINIMIZE_COLOR)

        vm.click(*dock_center(EDITOR))
        eventually("clicar na doca restaura o Editor", lambda: corner(vm) == ed_pos and front_width(vm) == ed_width)
        tasks = vm.run("tasks")
        check("doca restaura sem duplicar janela", tasks.count("Editor") == 1, tasks)

        vm.keys("alt-m")
        eventually("Alt+M minimiza o Editor", lambda: corner(vm) == term_pos and front_width(vm) == term_width)
        vm.keys("alt-m")
        eventually("Alt+M minimiza o Terminal", lambda: corner(vm) is None)
        tasks = vm.run("tasks")
        check("ambas as tarefas vivas com tudo minimizado", "Editor" in tasks and "linha de comandos" in tasks, tasks)

        vm.keys("alt-tab")
        eventually("Alt+Tab restaura o Terminal minimizado", lambda: corner(vm) == term_pos and front_width(vm) == term_width)
        vm.keys("alt-tab")
        eventually("Alt+Tab restaura o Editor minimizado", lambda: corner(vm) == ed_pos and front_width(vm) == ed_width)

        vm.keys("alt-m")
        eventually("Alt+M volta a minimizar o Editor", lambda: corner(vm) == term_pos and front_width(vm) == term_width)
        vm.keys("ctrl-tab")
        eventually("Ctrl+Tab restaura o Editor minimizado", lambda: corner(vm) == ed_pos and front_width(vm) == ed_width)

        close_front(vm, "Editor")
        close_front(vm, "linha de comandos")
        check("nada falhou às escondidas", "KERNEL" not in vm.run("log"))


if __name__ == "__main__":
    main()
