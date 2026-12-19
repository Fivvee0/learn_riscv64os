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
pub struct UartInfo {
    pub dev: DeviceInfo,
    pub stride: u8,
}

#[derive(Clone, Copy)]
pub struct PlatformDevices {
    pub uart: UartInfo,
    pub plic: DeviceInfo,
    pub plic_ndev: u32,
    pub rtc: Option<DeviceInfo>,
    pub timebase_freq: u64,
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
            let reg_shift = dev
                .property("reg-shift")
                .and_then(|p| p.as_usize())
                .unwrap_or(0) as u8;
            let stride = 1 << reg_shift;
            UartInfo {
                dev: DeviceInfo {
                    base: reg.starting_address as u64,
                    size: reg.size.expect("can't read size of uart") as u64,
                    irq,
                },
                stride,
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

    let rtc = fdt.find_compatible(&["google,goldfish-rtc"]).map(|dev| {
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
    });

    let timebase_freq = fdt
        .find_node("/cpus")
        .and_then(|cpus| cpus.property("timebase-frequency"))
        .and_then(|prop| prop.as_usize())
        .expect("timebase-freq not found") as u64;

    PlatformDevices {
        uart,
        plic,
        plic_ndev,
        rtc,
        timebase_freq,
    }
}
