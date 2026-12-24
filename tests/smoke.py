"""Exercita a memória e o terminal série do kernel Rust na QEMU."""

import subprocess
import sys
import time
import re


def check(qemu: str, image: str, virtualization: bool) -> None:
    machine = "virt,gic-version=2,virtualization=on" if virtualization else "virt,gic-version=2"
    command = [
        qemu, "-machine", machine, "-cpu", "cortex-a53", "-m", "128M",
        "-smp", "4", "-display", "none", "-serial", "stdio",
        "-monitor", "none", "-kernel", image,
    ]
    process = subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE
    )
    try:
        assert process.stdin is not None
        process.stdin.write(b"help\rmem\recho ola\ruptime\rticks\rtasks\rsleep 50\rticks\rtasks\r")
        process.stdin.flush()
        time.sleep(1.2)
        process.stdin.write(b"uptime\rticks\rtasks\r")
        process.stdin.flush()
        output, error = process.communicate(timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        output, error = process.communicate()

    expected = [
        b"vibeOS Rust\r\nSVC OK\r\nMEMORIA OK\r\nTIMER OK\r\nSCHED OK\r\n",
        b"vibeOS> help\r\nComandos: help, log, mem, uptime, ticks, tasks, sleep <ms>, echo <texto>\r\n",
        b"vibeOS> mem\r\nmemoria: 16528/65536 bytes usados\r\n",
        b"vibeOS> echo ola\r\nola\r\n",
        b"vibeOS> sleep 50\r\nAcordei\r\n",
    ]
    if not all(part in output for part in expected):
        raise SystemExit(
            f"Falha em {machine}: recebido {output!r}; "
            f"QEMU: {error.decode(errors='replace')}"
        )
    readings = [int(s) * 1_000 + int(ms) for s, ms in re.findall(rb"uptime: (\d+)\.(\d{3}) s", output)]
    if len(readings) != 2 or readings[1] - readings[0] < 800:
        raise SystemExit(f"O relogio nao avancou em {machine}: {readings!r}; {output!r}")
    ticks = [int(value) for value in re.findall(rb"ticks: (\d+); outras IRQ: 0", output)]
    if len(ticks) != 3 or ticks[1] - ticks[0] < 5 or ticks[2] <= ticks[1]:
        raise SystemExit(f"O temporizador nao interrompeu em {machine}: {ticks!r}; {output!r}")
    tasks = [tuple(map(int, row)) for row in re.findall(rb"tasks: A=(\d+) B=(\d+) switches=(\d+)", output)]
    if len(tasks) != 3 or any(tasks[1][i] <= tasks[0][i] or tasks[2][i] <= tasks[1][i] for i in range(3)):
        raise SystemExit(f"As tarefas nao progrediram em {machine}: {tasks!r}; {output!r}")
    print(f"OK: {machine}, quatro CPUs, memoria, terminal, IRQ e duas tarefas Rust")


if __name__ == "__main__":
    check(sys.argv[1], sys.argv[2], virtualization=False)
    check(sys.argv[1], sys.argv[2], virtualization=True)
