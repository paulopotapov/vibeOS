CC := clang
RUST_HOST := $(shell rustc -vV | sed -n 's/^host: //p')
RUST_LLD := $(shell rustc --print sysroot)/lib/rustlib/$(RUST_HOST)/bin/rust-lld
QEMU ?= qemu-system-aarch64

.PHONY: all run smoke clean
all: build/vibeos.elf

build:
	mkdir -p build

build/boot.o: boot.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/demo_kernel.o: demo_kernel.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/exceptions.o: exceptions.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/context_switch.o: context_switch.s | build
	$(CC) -target aarch64-unknown-none-elf -c $< -o $@

build/vibeos.elf: build/boot.o build/exceptions.o build/context_switch.o build/demo_kernel.o linker.ld
	$(RUST_LLD) -flavor gnu -m aarch64elf -T linker.ld -nostdlib -o $@ build/boot.o build/exceptions.o build/context_switch.o build/demo_kernel.o

run: build/vibeos.elf
	$(QEMU) -machine virt -cpu cortex-a53 -m 128M -smp 4 -display none -serial stdio -monitor none -kernel $<

smoke: build/vibeos.elf
	python3 tests/smoke.py $(QEMU) $<

clean:
	$(RM) -r build
