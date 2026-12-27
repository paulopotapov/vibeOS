"""Abre um projeto a partir do Editor e verifica a pré-visualização ao guardar."""

import sys
import tempfile

from smoke_desktop import corner, eventually, opening
from vm import Desktop, check


def main(qemu: str, image: str) -> None:
    with tempfile.TemporaryDirectory() as folder, Desktop(qemu, image, folder) as vm:
        vm.boot()
        vm.run("mkdir /projeto")
        vm.save("/projeto/index.html", '<title>Projeto</title><link rel="stylesheet" href="pagina.css"><p>antes</p>')
        vm.save("/projeto/pagina.css", "body { background: #e41122; min-height: 400px; }")
        editor = opening(vm, "Editor", lambda: vm.run("open editor /projeto/index.html"))

        def focus_editor() -> None:
            vm.click(editor[0] + 100, editor[1] - 16)
            eventually("o Editor recebe as teclas", lambda: corner(vm) == editor)

        vm.keys("ctrl-r")
        eventually("pré-visualiza a página com o seu CSS", lambda: vm.picture().count(0xE41122, (0, 0, vm.WIDTH, vm.HEIGHT)) > 10000)
        check("vê o primeiro texto", "antes" in vm.run("ler"))
        focus_editor()
        vm.keys("end")
        vm.type("depois")
        check("digitar ainda não escreve no disco", "depois" not in vm.run("cat /projeto/index.html"))
        vm.keys("ctrl-s")
        eventually("a nova versão está no disco", lambda: "depois" in vm.run("cat /projeto/index.html"))
        eventually("guardar no Editor muda a pré-visualização", lambda: "depois" in vm.run("ler"))
        vm.save("/projeto/pagina.css", "body { background: #1762a9; min-height: 400px; }")
        eventually("atualiza também o CSS da pasta", lambda: vm.picture().count(0x1762A9, (0, 0, vm.WIDTH, vm.HEIGHT)) > 10000)
        check("continua só uma janela do navegador", vm.run("tasks").count("navegador") == 1)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
