CC := clang
RUSTC := rustc
RUST_TARGET := aarch64-unknown-none
RUST_HOST := $(shell rustc -vV | sed -n 's/^host: //p')
RUST_LLD := $(shell rustc --print sysroot)/lib/rustlib/$(RUST_HOST)/bin/rust-lld
RUST_SOURCES := $(wildcard src/*.rs)
RUST_FLAGS := --edition=2021 --target $(RUST_TARGET) --crate-type staticlib -C opt-level=s -C panic=abort -C relocation-model=static
QEMU ?= qemu-system-aarch64

.PHONY: all run test smoke smoke-log asm-demo smoke-asm clean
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

build/mmu.o: mmu.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/context_switch.o: context_switch.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/libvibeos.a: $(RUST_SOURCES) | build
	$(RUSTC) $(RUST_FLAGS) -o $@ src/main.rs

# Igual ao kernel normal, mais comandos que o fazem falhar de propósito.
build/libvibeos-crash.a: $(RUST_SOURCES) | build
	$(RUSTC) $(RUST_FLAGS) --cfg crash_test -o $@ src/main.rs

build/vibeos.elf: build/boot.o build/exceptions.o build/irq.o build/context_switch.o build/mmu.o build/libvibeos.a linker.ld
	$(RUST_LLD) -flavor gnu -m aarch64elf -T linker.ld -nostdlib -o $@ build/boot.o build/exceptions.o build/irq.o build/context_switch.o build/mmu.o build/libvibeos.a

build/vibeos-crash.elf: build/boot.o build/exceptions.o build/irq.o build/context_switch.o build/mmu.o build/libvibeos-crash.a linker.ld
	$(RUST_LLD) -flavor gnu -m aarch64elf -T linker.ld -nostdlib -o $@ build/boot.o build/exceptions.o build/irq.o build/context_switch.o build/mmu.o build/libvibeos-crash.a

build/vibeos-asm.elf: build/boot.o build/exceptions.o build/irq.o build/context_switch.o build/demo_kernel.o linker.ld
	$(RUST_LLD) -flavor gnu -m aarch64elf -T linker.ld -nostdlib -o $@ build/boot.o build/exceptions.o build/irq.o build/context_switch.o build/demo_kernel.o

run: build/vibeos.elf
	$(QEMU) -machine virt,gic-version=2 -cpu cortex-a53 -m 128M -smp 4 -display none -serial stdio -monitor none -kernel $<

# A parte do kernel que não precisa de VM, testada no computador.
test: | build
	$(RUSTC) --edition=2021 --test -C debug-assertions=on -o build/host-tests tests/host.rs
	build/host-tests

smoke: build/vibeos.elf
	python3 tests/smoke.py $(QEMU) $<

smoke-log: build/vibeos.elf build/vibeos-crash.elf
	python3 tests/smoke_log.py $(QEMU) build/vibeos.elf build/vibeos-crash.elf

asm-demo: build/vibeos-asm.elf

smoke-asm: build/vibeos-asm.elf
	python3 tests/smoke_asm.py $(QEMU) $<

clean:
	$(RM) -r build
