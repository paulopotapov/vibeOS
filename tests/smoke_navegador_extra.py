"""Testes extra do navegador: favoritos persistentes, histórico e WebSocket RFC 6455."""

import base64
import hashlib
import re
import socket
import struct
import sys
import tempfile
import threading
import time

from smoke_desktop import corner, eventually
from vm import Desktop, check

WS_MAGIC = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


def read_exact(conn: socket.socket, count: int) -> bytes:
    out = bytearray()
    while len(out) < count:
        chunk = conn.recv(count - len(out))
        if not chunk:
            raise EOFError("connection closed")
        out.extend(chunk)
    return bytes(out)


def read_ws_frame(conn: socket.socket) -> tuple[int, bytes]:
    first, second = read_exact(conn, 2)
    opcode = first & 0x0F
    masked = bool(second & 0x80)
    length = second & 0x7F
    if length == 126:
        (length,) = struct.unpack("!H", read_exact(conn, 2))
    elif length == 127:
        (length,) = struct.unpack("!Q", read_exact(conn, 8))
    mask = read_exact(conn, 4) if masked else b"\x00\x00\x00\x00"
    payload = bytearray(read_exact(conn, length))
    if masked:
        for i in range(length):
            payload[i] ^= mask[i & 3]
    return opcode, bytes(payload)


def send_ws_frame(conn: socket.socket, opcode: int, payload: bytes) -> None:
    header = bytearray([0x80 | opcode])
    length = len(payload)
    if length < 126:
        header.append(length)
    elif length < 65536:
        header.append(126)
        header.extend(struct.pack("!H", length))
    else:
        header.append(127)
        header.extend(struct.pack("!Q", length))
    conn.sendall(bytes(header) + payload)


def start_server(pages: dict[str, tuple[str, str]], asked: list[str], ws_seen: list[str]) -> socket.socket:
    server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", 0))
    server.listen(16)

    def handle(conn: socket.socket) -> None:
        with conn:
            conn.settimeout(15)
            try:
                buf = bytearray()
                while b"\r\n\r\n" not in buf:
                    chunk = conn.recv(4096)
                    if not chunk:
                        return
                    buf.extend(chunk)
                head, leftover = bytes(buf).split(b"\r\n\r\n", 1)
                if leftover:
                    # Não esperamos corpo em GET/Upgrade, mas preservamos simples.
                    pass
                lines = head.decode("utf-8", "replace").split("\r\n")
                parts = lines[0].split(" ")
                if len(parts) < 2:
                    return
                path = parts[1]
                headers = {}
                for line in lines[1:]:
                    if ":" in line:
                        name, value = line.split(":", 1)
                        headers[name.strip().lower()] = value.strip()
                asked.append(path)
                if headers.get("upgrade", "").lower() == "websocket" and path == "/ws":
                    key = headers.get("sec-websocket-key", "")
                    accept = base64.b64encode(hashlib.sha1((key + WS_MAGIC).encode()).digest()).decode()
                    conn.sendall(
                        (
                            "HTTP/1.1 101 Switching Protocols\r\n"
                            "Upgrade: websocket\r\n"
                            "Connection: Upgrade\r\n"
                            f"Sec-WebSocket-Accept: {accept}\r\n\r\n"
                        ).encode()
                    )
                    while True:
                        opcode, payload = read_ws_frame(conn)
                        if opcode == 8:
                            send_ws_frame(conn, 8, payload[:2])
                            return
                        if opcode == 9:
                            send_ws_frame(conn, 10, payload)
                            continue
                        if opcode in (1, 2):
                            if opcode == 1:
                                ws_seen.append(payload.decode("utf-8", "replace"))
                            send_ws_frame(conn, opcode, payload)
                    return
                kind, body_text = pages.get(path, ("text/html; charset=utf-8", "<title>Nada</title><p>nada</p>"))
                body = body_text.encode("utf-8")
                conn.sendall(
                    (
                        "HTTP/1.1 200 OK\r\n"
                        f"Content-Type: {kind}\r\n"
                        f"Content-Length: {len(body)}\r\n"
                        "Connection: close\r\n\r\n"
                    ).encode()
                    + body
                )
            except (OSError, EOFError):
                return

    def accept_loop() -> None:
        while True:
            try:
                conn, _ = server.accept()
            except OSError:
                return
            threading.Thread(target=handle, args=(conn,), daemon=True).start()

    threading.Thread(target=accept_loop, daemon=True).start()
    return server


def main(qemu: str, image: str) -> None:
    asked: list[str] = []
    ws_seen: list[str] = []
    pages: dict[str, tuple[str, str]] = {
        "/alfa": ("text/html; charset=utf-8", "<title>Alfa &amp; &lt;Beta&gt;</title><p>Pagina alfa</p>"),
        "/beta": ("text/html; charset=utf-8", "<title>Beta</title><p>Pagina beta</p>"),
    }
    server = start_server(pages, asked, ws_seen)
    port = server.getsockname()[1]
    home = f"10.0.2.2:{port}"
    pages["/ws-page"] = (
        "text/html; charset=utf-8",
        f"""<!doctype html><title>WS</title><p id="out">espera</p><script>
const out = document.getElementById("out");
const ws = new WebSocket("ws://{home}/ws");
ws.onopen = () => ws.send("ola-ws");
ws.onmessage = (event) => {{
    out.textContent = "eco:" + event.data;
    fetch("/diz?ws=" + encodeURIComponent(event.data));
}};
ws.onerror = () => {{
    out.textContent = "erro";
    fetch("/diz?ws=erro");
}};
</script>""",
    )

    extra = ("-netdev", "user,id=net", "-device", "virtio-net-device,netdev=net", "-device", "virtio-rng-device")
    try:
        with tempfile.TemporaryDirectory() as folder, Desktop(qemu, image, folder, extra=extra) as vm:
            vm.boot()
            check("há rede", "respondeu" in vm.run("ping 10.0.2.2", timeout=30))

            def address(text: str) -> None:
                vm.keys("ctrl-l", "ctrl-u")
                for letter in text:
                    vm.keys({".": "dot", ":": "shift-dot", "/": "shift-7", "-": "slash"}.get(letter, letter))
                    time.sleep(0.02)
                vm.keys("ret")

            def went(what: str, path: str, action) -> None:
                asked.clear()
                action()
                eventually(what, lambda: path in asked)
                time.sleep(0.4)

            # 1. Histórico automático + deduplicação consecutiva + mais recente primeiro.
            went("abre /alfa", "/alfa", lambda: vm.run(f"open http://{home}/alfa"))
            eventually("numa janela", lambda: corner(vm))
            eventually(
                "grava /alfa em /sites/historico.txt",
                lambda: f"http://{home}/alfa\tAlfa & <Beta>" in vm.run("cat /sites/historico.txt"),
            )
            went("recarrega /alfa com Ctrl+R", "/alfa", lambda: vm.keys("ctrl-r"))
            history_after_reload = [line for line in vm.run("cat /sites/historico.txt").splitlines() if line.strip()]
            check(
                "reload não duplica entradas consecutivas no histórico",
                history_after_reload == [f"http://{home}/alfa\tAlfa & <Beta>"],
                str(history_after_reload),
            )

            went("abre /beta pela barra", "/beta", lambda: address(f"http://{home}/beta"))
            eventually(
                "grava /beta antes de /alfa no histórico",
                lambda: vm.run("cat /sites/historico.txt").splitlines()[:2]
                == [f"http://{home}/beta\tBeta", f"http://{home}/alfa\tAlfa & <Beta>"],
            )

            # 2. Favoritos persistentes com Ctrl+D (toggle adicionar/remover).
            vm.keys("ctrl-d")
            eventually(
                "Ctrl+D guarda /beta em /sites/favoritos.txt",
                lambda: f"http://{home}/beta\tBeta" in vm.run("cat /sites/favoritos.txt"),
            )
            went("volta a /alfa", "/alfa", lambda: address(f"http://{home}/alfa"))
            vm.keys("ctrl-d")
            eventually(
                "Ctrl+D guarda /alfa com título escapável",
                lambda: vm.run("cat /sites/favoritos.txt").splitlines()[:2]
                == [f"http://{home}/alfa\tAlfa & <Beta>", f"http://{home}/beta\tBeta"],
            )
            vm.keys("ctrl-d")
            eventually(
                "segundo Ctrl+D remove /alfa dos favoritos",
                lambda: vm.run("cat /sites/favoritos.txt").splitlines() == [f"http://{home}/beta\tBeta"],
            )
            vm.keys("ctrl-d")
            eventually(
                "terceiro Ctrl+D volta a guardar /alfa",
                lambda: f"http://{home}/alfa\tAlfa & <Beta>" in vm.run("cat /sites/favoritos.txt"),
            )

            # 3. Página local também é registada e pode ser guardada nos favoritos.
            vm.save("/nota.html", "<title>Nota local</title><p>Texto local</p>")
            address("/nota.html")
            eventually("abre /nota.html", lambda: "Texto local" in vm.run("ler"))
            vm.keys("ctrl-d")
            eventually(
                "regista /nota.html no histórico e favoritos",
                lambda: "/nota.html\tNota local" in vm.run("cat /sites/historico.txt")
                and "/nota.html\tNota local" in vm.run("cat /sites/favoritos.txt"),
            )

            # 4. Páginas internas vibe://favoritos, vibe://historico, Ctrl+B e Ctrl+H.
            address("vibe://favoritos")
            eventually(
                "vibe://favoritos mostra ligações guardadas",
                lambda: (page := vm.run("ler"))
                and "Favoritos" in page
                and "Alfa & <Beta>" in page
                and "Beta" in page
                and "Nota local" in page,
            )
            fav_page = vm.run("ler")
            match = re.search(r"(\d+)\]\s*Beta", fav_page) or re.search(r"Beta[^\[]*\[\w+\s+(\d+)", fav_page)
            check("favoritos têm ligação clicável para Beta", match is not None, fav_page)
            asked.clear()
            vm.run(f"clicar {match[1]}")
            eventually("clicar no favorito abre /beta", lambda: "/beta" in asked)

            vm.keys("ctrl-h")
            eventually(
                "Ctrl+H abre histórico",
                lambda: (page := vm.run("ler"))
                and "Histórico" in page
                and "Alfa & <Beta>" in page
                and "Nota local" in page,
            )
            address("vibe://historico")
            eventually("vibe://historico funciona pela barra", lambda: "Histórico" in vm.run("ler"))
            vm.keys("ctrl-b")
            eventually("Ctrl+B abre favoritos", lambda: "Favoritos" in vm.run("ler"))

            # 5. WebSocket RFC 6455 fim-a-fim.
            asked.clear()
            ws_seen.clear()
            address(f"http://{home}/ws-page")
            eventually("abre /ws-page", lambda: "/ws-page" in asked)
            eventually("servidor WebSocket recebe mensagem", lambda: ws_seen == ["ola-ws"])
            eventually("onmessage recebe eco do WebSocket", lambda: "/diz?ws=ola-ws" in asked)
            eventually("página mostra eco no DOM", lambda: "eco:ola-ws" in vm.run("ler"))
    finally:
        server.close()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
