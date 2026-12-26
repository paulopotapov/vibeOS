"""Lê um GIF que se mexe sem usar nada do vibeOS, para ver se os que ele escreve estão bem."""


def codes(data: bytes, depth: int) -> bytes:
    """Desfaz a compressão: cada código é um bocado já visto, mais um ponto."""
    clear = 1 << depth
    first = [bytes([value]) for value in range(clear)] + [b"", b""]
    table, width, last = first[:], depth + 1, b""
    out, bits, count = [], 0, 0
    for byte in data:
        bits |= byte << count
        count += 8
        while count >= width:
            code, bits, count = bits & (1 << width) - 1, bits >> width, count - width
            if code == clear:
                table, width, last = first[:], depth + 1, b""
                continue
            if code == clear + 1:
                return b"".join(out)
            piece = table[code] if code < len(table) else last + last[:1]
            if code > len(table):
                raise ValueError("um código que ainda não existe")
            if last and len(table) < 4096:
                table.append(last + piece[:1])
            out.append(piece)
            last = piece
            if len(table) == 1 << width and width < 12:
                width += 1
    raise ValueError("acabou a meio")


def frames(data: bytes) -> tuple[int, int, list[tuple[int, bytes]]]:
    """A largura, a altura, e de cada imagem quantos milésimos dura e como fica a folha."""
    if data[:6] != b"GIF89a" or data[-1:] != b";":
        raise ValueError("não é um GIF inteiro")
    number = lambda at: int.from_bytes(data[at:at + 2], "little")
    width, height = number(6), number(8)
    if data[10] & 0x80:
        raise ValueError("não se esperavam cores para todas")
    sheet, all, at = bytearray(width * height * 3), [], 13
    wait, unseen = 0, None

    def blocks(at: int) -> tuple[bytes, int]:
        parts = []
        while size := data[at]:
            parts.append(data[at + 1:at + 1 + size])
            at += size + 1
        return b"".join(parts), at + 1

    while data[at] != 0x3B:
        if data[at] == 0x21:
            if data[at + 1] == 0xF9:
                wait, unseen = number(at + 4) * 10, data[at + 6] if data[at + 3] & 1 else None
            _, at = blocks(at + 2)
            continue
        if data[at] != 0x2C:
            raise ValueError(f"um bocado que não se conhece em {at}")
        x, y, w, h = (number(at + 1 + 2 * side) for side in range(4))
        count = 2 << (data[at + 9] & 7)
        colors = [data[at + 10 + 3 * one:at + 13 + 3 * one] for one in range(count)]
        at += 10 + 3 * count
        packed, end = blocks(at + 1)
        dots = codes(packed, data[at])
        at = end
        if len(dots) != w * h:
            raise ValueError("faltam pontos")
        for row in range(h):
            start = ((y + row) * width + x) * 3
            line = dots[row * w:(row + 1) * w]
            old = sheet[start:start + w * 3]
            new = b"".join(old[3 * at:3 * at + 3] if dot == unseen else colors[dot] for at, dot in enumerate(line)) if unseen in line else b"".join([colors[dot] for dot in line])
            sheet[start:start + w * 3] = new
        all.append((wait, bytes(sheet)))
    return width, height, all
