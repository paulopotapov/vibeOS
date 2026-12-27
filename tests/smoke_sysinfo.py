"""Smoke test de sysinfo, script de arranque (/arranque.sh) e reutilização de porta do servidor."""

import re
import socket
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

from vm import VM, check


def new_disk(folder: Path, name: str = "disk.img") -> Path:
    path = folder / name
    with path.open("wb") as file:
        file.truncate(10 << 20)
    return path


def disk_args(path: Path) -> tuple[str, ...]:
    return (
        "-global", "virtio-mmio.force-legacy=false",
        "-drive", f"file={path},if=none,format=raw,id=disk",
        "-device", "virtio-blk-device,drive=disk",
    )


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def fetch_page(port: int) -> str:
    for _ in range(50):
        try:
            return urllib.request.urlopen(f"http://127.0.0.1:{port}/", timeout=5).read().decode()
        except (ConnectionResetError, OSError):
            time.sleep(0.05)
    raise SystemExit(f"FALHOU: servidor na porta {port} nunca respondeu")


def main() -> None:
    if len(sys.argv) != 3:
        raise SystemExit("Uso: smoke_sysinfo.py <qemu> <kernel>")
    qemu, image = sys.argv[1], sys.argv[2]

    with tempfile.TemporaryDirectory() as tmp:
        disk = new_disk(Path(tmp))
        door = free_port()
        net_args = (
            "-netdev", f"user,id=net,hostfwd=tcp:127.0.0.1:{door}-:8000",
            "-device", "virtio-net-device,netdev=net",
        )

        # 1. Primeiro arranque: sysinfo, startup add e reutilização imediata da porta 8000.
        with VM(qemu, image, extra=disk_args(disk) + net_args) as vm:
            check("arranca no disco com rede", "\nDISCO OK\n" in vm.boot())

            help_out = vm.run("help")
            check("help lista sysinfo e startup", "sysinfo" in help_out and "startup" in help_out, help_out)

            info = vm.run("sysinfo")
            check("sysinfo mostra Tema", re.search(r"^Tema: escuro$", info, re.M), info)
            check("sysinfo mostra Tempo ligado", re.search(r"^Tempo ligado: \d+\.\d{3} s$", info, re.M), info)
            check("sysinfo mostra Memoria", re.search(r"^Memoria: \d+ KiB livres / \d+ KiB$", info, re.M), info)
            check("sysinfo mostra Disco", re.search(r"^Disco: \d+ KiB usados / \d+ KiB$", info, re.M), info)
            check("sysinfo mostra Rede ativa", re.search(r"^Rede: (?!sem placa).+", info, re.M), info)
            check("sysinfo mostra Tarefas", re.search(r"^Tarefas: [1-9]\d*$", info, re.M), info)

            check("startup sem ficheiro avisa", "sem script" in vm.run("startup"))
            check("startup invalido da erro", "ERRO" in vm.run("startup bogus"))

            check("startup add comentario", "Adicionado" in vm.run("startup add # comentario de arranque"))
            check("startup add echo", "Adicionado" in vm.run("startup add echo ARRANQUE_ECHO_OK"))
            check("startup add comando invalido", "Adicionado" in vm.run("startup add comando_inexistente_teste"))
            check("startup add write", "Adicionado" in vm.run("startup add write /arranque_ok.txt confirmado"))

            shown = vm.run("startup")
            check(
                "startup mostra o conteudo guardado",
                "# comentario de arranque" in shown
                and "echo ARRANQUE_ECHO_OK" in shown
                and "comando_inexistente_teste" in shown
                and "write /arranque_ok.txt confirmado" in shown,
                shown,
            )

            # Reutilização instantânea da porta 8000 após matar o servidor anterior.
            vm.run("permissions allow /exemplos/servidor.vibe")
            vm.send("exemplos/servidor.vibe\r")
            vm.until("na porta 8000.")
            page1 = fetch_page(door)
            check("servidor responde na porta 8000 (1a vez)", "visita número 1" in page1, page1)
            vm.send("\x03")
            vm.until("vibeOS> ")

            # Arranca imediatamente sem esperar pelo ciclo periódico de 1s da tarefa de rede.
            vm.send("exemplos/servidor.vibe\r")
            vm.until("na porta 8000.")
            page2 = fetch_page(door)
            check("servidor reutiliza porta 8000 imediatamente (2a vez)", "visita número 1" in page2, page2)
            vm.send("\x03")
            vm.until("vibeOS> ")

            check("sem erro de kernel no 1o arranque", "KERNEL" not in vm.run("log"))

        # 2. Segundo arranque no mesmo disco: /arranque.sh corre sozinho sem abortar em erro.
        with VM(qemu, image, extra=disk_args(disk)) as vm:
            boot_out = vm.boot()
            check("arranque executa echo de /arranque.sh", "ARRANQUE_ECHO_OK" in boot_out, boot_out)
            check("arranque ignora comentarios", "comentario de arranque" not in boot_out, boot_out)
            check(
                "arranque regista falha sem abortar",
                'comando_desconhecido: "comando_inexistente_teste"' in boot_out,
                boot_out,
            )
            check(
                "arranque continua apos erro e corre write",
                vm.run("cat /arranque_ok.txt").strip() == "confirmado",
            )
            check("sysinfo sem placa de rede mostra sem placa", "Rede: sem placa" in vm.run("sysinfo"))
            check("startup clear remove /arranque.sh", "Removido /arranque.sh" in vm.run("startup clear"))
            check("startup volta a dizer sem script", "sem script" in vm.run("startup"))
            check("sem erro de kernel no 2o arranque", "KERNEL" not in vm.run("log"))

        # 3. Terceiro arranque no mesmo disco: /arranque.sh foi mesmo removido.
        with VM(qemu, image, extra=disk_args(disk)) as vm:
            boot_out = vm.boot()
            check("apos startup clear nao executa /arranque.sh", "ARRANQUE_ECHO_OK" not in boot_out, boot_out)
            check("sem erro de kernel no 3o arranque", "KERNEL" not in vm.run("log"))


if __name__ == "__main__":
    main()
