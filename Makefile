PROJ_NAME    := learn_riscv64os
TARGET       := riscv64gc-unknown-none-elf
KERNEL_BIN   := target/$(TARGET)/release/$(PROJ_NAME)
OVMF_CODE    := /usr/share/edk2/riscv64/RISCV_VIRT_CODE.fd
CARGO        := cargo
CC           := clang
QEMU         := qemu-system-riscv64

QEMU_MACHINE := virt
QEMU_MEMORY  := 512M
QEMU_FLAGS   := -M $(QEMU_MACHINE) -m $(QEMU_MEMORY) -nographic \
		-drive if=pflash,unit=0,format=raw,file=$(OVMF_CODE),readonly=on \
		-drive file=fat:rw:iso_root,format=raw

ISO_ROOT     := iso_root

LIMINE_DIR   := limine
LIMINE_VER   := v12.11.3
LIMINE_URL   := https://github.com/Limine-Bootloader/Limine/releases/download/$(LIMINE_VER)/limine-binary.tar.gz

USER_SRCS     := $(wildcard $(APPS_DIR)/*.S)
USER_PROGRAMS := $(notdir $(USER_SRCS:.S=.elf))

.PHONY: all build run debug clean check fmt clippy limine

all: build

build: $(KERNEL_BIN) \
       $(ISO_ROOT)/boot/kernel \
       $(ISO_ROOT)/boot/limine/limine.conf \
       $(ISO_ROOT)/EFI/BOOT/BOOTRISCV64.EFI

run: build
	$(QEMU) $(QEMU_FLAGS)

debug: build
	$(QEMU) $(QEMU_FLAGS) -s -S

check:
	$(CARGO) check

fmt:
	$(CARGO) fmt

clippy:
	$(CARGO) clippy -- -D warnings

limine:
	rm -rf $(LIMINE_DIR)
	mkdir -p $(LIMINE_DIR)
	curl -L $(LIMINE_URL) | tar -xz -C $(LIMINE_DIR) --strip-components=1

$(LIMINE_DIR)/BOOTRISCV64.EFI:
	$(MAKE) limine

clean:
	$(CARGO) clean
	rm -rf $(ISO_ROOT) $(ROOTFS)

$(KERNEL_BIN): $(wildcard src/**.rs) Cargo.toml link.ld rust-toolchain.toml
	$(CARGO) build --release

$(ISO_ROOT)/boot/kernel: $(KERNEL_BIN)
	mkdir -p $(ISO_ROOT)/boot
	cp $< $@

$(ISO_ROOT)/EFI/BOOT/BOOTRISCV64.EFI: $(LIMINE_DIR)/BOOTRISCV64.EFI
	mkdir -p $(ISO_ROOT)/EFI/BOOT
	cp $< $@

$(ISO_ROOT)/boot/limine/limine.conf: limine.conf
	mkdir -p $(ISO_ROOT)/boot/limine
	cp $< $@
