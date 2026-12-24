"""Confirma a passagem do arranque Assembly à demonstração na QEMU virt."""

import subprocess
import sys


def check(qemu: str, image: str, virtualization: bool) -> None:
    machine = "virt,gic-version=2,virtualization=on" if virtualization else "virt,gic-version=2"
    command = [
        qemu, "-machine", machine, "-cpu", "cortex-a53", "-m", "128M",
        "-smp", "4", "-display", "none", "-serial", "stdio",
        "-monitor", "none", "-kernel", image,
    ]
    process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        output, error = process.communicate(timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        output, error = process.communicate()

    expected = b"vibeOS\r\nSVC OK\r\nA1\r\nB1\r\nA2\r\nB2\r\nSWITCH OK\r\n"
    if output != expected:
        raise SystemExit(
            f"Falha em {machine}: esperado {expected!r}, recebido {output!r}; "
            f"QEMU: {error.decode(errors='replace')}"
        )
    print(f"OK: {machine}, quatro CPUs, SVC e duas tarefas cooperativas")


if __name__ == "__main__":
    check(sys.argv[1], sys.argv[2], virtualization=False)
    check(sys.argv[1], sys.argv[2], virtualization=True)
