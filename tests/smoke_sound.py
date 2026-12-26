"""O som do vibeOS. A QEMU grava num ficheiro o que sairia pelas colunas, e aqui
vê-se que notas lá ficaram e quanto duraram."""

import array
import http.server
import math
import pathlib
import struct
import sys
import tempfile
import threading
import time

from vm import VM, Desktop, check

RATE = 48_000
WINDOW = RATE // 20
HEADER = 44

# 660 Hz durante meio segundo, em mono e com metade das amostras.
SLOW = 24_000
SAMPLES = [round(12_000 * math.sin(2 * math.pi * 660 * index / SLOW)) for index in range(SLOW // 2)]
DATA = struct.pack(f"<{len(SAMPLES)}h", *SAMPLES)
WAV = b"RIFF" + struct.pack("<I", 36 + len(DATA)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, SLOW, 2 * SLOW, 2, 16) + b"data" + struct.pack("<I", len(DATA)) + DATA


PAGE = """<!doctype html><title>Apito</title><button>Apita</button><audio controls src="bip.wav" title="Bip"></audio><script>
const mesa = new AudioContext();
document.querySelector("button").onclick = () => {
  const som = new OscillatorNode(mesa, { frequency: 440 });
  som.connect(new GainNode(mesa, { gain: 0.3 })).connect(mesa.destination);
  som.start();
  som.stop(mesa.currentTime + 0.4);
};
</script>""".encode()


class Pages(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_: object) -> None:
        pass

    def do_GET(self) -> None:
        data = PAGE if self.path.endswith(".html") else WAV
        self.send_response(200)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


class Ears:
    def __init__(self, path: pathlib.Path) -> None:
        self.path = path

    def hear(self, vm: VM, command: str, wait: float = 0.4) -> tuple[list[tuple[int, float]], int, str]:
        """O que se ouviu durante um comando: cada nota com os segundos que durou, e
        a altura máxima a que chegou."""
        start = max(self.path.stat().st_size, HEADER)
        start -= (start - HEADER) % 4
        shown = vm.run(command, timeout=30)
        time.sleep(wait)
        data = self.path.read_bytes()[start:]
        samples = array.array("h", data[: len(data) // 4 * 4])[::2]
        notes: list[tuple[int, float]] = []
        for at in range(0, len(samples) - WINDOW, WINDOW):
            part = samples[at : at + WINDOW]
            rises = [index for index in range(1, WINDOW) if part[index - 1] < 0 <= part[index]]
            loud = max(part) > 300 and len(rises) > 2
            pitch = round((len(rises) - 1) * RATE / (rises[-1] - rises[0])) if loud else 0
            if notes and abs(notes[-1][0] - pitch) <= pitch // 50:
                notes[-1] = (notes[-1][0], notes[-1][1] + 0.05)
            else:
                notes.append((pitch, 0.05))
        return notes, max(samples, default=0), shown


def matches(notes: list[tuple[int, float]], wanted: list[tuple[int, float]]) -> bool:
    """Se só se ouviram estas notas, por esta ordem. Uma janela apanhada a meio de
    uma mudança não conta, porque mostra um bocado de cada."""
    long = [note for note in notes if note[1] >= 0.09 and note[0]]
    return len(long) == len(wanted) and all(
        abs(got[0] - want[0]) <= want[0] / 50 and abs(got[1] - want[1]) <= 0.16 for got, want in zip(long, wanted)
    )


def pages(qemu: str, image: str, port: int) -> None:
    """O que as páginas do navegador tocam."""
    with tempfile.TemporaryDirectory() as folder:
        path = pathlib.Path(folder, "som.wav")
        ears = Ears(path)
        with Desktop(qemu, image, folder, extra=(
            "-netdev", "user,id=net", "-device", "virtio-net-device,netdev=net",
            "-audiodev", f"wav,id=som,path={path},out.frequency={RATE}",
            "-device", "virtio-sound-device,audiodev=som,streams=1",
        )) as vm:  # fmt: skip
            vm.boot()
            vm.run(f"abrir http://10.0.2.2:{port}/apito.html", timeout=30)
            notes, _, shown = ears.hear(vm, "clicar 1", 1)
            check("um programa de uma página faz som, na nota e pelo tempo certos", matches(notes, [(440, 0.4)]), (notes, shown))
            notes, _, shown = ears.hear(vm, "clicar 2", 1.2)
            check("e o leitor de uma página toca um ficheiro", matches(notes, [(660, 0.5)]) and "a tocar" in shown, (notes, shown))

            vm.run("abrir /exemplos/piano.html", timeout=30)
            time.sleep(1)
            _, loud, shown = ears.hear(vm, "clicar 5", 1.5)
            check("a música do piano toca", loud > 3000 and "a tocar" in shown, (loud, shown))
            vm.keys("ctrl-m")
            time.sleep(0.5)
            _, loud, shown = ears.hear(vm, "ler", 0.6)
            check("o navegador cala-se sem parar a música", loud == 0 and "a tocar" in shown, (loud, shown))
            vm.keys("ctrl-m")
            time.sleep(0.3)
            _, loud, _ = ears.hear(vm, "ler", 0.6)
            check("e volta a ouvir-se", loud > 3000, loud)
            vm.run("abrir /exemplos/cafe.html", timeout=30)
            time.sleep(0.5)
            _, loud, _ = ears.hear(vm, "ler", 0.6)
            check("ao sair da página, acaba-se a música", loud == 0, loud)


def sound(qemu: str, image: str) -> None:
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pages)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    pages(qemu, image, server.server_port)
    with tempfile.TemporaryDirectory() as folder:
        path = pathlib.Path(folder, "som.wav")
        ears = Ears(path)
        extra = (
            "-global", "virtio-mmio.force-legacy=false",
            "-netdev", "user,id=net", "-device", "virtio-net-device,netdev=net",
            "-audiodev", f"wav,id=som,path={path},out.frequency={RATE}",
            "-device", "virtio-sound-device,audiodev=som,streams=1",
        )  # fmt: skip
        with VM(qemu, image, extra=extra) as vm:
            check("a placa de som arranca", "SOM OK" in vm.boot())

            notes, loudest, shown = ears.hear(vm, "play @sine la do5 - la5:2")
            check("play toca as notas pedidas, na altura e pelo tempo certos", matches(notes, [(440, 0.5), (523, 0.5), (880, 1.0)]), (notes, shown))

            shown = vm.run("volume 20") + vm.run("volume")
            _, quiet, _ = ears.hear(vm, "play @sine la")
            check("o volume baixa o som", 0 < quiet < loudest / 2 and "20" in shown, (quiet, loudest, shown))
            vm.run("volume 0")
            notes, silent, _ = ears.hear(vm, "play @sine la")
            check("e a 0 não se ouve nada", silent == 0, notes)
            check("o volume pedido tem de fazer sentido", "20" not in vm.run("volume 101") and vm.run("volume").strip().startswith("0"))
            vm.run("volume 80")

            vm.run(f"fetch http://10.0.2.2:{server.server_port}/bip.wav /bip.wav", timeout=20)
            notes, _, shown = ears.hear(vm, "play /bip.wav")
            check("play toca um ficheiro .wav", matches(notes, [(660, 0.5)]), (notes, shown))

            vm.save("som.vibe", '''
let antes = playing()
sound(700, 300)
print("{antes} {playing()}")
while playing() { sleep(10) }
play("@sine la3 la4", 240)
''')  # fmt: skip
            notes, _, shown = ears.hear(vm, "som.vibe")
            check("um programa em vibe apita e toca, e só acaba no fim da música", matches(notes, [(700, 0.3), (220, 0.25), (440, 0.25)]) and "false true" in shown, (notes, shown))

            vm.save("mau.vibe", 'let a = 1\nplay("do ze")')
            shown = vm.run("mau.vibe")
            check("uma nota que não existe diz a linha", "linha 2" in shown and "ze" in shown, shown)

            vm.save("cala.vibe", 'play("@sine la:60")\nsleep(300)\nsilence()\nsleep(300)')
            notes, _, _ = ears.hear(vm, "cala.vibe")
            check("silence() cala tudo", matches(notes, [(440, 0.3)]), notes)

            vm.send("play @sine la:60\r")
            time.sleep(1)
            vm.send("\x03")
            vm.until("vibeOS> ")
            time.sleep(0.5)
            notes, _, _ = ears.hear(vm, "sleep 300")
            check("Ctrl+C para a música", not any(note[0] for note in notes), notes)


if __name__ == "__main__":
    sound(*sys.argv[1:])
