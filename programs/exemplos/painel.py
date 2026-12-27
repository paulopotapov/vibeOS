# Painel do sistema e tarefas para o vibeOS.
# Corre-se no ambiente grafico: python /exemplos/painel.py
import ui, db, vibeos, datetime

DB_PATH = "tarefas.db"
TABLE = "tarefas"
W, H = 420, 280
ROW_X, ROW_Y, ROW_W, ROW_H = 16, 104, 388, 26


def desenhar(win):
    tarefas = db.select(DB_PATH, TABLE)[:6]
    agora = vibeos.date()["iso"]
    hoje = datetime.today()
    mem_mb = vibeos.memory() // (1024 * 1024)
    win.clear(0x0F172A)
    win.rect(0, 0, W, 64, 0x161B26)
    win.rect(0, 64, W, 4, 0x38BDF8)
    win.text(16, 14, "Painel vibeOS", 0xF8FAFC, size=20)
    win.text(16, 42, f"{agora}  |  RAM livre: {mem_mb} MiB", 0x94A3B8, size=12)
    win.text(16, 78, "Tarefas (tarefas.db)", 0x38BDF8, size=14)
    win.text(318, 80, hoje, 0x64748B, size=12)
    if len(tarefas) == 0:
        win.text(16, ROW_Y + 8, "Sem tarefas. Use tarefas.py add ...", 0x64748B, size=13)
    for i, t in enumerate(tarefas):
        y = ROW_Y + i * ROW_H
        feita = bool(t.get("feita", False))
        marca = "[x]" if feita else "[ ]"
        cor = 0x4FD18B if feita else 0xF59E0B
        titulo = str(t.get("titulo", ""))
        if len(titulo) > 36:
            titulo = titulo[:33] + "..."
        win.rect(ROW_X, y, ROW_W, 22, 0x1E293B)
        win.text(ROW_X + 8, y + 4, marca, cor, size=13)
        win.text(ROW_X + 42, y + 4, titulo, 0xE2E8F0, size=13)
    win.show()
    return tarefas


def main():
    win = ui.window("Painel vibeOS", W, H)
    tarefas = desenhar(win)
    while True:
        ev = win.wait(1000)
        if ev["type"] == "close" or (ev["type"] == "key" and ev["key"] == "Escape"):
            break
        if ev["type"] == "click":
            x, y = ev["x"], ev["y"]
            if ROW_X <= x < ROW_X + ROW_W and ROW_Y <= y < ROW_Y + len(tarefas) * ROW_H:
                t = tarefas[(y - ROW_Y) // ROW_H]
                if "id" in t:
                    db.update(DB_PATH, TABLE, t["id"], {"feita": not bool(t.get("feita", False))})
                    tarefas = desenhar(win)
        elif ev["type"] == "timeout":
            tarefas = desenhar(win)
    win.close()


main()
