use super::Value;
use super::{Column, Source};
use windows::Win32::{Foundation::FILETIME, System::Threading::GetSystemTimes};

#[derive(Default)]
pub struct Cpu(Option<(u64, u64)>);

fn usage((idle, total): (u64, u64), (old_idle, old_total): (u64, u64)) -> Option<f64> {
    let elapsed = total.checked_sub(old_total)?;
    let busy = elapsed.checked_sub(idle.checked_sub(old_idle)?)?;
    (elapsed > 0).then(|| 100. * busy as f64 / elapsed as f64)
}

impl Cpu {
    fn read(&mut self) -> Option<f64> {
        let mut times = [FILETIME::default(); 3];
        unsafe {
            GetSystemTimes(
                Some(&mut times[0]),
                Some(&mut times[1]),
                Some(&mut times[2]),
            )
            .ok()?;
        }
        let [idle, kernel, user] =
            times.map(|t| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64);
        // Kernel time includes idle time.
        let now = (idle, kernel + user);
        usage(now, self.0.replace(now)?)
    }
}
impl Source for Cpu {
    fn defaults(&self) -> Column {
        Column::new("CPU", "CPU", 0, 0x7dd3fc, 0x0369a1).kind(crate::settings::Kind::Percent)
    }
    fn sample(&mut self) -> Value {
        self.read()
            .map(Value::Percent)
            .unwrap_or_else(Value::missing)
    }
}
#[test]
fn idle_is_in_kernel() {
    assert_eq!(usage((75, 100), (0, 0)), Some(25.));
    assert_eq!(usage((0, 0), (0, 0)), None);
}
