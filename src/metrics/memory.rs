use super::Value;
use super::{Column, Source};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

pub struct Memory;
impl Source for Memory {
    fn defaults(&self) -> Column {
        Column::new("内存", "内存", 0, 0xc4b5fd, 0x6d28d9).kind(crate::settings::Kind::Memory)
    }
    fn sample(&mut self) -> Value {
        let mut m = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
            Value::Memory {
                total: m.ullTotalPhys as f64,
                available: m.ullAvailPhys as f64,
            }
        } else {
            Value::missing()
        }
    }
}
