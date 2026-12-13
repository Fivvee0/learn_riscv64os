use crate::trap::*;

pub fn syscall_handler(tf: &mut TrapFrame) {
    tf.sepc += 4;
    let syscall_id = tf.regs[17]; // a7 = x17
    match syscall_id {
        // write
        64 => {
            let fd = tf.regs[10]; // a0
            let buf_ptr = tf.regs[11] as u64; // a1
            let len = tf.regs[12]; // a2
            tf.regs[10] = sys_write(fd, buf_ptr, len) as usize;
        }
        // exit
        93 => {
            let code = tf.regs[10] as i32;
            log::info!("user process exited with code {code}");
            unsafe {
                LAST_EXIT_CODE = code;
                let mut dummy = KernelContext::default();
                switch_context(&mut dummy, &raw const KERNEL_RETURN_CTX);
            }
            unreachable!();
        }
        _ => {
            log::warn!("unknown syscall {syscall_id} at sepc={:#x}", tf.sepc - 4);
            tf.regs[10] = (-38_isize) as usize; // -ENOSYS
        }
    }
}

fn sys_write(fd: usize, buf_ptr: u64, len: usize) -> isize {
    if fd != 1 {
        return -1;
    }

    let Some(end_ptr) = buf_ptr.checked_add(len as u64) else {
        return -1;
    };
    if buf_ptr == 0 || end_ptr >= 0x0000_8000_0000_0000 {
        return -1;
    }

    let slice = unsafe { core::slice::from_raw_parts(buf_ptr as *const u8, len) };
    if let Ok(s) = core::str::from_utf8(slice) {
        print!("{s}");
    } else {
        for &b in slice {
            print!("{}", b as char);
        }
    }

    len as isize
}
