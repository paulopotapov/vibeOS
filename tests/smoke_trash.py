"""Testa a lixeira em /.lixeira (apagar, listar, restaurar, colisao e esvaziar)."""

import sys

from vm import VM, check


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


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
