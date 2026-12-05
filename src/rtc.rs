use crate::dev::DeviceInfo;
use crate::vmm;
use crate::vmm::PageTable;
use riscv_goldfish::Rtc as RtcCrate;
use time::OffsetDateTime;

pub struct Rtc(u64);

impl Rtc {
    pub fn init(root_pt: &mut PageTable, rtc_device: DeviceInfo) -> Self {
        let rtc_phys = rtc_device.base;
        let rtc_virt = vmm::phys_to_virt(rtc_phys);
        root_pt.map_page(
            rtc_phys,
            rtc_virt,
            vmm::PteFlags::V | vmm::PteFlags::R | vmm::PteFlags::W,
        );
        Self(rtc_virt)
    }

    pub fn get_time(&self) {
        let rtc = RtcCrate::new(self.0 as usize);
        let unix_timestamp = rtc.get_unix_timestamp();
        match OffsetDateTime::from_unix_timestamp(unix_timestamp as i64) {
            Ok(dt) => {
                println!(
                    "time (RTC): {:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
                    dt.year(),
                    dt.month(),
                    dt.day(),
                    dt.hour(),
                    dt.minute(),
                    dt.second()
                );
            }
            Err(e) => {
                println!("time (RTC): invalid timestamp ({unix_timestamp}): {e}");
            }
        }
    }
}
