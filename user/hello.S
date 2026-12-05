.section .text
.globl _start

_start:
    # sys_write(fd = 1, buf = msg, len = msg_len)
    li a7, 64 # syscall: sys_write
    li a0, 1 # fd = 1 (stdout)
    la a1, msg # string addr
    li a2, msg_end - msg  # length
    ecall # syscall

    # sys_exit(code = 0)
    li a7, 93 # syscall: sys_exit
    li a0, 0 # code = 0
    ecall # syscall

.section .rodata
msg:
    .ascii "hello from u-mode!\n"
msg_end:
