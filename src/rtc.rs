use crate::println;
use riscv_goldfish::Rtc;
use time::OffsetDateTime;

pub fn get_time(goldfish_rtc_virt_addr: u64) {
    let rtc = Rtc::new(goldfish_rtc_virt_addr as usize);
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
