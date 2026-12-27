"""Testa a lixeira em /.lixeira (apagar, listar, restaurar, colisao e esvaziar)."""

import sys
import tempfile
import time

from vm import Desktop, VM, check


def eventually(what: str, test, timeout: float = 5) -> None:
    deadline = time.monotonic() + timeout
    while not (result := test()):
        if time.monotonic() > deadline:
            check(what, False)
        time.sleep(0.05)
    check(what, result)


def button_x(x: int, *before: str) -> int:
    return x + 10 + sum(len(name) * 8 + 32 for name in before) + 20


def desktop(qemu: str, image: str) -> None:
    with tempfile.TemporaryDirectory() as folder, Desktop(qemu, image, folder) as vm:
        vm.boot()
        check("cria /visual.txt", vm.run("write /visual.txt ola lixeira") == "")
        check("move /visual.txt para lixeira", "OK movido para a lixeira (#1)" in vm.run("lixeira apagar /visual.txt"))

        vm.run("open /")
        eventually("abre Ficheiros", lambda: "Ficheiros" in vm.run("tasks"), timeout=10)
        time.sleep(0.3)
        x, y = vm.window()

        toolbar = (x + 400, y + 6, 400, 32)
        before_toolbar = vm.picture().part(toolbar)
        vm.click(button_x(x, "↑", "Nova pasta", "Novo ficheiro", "Mudar nome", "Apagar", "Versões"), y + 20)
        eventually("vista da Lixeira atualiza a barra", lambda: vm.picture().part(toolbar) != before_toolbar)

        # Seleciona a primeira linha e restaura pela janela.
        vm.click(x + 120, y + 60)
        vm.click(button_x(x, "Ficheiros"), y + 20)
        eventually(
            "botao Restaurar recupera /visual.txt",
            lambda: vm.run("cat /visual.txt") == "ola lixeira\n",
        )
        check("lixeira fica vazia apos restaurar pela janela", vm.run("lixeira").strip() == "Lixeira vazia.")

        # Apaga novamente e esvazia pela janela.
        check("reapaga /visual.txt", "OK movido para a lixeira (#2)" in vm.run("lixeira apagar /visual.txt"))
        time.sleep(0.2)
        vm.click(button_x(x, "Ficheiros", "Restaurar"), y + 20)
        eventually("botao Esvaziar limpa a lixeira", lambda: vm.run("lixeira").strip() == "Lixeira vazia.")

        # Volta para Ficheiros e fecha a janela.
        vm.click(button_x(x), y + 20)
        eventually("volta para Ficheiros", lambda: vm.picture().part(toolbar) == before_toolbar)
        vm.click(x + 18, y - 16)
        eventually("fecha Ficheiros", lambda: "Ficheiros" not in vm.run("tasks"))


def main(qemu: str, image: str) -> None:
    with VM(qemu, image) as vm:
        vm.boot()

        check("ajuda lista lixeira", "lixeira" in vm.run("help"))
        check("lixeira comeca vazia", vm.run("lixeira").strip() == "Lixeira vazia.")

        check("cria /segredo.txt", vm.run("write /segredo.txt conteudo importante") == "")
        moved = vm.run("lixeira apagar /segredo.txt")
        check("move /segredo.txt para a lixeira (#1)", "OK movido para a lixeira (#1)" in moved, moved)
        check("cat /segredo.txt falha depois de apagar", "ERRO" in vm.run("cat /segredo.txt"))
        check("ls / esconde .lixeira", ".lixeira" not in vm.run("ls /"))

        listed = vm.run("lixeira")
        check(
            "lixeira lista #1 com caminho original",
            "#1" in listed and "segredo.txt" in listed and "(de /segredo.txt)" in listed,
            listed,
        )

        restored = vm.run("lixeira restaurar 1")
        check("restaura #1 para /segredo.txt", "OK restaurado para /segredo.txt" in restored, restored)
        content = vm.run("cat /segredo.txt")
        check("conteudo restaurado intacto", content == "conteudo importante\n", content)
        check("lixeira volta a ficar vazia apos restaurar", vm.run("lixeira listar").strip() == "Lixeira vazia.")

        # Reapagar e testar colisão ao restaurar com ficheiro já existente no destino.
        moved2 = vm.run("lixeira apagar /segredo.txt")
        check("segundo apagar recebe id maior", "OK movido para a lixeira (#2)" in moved2, moved2)
        check("recria /segredo.txt antes de restaurar", vm.run("write /segredo.txt versao nova") == "")
        restored2 = vm.run("lixeira restaurar 2")
        check(
            "restauro com colisao cria nome alternativo",
            "OK restaurado para /segredo_restaurado_" in restored2 and "/segredo.txt\n" not in restored2,
            restored2,
        )
        alt_path = restored2.strip().removeprefix("OK restaurado para ")
        check("ficheiro novo mantido", vm.run("cat /segredo.txt") == "versao nova\n")
        check("ficheiro restaurado sem colisao mantem conteudo antigo", vm.run(f"cat {alt_path}") == "conteudo importante\n")

        # Recusa apagar /, /.lixeira e caminhos dentro de /.lixeira.
        check("recusa apagar /", "ERRO" in vm.run("lixeira apagar /"))
        check("recusa apagar /.lixeira", "ERRO" in vm.run("lixeira apagar /.lixeira"))
        check("recusa apagar dentro de /.lixeira", "ERRO" in vm.run("lixeira apagar /.lixeira/qualquer"))

        # Apagar novamente e esvaziar.
        moved3 = vm.run("lixeira apagar /segredo.txt")
        check("apaga /segredo.txt antes de esvaziar", "OK movido para a lixeira (#" in moved3, moved3)
        emptied = vm.run("lixeira esvaziar")
        check("esvazia lixeira com contagem", "OK lixeira esvaziada (1 itens)" in emptied, emptied)
        check("lixeira vazia apos esvaziar", vm.run("lixeira").strip() == "Lixeira vazia.")

    desktop(qemu, image)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
