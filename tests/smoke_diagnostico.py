"""Testa o comando diagnostico e a exportacao do relatorio para a partilha."""

import pathlib
import sys
import tempfile

from vm import VM, check

EXPECTED_FIELDS = (
    "=== Diagnostico vibeOS ===",
    "Tema:",
    "Tempo ligado:",
    "Memoria:",
    "Disco:",
    "Rede:",
    "Tarefas:",
    "=== Projetos ===",
    "=== Registo ===",
)


def main(qemu: str, image: str) -> None:
    with tempfile.TemporaryDirectory() as folder:
        share_dir = pathlib.Path(folder) / "partilha"
        share_dir.mkdir()
        extra = (
            "-global", "virtio-mmio.force-legacy=false",
            "-fsdev", f"local,id=partilha,path={share_dir},security_model=none",
            "-device", "virtio-9p-device,fsdev=partilha,mount_tag=partilha",
        )
        with VM(qemu, image, extra=extra) as vm:
            boot = vm.boot()
            check("arranca com partilha", "\nPARTILHA OK\n" in boot, boot)

            check("ajuda lista diagnostico", "diagnostico" in vm.run("help"))
            check("regista comando anterior", vm.run("echo marcador_diag") == "marcador_diag\n")

            default_out = vm.run("diagnostico")
            check(
                "diagnostico cria /diagnostico.txt",
                "OK diagnostico guardado em /diagnostico.txt (" in default_out and "bytes)" in default_out,
                default_out,
            )
            default_report = vm.run("cat /diagnostico.txt")
            for field in EXPECTED_FIELDS:
                check(f"/diagnostico.txt contem {field!r}", field in default_report, default_report)
            check("/diagnostico.txt inclui registo recente", "echo marcador_diag" in default_report, default_report)

            shared_out = vm.run("diagnostico /meu_diag.txt --partilha")
            check(
                "diagnostico guarda /meu_diag.txt e envia para partilha",
                "OK diagnostico guardado em /meu_diag.txt (" in shared_out
                and "Partilha Mac: meu_diag.txt" in shared_out,
                shared_out,
            )
            shared_report = vm.run("cat /meu_diag.txt")
            for field in EXPECTED_FIELDS:
                check(f"/meu_diag.txt contem {field!r}", field in shared_report, shared_report)

            bad_args = vm.run("diagnostico /a /b")
            check("recusa argumentos extra", "ERRO valor_invalido" in bad_args, bad_args)

        exported = share_dir / "meu_diag.txt"
        check("meu_diag.txt existe na partilha do anfitriao", exported.is_file(), str(exported))
        exported_text = exported.read_text(encoding="utf-8")
        check("conteudo da partilha coincide com /meu_diag.txt", exported_text == shared_report, exported_text)
        for field in EXPECTED_FIELDS:
            check(f"partilha meu_diag.txt contem {field!r}", field in exported_text, exported_text)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
