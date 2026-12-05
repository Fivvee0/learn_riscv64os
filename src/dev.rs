use crate::mem;
use crate::vmm;
use fdt::Fdt;

#[derive(Clone, Copy)]
pub struct DeviceInfo {
    pub base: u64,
    pub size: u64,
    pub irq: Option<u32>,
}

#[derive(Clone, Copy)]
pub struct PlatformDevices {
    pub uart: DeviceInfo,
    pub plic: DeviceInfo,
    pub plic_ndev: u32,
    pub rtc: DeviceInfo,
    pub syscon: DeviceInfo,
    pub poweroff_val: u32,
    pub reboot_val: u32,
}

pub fn parse_dtb(dtb_virt_ptr: *const u8) -> PlatformDevices {
    let fdt = unsafe { Fdt::from_ptr(dtb_virt_ptr).expect("invalid dtb ptr") };

    let dtb_phys = vmm::virt_to_phys(dtb_virt_ptr as u64);
    let dtb_size = fdt.total_size() as u64;
    mem::MEMBLOCK
        .lock()
        .reserve(dtb_phys, dtb_size)
        .expect("error when reserving dtb memory");

    let uart = fdt
        .find_compatible(&["ns16550a"])
        .map(|dev| {
            let reg = dev.reg().unwrap().next().unwrap();
            let irq = dev
                .interrupts()
                .and_then(|mut it| it.next())
                .map(|i| i as u32);
            DeviceInfo {
                base: reg.starting_address as u64,
                size: reg.size.expect("can't read size of uart") as u64,
                irq,
            }
        })
        .expect("uart not found");

    let plic_dev = fdt
        .find_compatible(&["sifive,plic-1.0.0", "riscv,plic0"])
        .expect("plic not found");

    let plic = {
        let reg = plic_dev.reg().unwrap().next().unwrap();
        DeviceInfo {
            base: reg.starting_address as u64,
            size: reg.size.expect("can't read size of plic") as u64,
            irq: None,
        }
    };

    let plic_ndev = plic_dev
        .property("riscv,ndev")
        .and_then(|p| p.as_usize())
        .expect("plic riscv,ndev not found") as u32;

    let rtc = fdt
        .find_compatible(&["google,goldfish-rtc"])
        .map(|dev| {
            let reg = dev.reg().unwrap().next().unwrap();
            let irq = dev
                .interrupts()
                .and_then(|mut it| it.next())
                .map(|i| i as u32);
            DeviceInfo {
                base: reg.starting_address as u64,
                size: reg.size.expect("can't read size of goldfish_rtc") as u64,
                irq,
            }
        })
        .expect("rtc not found");

    let syscon = fdt
        .find_compatible(&["syscon"])
        .map(|node| {
            let reg = node.reg().unwrap().next().unwrap();
            DeviceInfo {
                base: reg.starting_address as u64,
                size: reg.size.expect("can't read size of syscon") as u64,
                irq: None,
            }
        })
        .expect("syscon not found");

    let poweroff_val = fdt
        .find_compatible(&["syscon-poweroff"])
        .and_then(|n| n.property("value"))
        .and_then(|p| p.as_usize())
        .expect("poweroff val not found") as u32;

    let reboot_val = fdt
        .find_compatible(&["syscon-reboot"])
        .and_then(|n| n.property("value"))
        .and_then(|p| p.as_usize())
        .expect("reboot val not found") as u32;

    PlatformDevices {
        uart,
        plic,
        plic_ndev,
        rtc,
        syscon,
        poweroff_val,
        reboot_val,
    }
}
