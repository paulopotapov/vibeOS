"""Uma VM com o vibeOS a correr, para os testes falarem com o terminal dela."""

import codecs
import json
import os
import select
import socket
import subprocess
import time
from pathlib import Path

NORMAL = "virt,gic-version=2"
MACHINES = (NORMAL, NORMAL + ",virtualization=on")
PROMPT = "vibeOS> "


class VM:
    def __init__(self, qemu: str, image: str, machine: str = NORMAL, extra: tuple[str, ...] = (), memory: str = "128M") -> None:
        self.output = ""
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self.process = subprocess.Popen(
            [
                qemu, "-machine", machine, "-cpu", "cortex-a53", "-m", memory,
                "-smp", "4", "-display", "none", "-serial", "stdio",
                "-monitor", "none", *extra, "-kernel", image,
            ],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, bufsize=0,
        )

    def __enter__(self) -> "VM":
        return self

    def __exit__(self, *_: object) -> None:
        self.process.kill()
        self.process.wait()

    def send(self, text: str) -> None:
        assert self.process.stdin is not None
        self.process.stdin.write(text.encode())

    def until(self, text: str, timeout: float = 20) -> str:
        """Devolve o que sair até `text`, inclusive, e consome-o."""
        assert self.process.stdout is not None
        deadline = time.monotonic() + timeout
        while text not in self.output:
            ready, _, _ = select.select([self.process.stdout], [], [], max(0, deadline - time.monotonic()))
            chunk = os.read(self.process.stdout.fileno(), 65536) if ready else b""
            if not chunk:
                raise SystemExit(f"Nunca apareceu {text!r}. Saiu:\n{self.output}")
            self.output += self.decoder.decode(chunk).replace("\r", "")
        end = self.output.index(text) + len(text)
        found, self.output = self.output[:end], self.output[end:]
        return found

    def boot(self) -> str:
        return self.until(PROMPT)

    def run(self, command: str, timeout: float = 20, echo: bool = True) -> str:
        """Corre um comando e devolve só o que ele mostrou. Sem `echo`, a linha
        tem teclas especiais e não se compara com o que aparece."""
        self.send(command + "\r")
        self.until(command + "\n" if echo else "\n", timeout)
        return self.until(PROMPT, timeout).removesuffix(PROMPT)


    def save(self, name: str, text: str) -> None:
        """Escreve um ficheiro lá dentro, linha a linha."""
        command = "write"
        for line in text.splitlines():
            line = line.split(" #=")[0].strip()
            if line:
                answer = self.run(f"{command} {name} {line}")
                assert not answer, answer
                command = "append"


class Desktop(VM):
    """Uma VM com ecrã, teclado e rato, comandados pelo QMP da QEMU."""

    WIDTH, HEIGHT = 1280, 800

    def __init__(self, qemu: str, image: str, folder: str, extra: tuple[str, ...] = (), **options: object) -> None:
        self.folder = Path(folder)
        path = self.folder / "qmp.sock"
        path.unlink(missing_ok=True)
        super().__init__(qemu, image, extra=(
            "-global", "virtio-mmio.force-legacy=false", "-device", "virtio-gpu-device",
            "-device", "virtio-keyboard-device", "-device", "virtio-tablet-device",
            "-qmp", f"unix:{path},server=on,wait=off", *extra,
        ), **options)
        self.socket = socket.socket(socket.AF_UNIX)
        for _ in range(100):
            try:
                self.socket.connect(str(path))
                break
            except OSError:
                time.sleep(0.05)
        self.lines = self.socket.makefile("r")
        self.lines.readline()
        self.qmp("qmp_capabilities")

    def qmp(self, command: str, **arguments: object) -> object:
        self.socket.sendall(json.dumps({"execute": command, "arguments": arguments}).encode() + b"\n")
        while True:
            answer = json.loads(self.lines.readline())
            if "return" in answer:
                return answer["return"]
            if "error" in answer:
                raise SystemExit(f"QMP {command}: {answer['error']}")

    def events(self, *events: dict) -> None:
        self.qmp("input-send-event", events=list(events))

    def move(self, x: int, y: int) -> None:
        """Leva o rato a este ponto do ecrã."""
        self.events(*(
            {"type": "abs", "data": {"axis": axis, "value": round((value + 0.5) * 32767 / size)}}
            for axis, value, size in (("x", x, self.WIDTH), ("y", y, self.HEIGHT))
        ))
        time.sleep(0.03)

    def button(self, down: bool, button: str = "left") -> None:
        self.events({"type": "btn", "data": {"button": button, "down": down}})
        time.sleep(0.03)

    def click(self, x: int, y: int) -> None:
        self.move(x, y)
        self.button(True)
        self.button(False)

    def right(self, x: int, y: int) -> None:
        self.move(x, y)
        self.button(True, "right")
        self.button(False, "right")

    def drag(self, start: tuple[int, int], end: tuple[int, int]) -> None:
        self.move(*start)
        self.button(True)
        for step in range(1, 6):
            self.move(*(a + (b - a) * step // 5 for a, b in zip(start, end)))
        self.button(False)

    def keys(self, *names: str) -> None:
        """Carrega em teclas pelo nome da QEMU; "shift-a" são duas ao mesmo tempo."""
        for name in names:
            parts = name.split("-") if len(name) > 1 else [name]
            for part in parts:
                self.events({"type": "key", "data": {"key": {"type": "qcode", "data": part}, "down": True}})
            for part in reversed(parts):
                self.events({"type": "key", "data": {"key": {"type": "qcode", "data": part}, "down": False}})
            # A QEMU só guarda 64 acontecimentos à espera, e deita fora os outros sem avisar.
            time.sleep(0.004)

    def hold(self, name: str, down: bool) -> None:
        """Deixa uma tecla em baixo, ou larga-a."""
        self.events({"type": "key", "data": {"key": {"type": "qcode", "data": name}, "down": down}})

    def type(self, text: str) -> None:
        """Escreve letras, algarismos e espaços."""
        self.keys(*({" ": "spc", ".": "dot", ",": "comma", "-": "slash", "\n": "ret"}.get(letter, letter) for letter in text))

    def window(self) -> tuple[int, int]:
        """O canto do conteúdo da janela da frente, pelo botão de fechar dela."""
        picture = self.picture()
        at = (0, 0)
        while True:
            x, y = at = picture.find(0xFF6B6B, at)
            # Há mais coisas vermelhas, mas só esta tem o botão verde ao lado.
            if picture.at(min(x + 3 + 22, picture.width - 1), y + 5) == 0x4FD18B:
                # O centro do botão está a (18, -16) do canto.
                return x + 3 - 18, y + 5 + 16
            at = (x + 1, y)

    def picture(self, name: str = "ecra.ppm") -> "Picture":
        path = self.folder / name
        self.qmp("screendump", filename=str(path))
        return Picture(path.read_bytes())


class Picture:
    """Uma imagem do ecrã, no formato PPM."""

    def __init__(self, data: bytes) -> None:
        _, size, _, self.pixels = data.split(b"\n", 3)
        self.width, self.height = map(int, size.split())

    def at(self, x: int, y: int) -> int:
        start = (y * self.width + x) * 3
        return int.from_bytes(self.pixels[start:start + 3], "big")

    def part(self, area: tuple[int, int, int, int]) -> bytes:
        """Os pontos que estão dentro de (x, y, largura, altura)."""
        x, y, width, height = area
        starts = ((row * self.width + x) * 3 for row in range(y, y + height))
        return b"".join(self.pixels[start:start + width * 3] for start in starts)

    def find(self, color: int, start: tuple[int, int] = (0, 0)) -> tuple[int, int]:
        """O primeiro ponto desta cor a partir de `start`, linha a linha."""
        wanted = color.to_bytes(3, "big")
        at = (start[1] * self.width + start[0]) * 3 - 1
        while (at := self.pixels.find(wanted, at + 1)) >= 0:
            if at % 3 == 0:
                return at // 3 % self.width, at // 3 // self.width
        raise SystemExit(f"Nao ha nada no ecra com a cor {color:06x}")

    def count(self, color: int, area: tuple[int, int, int, int]) -> int:
        """Quantos pontos têm esta cor dentro de (x, y, largura, altura)."""
        x, y, width, height = area
        wanted = color.to_bytes(3, "big")
        total = 0
        for row in range(y, y + height):
            start = (row * self.width + x) * 3
            line = self.pixels[start:start + width * 3]
            total += sum(line[index:index + 3] == wanted for index in range(0, len(line), 3))
        return total


def check(what: str, good: object, detail: object = "") -> None:
    if not good:
        raise SystemExit(f"FALHOU: {what}\n{detail}")
    print(f"OK: {what}")
