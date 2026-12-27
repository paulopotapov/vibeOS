CC := clang
RUSTC := rustc
RUST_TARGET := aarch64-unknown-none
RUST_HOST := $(shell rustc -vV | sed -n 's/^host: //p')
RUST_LLD := $(shell rustc --print sysroot)/lib/rustlib/$(RUST_HOST)/bin/rust-lld
RUST_SOURCES := $(wildcard src/*.rs src/apps/*.rs src/net/*.rs src/crypto/*.rs src/tls/* src/sound/*.rs src/share/*.rs src/picture/*.rs src/picture/*/* programs/exemplos/*)
RUST_FLAGS := --edition=2021 --target $(RUST_TARGET) --crate-type staticlib -C opt-level=2 -C panic=abort -C relocation-model=static
QEMU ?= qemu-system-aarch64

.PHONY: all run desktop check test test-https smoke smoke-disk smoke-desktop smoke-browser smoke-preview smoke-projects smoke-reader smoke-orders smoke-programs smoke-vibe smoke-python smoke-network smoke-projects smoke-sound smoke-log asm-demo smoke-asm clean
all: build/vibeos.elf

build:
	mkdir -p build

build/boot.o: boot.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/demo_kernel.o: demo_kernel.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/exceptions.o: exceptions.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/irq.o: irq.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/cpus.o: cpus.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/sound.o: sound.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/aes.o: aes.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/canvas.o: canvas.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/crc.o: crc.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/mmu.o: mmu.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/context_switch.o: context_switch.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

# Os programas que correm em cima do kernel. Vão dentro da imagem dele.
PROGRAMS := $(patsubst programs/%.rs,build/programs/%,$(filter-out programs/system.rs programs/music.rs programs/wav.rs,$(wildcard programs/*.rs)))

# Os programas querem-se pequenos; o Navegador passa a vida a correr JavaScript e quer-se rápido.
PROGRAM_OPT := s
build/programs/navegador: PROGRAM_OPT := 2

build/programs/%: programs/%.rs programs/system.rs programs/music.rs programs/wav.rs programs/program.ld $(wildcard programs/vibe/*.rs programs/asm/*.rs programs/python/*.rs programs/navegador/*.rs programs/navegador/*/*.rs programs/navegador/*.s programs/navegador/faces/brotli.bin programs/navegador/*/*.js programs/navegador/*/*.css programs/navegador/js/library/* programs/pdf/*.rs programs/pdf/*.s programs/pdf/letras/* programs/letras/* src/crypto/hash.rs src/search.rs src/picture/*.rs src/picture/*/*) src/abi.rs src/crc.rs crc.s src/font.rs src/heap.rs src/maths.rs src/http.rs src/keys.rs src/line.rs | build
	mkdir -p build/programs
	$(RUSTC) --edition=2021 --target $(RUST_TARGET) -C opt-level=$(PROGRAM_OPT) -C panic=abort -C relocation-model=static -C force-frame-pointers=yes -C strip=symbols -C link-arg=-Tprograms/program.ld -C link-arg=-zmax-page-size=4096 -o $@ $<

build/libvibeos.a: $(RUST_SOURCES) $(PROGRAMS) | build
	$(RUSTC) $(RUST_FLAGS) -o $@ src/main.rs

# Igual ao kernel normal, mais comandos que o fazem falhar de propósito.
build/libvibeos-crash.a: $(RUST_SOURCES) $(PROGRAMS) | build
	$(RUSTC) $(RUST_FLAGS) --cfg crash_test -o $@ src/main.rs

build/vibeos.elf: build/boot.o build/exceptions.o build/irq.o build/context_switch.o build/mmu.o build/cpus.o build/sound.o build/aes.o build/canvas.o build/crc.o build/libvibeos.a linker.ld
	$(RUST_LLD) -flavor gnu -m aarch64elf -T linker.ld -nostdlib -o $@ build/boot.o build/exceptions.o build/irq.o build/context_switch.o build/mmu.o build/cpus.o build/sound.o build/aes.o build/canvas.o build/crc.o build/libvibeos.a

build/vibeos-crash.elf: build/boot.o build/exceptions.o build/irq.o build/context_switch.o build/mmu.o build/cpus.o build/sound.o build/aes.o build/canvas.o build/crc.o build/libvibeos-crash.a linker.ld
	$(RUST_LLD) -flavor gnu -m aarch64elf -T linker.ld -nostdlib -o $@ build/boot.o build/exceptions.o build/irq.o build/context_switch.o build/mmu.o build/cpus.o build/sound.o build/aes.o build/canvas.o build/crc.o build/libvibeos-crash.a

build/vibeos-asm.elf: build/boot.o build/exceptions.o build/irq.o build/context_switch.o build/demo_kernel.o linker.ld
	$(RUST_LLD) -flavor gnu -m aarch64elf -T linker.ld -nostdlib -o $@ build/boot.o build/exceptions.o build/irq.o build/context_switch.o build/demo_kernel.o

# A QEMU ainda oferece por omissão a versão antiga do virtio; pedir a atual.
# Num Mac com processador da Apple corre no próprio processador, muito mais depressa. `HVF=`
# volta a imitar um cortex-a53. O GICv2 tem de ser o da QEMU: a Apple não o faz.
HVF ?= $(filter Darwin-arm64,$(shell uname -sm | tr ' ' '-'))
PROCESSOR = $(if $(HVF),-accel hvf -machine virt$(comma)gic-version=2$(comma)kernel-irqchip=off -cpu host,-machine virt$(comma)gic-version=2 -cpu cortex-a53)
MACHINE = $(PROCESSOR) -m 1G -smp 4 -global virtio-mmio.force-legacy=false
# O que o vibeOS servir na porta 8000 aparece neste computador em localhost:8000, se
# mais ninguém a estiver a usar.
FREE_PORT = import socket; s = socket.socket(); s.bind(("127.0.0.1", 8000)); print(",hostfwd=tcp:127.0.0.1:8000-:8000")
NETWORK = -netdev user,id=net$(shell python3 -c '$(FREE_PORT)' 2>/dev/null) -device virtio-net-device,netdev=net
# De onde vêm os números secretos do https.
LUCK := -device virtio-rng-device
# Só com saída: com entrada, o macOS perguntava se a QEMU pode usar o microfone. As
# versões da QEMU antes da 8.2 não têm esta placa, e então fica tudo calado.
AUDIO ?= $(if $(filter Darwin,$(shell uname)),coreaudio,none)
SOUND = $(if $(shell $(QEMU) -device help 2>/dev/null | grep virtio-sound-device),-audiodev $(AUDIO)$(comma)id=som -device virtio-sound-device$(comma)audiodev=som$(comma)streams=1)
comma := ,
DISK := -drive file=disk.img,if=none,format=raw,id=disk -device virtio-blk-device,drive=disk

# Esta pasta aparece lá dentro com o comando share e nos Ficheiros. SHARE= não partilha nada.
SHARE ?= partilha
SHARED = $(if $(SHARE),$(if $(shell $(QEMU) -device help 2>/dev/null | grep virtio-9p-device),-fsdev "local$(comma)id=partilha$(comma)path=$(patsubst ~%,$(HOME)%,$(SHARE))$(comma)security_model=none" -device virtio-9p-device$(comma)fsdev=partilha$(comma)mount_tag=partilha))

partilha:
	mkdir -p $@

run: build/vibeos.elf disk.img | partilha
	$(QEMU) $(MACHINE) $(DISK) $(NETWORK) $(LUCK) $(SOUND) $(SHARED) -display none -serial stdio -monitor none -kernel $<

# Com ecrã, teclado e rato, numa janela da QEMU. O terminal continua aqui.
SCREEN := -device virtio-gpu-device -device virtio-keyboard-device -device virtio-tablet-device

desktop: build/vibeos.elf disk.img | partilha
	$(QEMU) $(MACHINE) $(DISK) $(NETWORK) $(LUCK) $(SOUND) $(SHARED) $(SCREEN) -serial stdio -monitor none -kernel $<

# O disco da VM: 64 MiB, que só ocupam espaço à medida que se usam. Fica fora de
# build/ para `make clean` não apagar os ficheiros de ninguém.
disk.img:
	dd if=/dev/zero of=$@ bs=1048576 count=0 seek=64


# Tudo: primeiro sem VM, depois cada parte numa VM.
check: test test-https smoke smoke-disk smoke-desktop smoke-browser smoke-preview smoke-orders smoke-programs smoke-vibe smoke-network smoke-projects smoke-sound smoke-log smoke-asm

# A parte do kernel que não precisa de VM, testada no computador.
test: | build
	$(RUSTC) --edition=2021 --test -O -C debug-assertions=on -o build/host-tests tests/host.rs
	build/host-tests
	$(RUSTC) --edition=2021 -O -C debug-assertions=on -o build/asm-host tests/asm_host.rs
	python3 tests/asm_random.py build/asm-host
	$(RUSTC) --edition=2021 --test -O -C debug-assertions=on -o build/pdf-tests tests/pdf_host.rs
	build/pdf-tests

# O https, também sem VM, contra servidores a correr aqui.
test-https: | build
	$(RUSTC) --edition=2021 -O -C debug-assertions=on -o build/tls-client tests/tls_client.rs
	python3 tests/secure.py build/tls-client

smoke: build/vibeos.elf
	python3 tests/smoke.py $(QEMU) $<

smoke-disk: build/vibeos.elf
	python3 tests/smoke_disk.py $(QEMU) $<

smoke-desktop: build/vibeos.elf build/vibeos-crash.elf
	python3 tests/smoke_desktop.py $(QEMU) build/vibeos.elf build/vibeos-crash.elf

smoke-browser: build/vibeos.elf
	python3 tests/smoke_browser.py $(QEMU) $<

smoke-preview: build/vibeos.elf
	python3 tests/smoke_preview.py $(QEMU) $<

# Opcional: usa a demo React já construída no Mac.
smoke-live-react: build/vibeos.elf
	python3 tests/smoke_live_react.py $(QEMU) $<

smoke-reader: build/vibeos.elf
	$(RUSTC) --edition=2021 -O -o build/pdf-host tests/pdf_host.rs
	python3 tests/smoke_reader.py $(QEMU) $< build/pdf-host

smoke-orders: build/vibeos.elf
	python3 tests/smoke_orders.py $(QEMU) $<

smoke-programs: build/vibeos.elf
	python3 tests/smoke_programs.py $(QEMU) $<

smoke-vibe: build/vibeos.elf
	python3 tests/smoke_vibe.py $(QEMU) $<

smoke-python: build/vibeos.elf
	python3 tests/smoke_python.py $(QEMU) $<

smoke-network: build/vibeos.elf
	python3 tests/smoke_network.py $(QEMU) $<

smoke-projects: build/vibeos.elf
	python3 tests/smoke_projects.py $(QEMU) $<

smoke-sound: build/vibeos.elf
	python3 tests/smoke_sound.py $(QEMU) $<

smoke-log: build/vibeos.elf build/vibeos-crash.elf
	python3 tests/smoke_log.py $(QEMU) build/vibeos.elf build/vibeos-crash.elf

asm-demo: build/vibeos-asm.elf

smoke-asm: build/vibeos-asm.elf
	python3 tests/smoke_asm.py $(QEMU) $<

clean:
	$(RM) -r build
