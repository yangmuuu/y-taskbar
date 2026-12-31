use crate::settings::Format;

#[derive(Clone, Debug)]
pub enum Value {
    Percent(f64),
    Memory { total: f64, available: f64 },
    Rate(f64),
    Text(String),
}
impl Value {
    pub fn missing() -> Self {
        Self::Text("—".into())
    }
}
#[derive(Default)]
pub struct History(Vec<Value>);
impl History {
    pub fn push(&mut self, value: Value) {
        if self
            .0
            .last()
            .is_some_and(|v| std::mem::discriminant(v) != std::mem::discriminant(&value))
        {
            self.0.clear();
        }
        if self.0.len() == 3 {
            self.0.remove(0);
        }
        self.0.push(value);
    }
    pub fn display(&self, f: &Format) -> String {
        let Some(last) = self.0.last() else {
            return "—".into();
        };
        if let Value::Text(t) = last {
            return t.clone();
        }
        let count = self.0.len().min(1 + f.smooth.min(2));
        let n = self
            .0
            .iter()
            .rev()
            .take(count)
            .map(|v| match v {
                Value::Percent(n) | Value::Rate(n) => *n,
                Value::Memory { total, available } => match f.memory {
                    1 => (total - available) / 1073741824.,
                    2 => available / 1073741824.,
                    _ => 100. * (total - available) / total.max(1.),
                },
                Value::Text(_) => unreachable!(),
            })
            .sum::<f64>()
            / count as f64;
        let (number, unit, auto) = match last {
            Value::Memory { .. } if f.memory != 0 => (n, if f.hide_g { "" } else { " G" }, 1),
            Value::Memory { .. } | Value::Percent(_) => {
                (n, if f.hide_percent { "" } else { "%" }, 0)
            }
            Value::Rate(_) => {
                let mut i = 0;
                let mut value = n;
                while i < 5 && (value >= 1024. || (f.min_mb && i < 2)) {
                    i += 1;
                    value /= 1024.;
                }
                let units = if f.short {
                    ["B", "K", "M", "G", "T", "P"]
                } else {
                    [" B/s", " KB/s", " MB/s", " GB/s", " TB/s", " PB/s"]
                };
                (value, units[i], usize::from(i > 0 && value < 100.))
            }
            Value::Text(_) => unreachable!(),
        };
        let precision = match f.decimals {
            1 => 0,
            2 => 1,
            _ => auto,
        };
        format!("{number:.precision$}{unit}")
    }
}
#[test]
fn formats() {
    let mut h = History::default();
    let mut f = Format::default();
    h.push(Value::Rate(1536.));
    assert_eq!(h.display(&f), "1.5 KB/s");
    f.min_mb = true;
    f.short = true;
    h.push(Value::Rate(524288.));
    assert_eq!(h.display(&f), "0.5M");
    h.push(Value::Percent(10.));
    h.push(Value::Percent(11.));
    h.push(Value::Percent(15.));
    f.smooth = 1;
    assert_eq!(h.display(&f), "13%");
    f.smooth = 2;
    f.decimals = 2;
    f.hide_percent = true;
    assert_eq!(h.display(&f), "12.0");
    h.push(Value::Text("一言".into()));
    assert_eq!(h.display(&f), "一言");
}

#[test]
fn physical_memory() {
    let mut h = History::default();
    let mut f = Format::default();
    h.push(Value::Memory {
        total: 32. * 1073741824.,
        available: 8. * 1073741824.,
    });
    assert_eq!(h.display(&f), "75%");
    f.memory = 1;
    f.decimals = 1;
    assert_eq!(h.display(&f), "24 G");
    f.memory = 2;
    f.hide_g = true;
    assert_eq!(h.display(&f), "8");
}
