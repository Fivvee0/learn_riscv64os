build:
	clang --target=riscv64-unknown-none-elf -c hello.S -o hello.o
	ld.lld -Ttext=0x400000 hello.o -o ../initrd/hello
	rm hello.o
