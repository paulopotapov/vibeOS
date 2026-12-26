"""Gera src/tls/roots.bin: em que autoridades o vibeOS confia para https.

    python3 tools/roots.py cacert.pem

`cacert.pem` é a lista da Mozilla, por exemplo a que vem no pacote `certifi`. Só fica o
nome e a chave de cada autoridade; ver `read_roots` em src/tls/x509.rs. As que têm uma
chave que o vibeOS não sabe usar ficam de fora.
"""

import base64
import hashlib
import pathlib
import re
import sys

OUTPUT = pathlib.Path(__file__).resolve().parent.parent / "src/tls/roots.bin"
RSA = bytes.fromhex("06092a864886f70d010101")
CURVES = (bytes.fromhex("06082a8648ce3d030107"), bytes.fromhex("06052b81040022"))


def split(data: bytes) -> list[bytes]:
    """Os valores ASN.1 que estão uns a seguir aos outros."""
    parts = []
    while data:
        size, start = data[1], 2
        if size >= 0x80:
            start += size - 0x80
            size = int.from_bytes(data[2:start], "big")
        parts.append(data[: start + size])
        data = data[start + size :]
    return parts


def inside(data: bytes) -> bytes:
    return data[2 if data[1] < 0x80 else 2 + data[1] - 0x80 :]


def main(path: str) -> None:
    # certifi 2026.11.20, certifi/cacert.pem. Rever a lista antes de atualizar.
    pem = pathlib.Path(path).read_bytes()
    if hashlib.sha256(pem).hexdigest() != "bb92c6ac31c92f4f553bffd6bf093db02c858c23e111b0b4df9bafa3fdbe00d1":
        raise SystemExit("O PEM não corresponde à versão revista de certifi.")
    text = pem.decode("ascii")
    out, count = b"", 0
    for block in re.findall("-----BEGIN CERTIFICATE-----(.*?)-----END", text, re.S):
        body = split(inside(base64.b64decode(block)))[0]
        fields = [field for field in split(inside(body)) if field[0] != 0xA0]
        subject, key = inside(fields[4]), fields[5]
        if RSA not in key[:40] and not any(curve in key[:40] for curve in CURVES):
            print("de fora:", subject)
            continue
        count += 1
        for part in (subject, key):
            out += len(part).to_bytes(2, "big") + part
    if "--check" in sys.argv:
        if OUTPUT.read_bytes() != out:
            raise SystemExit("roots.bin não corresponde ao PEM.")
    else:
        OUTPUT.write_bytes(out)
    print(f"{count} autoridades, {len(out)} bytes")


if __name__ == "__main__":
    main(sys.argv[1])
