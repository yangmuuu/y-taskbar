use super::Value;
use super::{Column, Source};
use std::{collections::HashMap, time::Instant};
use windows::Win32::NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp};

type Counters = HashMap<u64, [u64; 2]>;
#[derive(Default)]
pub struct Network(Option<(Instant, Counters)>, usize);

fn counters() -> Option<Counters> {
    unsafe {
        let mut table = std::ptr::null_mut();
        GetIfTable2(&mut table).ok().ok()?;
        let rows =
            std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let mut result = Counters::new();
        for row in rows {
            // HardwareInterface bit excludes loopback and virtual adapters.
            if row.OperStatus == IfOperStatusUp
                && row.InterfaceAndOperStatusFlags._bitfield & 1 != 0
            {
                result.insert(row.InterfaceLuid.Value, [row.OutOctets, row.InOctets]);
            }
        }
        FreeMibTable(table.cast());
        Some(result)
    }
}

impl Network {
    pub fn new(index: usize) -> Self {
        Self(None, index)
    }
    fn read(&mut self) -> Option<[f64; 2]> {
        let now = counters()?;
        let time = Instant::now();
        let (last, old) = self.0.replace((time, now))?;
        let mut delta = [0u64; 2];
        for (id, values) in &self.0.as_ref()?.1 {
            if let Some(prev) = old.get(id) {
                for i in 0..2 {
                    delta[i] += values[i].saturating_sub(prev[i]);
                }
            }
        }
        Some(delta.map(|n| n as f64 / time.duration_since(last).as_secs_f64()))
    }
}
impl Source for Network {
    fn defaults(&self) -> Column {
        if self.1 == 0 {
            Column::new("上行", "↑", 0, 0x5eead4, 0x047857).kind(crate::settings::Kind::Rate)
        } else {
            Column::new("下行", "↓", 0, 0xfcd34d, 0x92400e).kind(crate::settings::Kind::Rate)
        }
    }
    fn sample(&mut self) -> Value {
        self.read()
            .map(|v| Value::Rate(v[self.1]))
            .unwrap_or_else(Value::missing)
    }
}
