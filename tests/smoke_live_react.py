"""Abre no vibeOS a demo React que o Mac serve em loopback."""

import shutil
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
from urllib.error import URLError
from urllib.request import urlopen

from smoke_desktop import eventually
from vm import Desktop, check

DEMO = Path(__file__).resolve().parents[1] / "examples" / "live-react"
NETWORK = ("-netdev", "user,id=net", "-device", "virtio-net-device,netdev=net")


def wait_for_server(process: subprocess.Popen, url: str) -> None:
    for _ in range(100):
        if process.poll() is not None:
            raise SystemExit("O servidor React terminou antes de abrir.")
        try:
            with urlopen(url, timeout=1) as response:
                if response.status == 200:
                    return
        except URLError:
            time.sleep(0.1)
    raise SystemExit("O servidor React não respondeu.")


def main(qemu: str, image: str) -> None:
    if not (DEMO / "dist/index.html").is_file() or not (DEMO / "node_modules/vite/bin/vite.js").is_file():
        raise SystemExit("Prepara a demo com npm ci --ignore-scripts e npm run build em examples/live-react.")
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]
    command = ["node", "node_modules/vite/bin/vite.js", "preview", "--host", "127.0.0.1", "--port", str(port), "--strictPort"]
    with tempfile.TemporaryDirectory() as folder, tempfile.TemporaryFile() as logs:
        demo = Path(folder) / "react"
        shutil.copytree(DEMO, demo, ignore=shutil.ignore_patterns("node_modules"))
        (demo / "node_modules").symlink_to(DEMO / "node_modules", target_is_directory=True)
        with subprocess.Popen(command, cwd=demo, stdout=logs, stderr=subprocess.STDOUT) as server:
            try:
                wait_for_server(server, f"http://127.0.0.1:{port}/")
                with Desktop(qemu, image, folder, extra=NETWORK) as vm:
                    vm.boot()
                    opened = vm.run(f"projeto ver-mac {port}")
                    check("abre o servidor do Mac", f"http://10.0.2.2:{port}/" in opened, opened)
                    eventually("React monta o botão no navegador", lambda: "Cliques: 0" in vm.run("ler"), timeout=15)
                    page = vm.run("ler")
                    button = next(line for line in page.splitlines() if "[botão " in line and "Cliques: 0" in line)
                    number = button.split("[botão ", 1)[1].split("]", 1)[0]
                    vm.run(f"clicar {number}")
                    check("o botão React responde ao clique", "Cliques: 1" in vm.run("ler"))
                    source = demo / "src/main.tsx"
                    source.write_text(source.read_text().replace("Cliques:", "Total:"))
                    subprocess.run(
                        ["node", "node_modules/vite/bin/vite.js", "build"],
                        cwd=demo, check=True, stdout=logs, stderr=subprocess.STDOUT,
                    )
                    vm.keys("ctrl-r")
                    eventually("uma alteração TypeScript volta a aparecer", lambda: "Total: 0" in vm.run("ler"), timeout=15)
            finally:
                if server.poll() is None:
                    server.terminate()
                    server.wait(timeout=5)
                logs.seek(0)
                print(logs.read().decode(errors="replace").strip())


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
