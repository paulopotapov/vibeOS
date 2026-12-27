# Janela interativa em Python no vibeOS.
# Corre-se no ambiente grafico: python /exemplos/janela.py
import ui
import random

win = ui.window("Python UI", 360, 220)
win.clear(0x182030)
win.rect(24, 24, 150, 90, 0xFF6B35)
win.circle(260, 75, 42, 0x4FD18B)
win.text(24, 150, "Ola Python UI!", 0xF0F4F8, size=20)
win.show()

while True:
    ev = win.wait(100)
    if ev["type"] == "close":
        break
    if ev["type"] == "key" and ev["key"] == "Escape":
        break
    if ev["type"] == "click":
        cor = random.randint(0x404040, 0xFFFFFF)
        win.circle(ev["x"], ev["y"], 14, cor)
        win.show()

win.close()
