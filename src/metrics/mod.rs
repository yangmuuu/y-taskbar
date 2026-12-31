mod value;
use value::History;
pub use value::Value;
mod cpu;
mod memory;
mod network;

use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub text: String,
    pub width: i32,
    pub dark: u32,
    pub light: u32,
}

impl Item {
    pub fn new(text: String, width: i32, dark: u32, light: u32) -> Self {
        Self {
            text,
            width,
            dark,
            light,
        }
    }
}

use crate::settings::{Column, Settings};
use std::{collections::HashMap, sync::mpsc};
pub trait Source: Send + 'static {
    fn defaults(&self) -> Column;
    fn sample(&mut self) -> Value;
}
pub fn sources() -> Vec<Box<dyn Source>> {
    vec![
        Box::new(cpu::Cpu::default()),
        Box::new(memory::Memory),
        Box::new(network::Network::new(0)),
        Box::new(network::Network::new(1)),
    ]
}

struct Worker {
    value: Arc<Mutex<History>>,
    timing: mpsc::Sender<Option<u64>>,
}
pub struct Feed(HashMap<String, Worker>);
impl Feed {
    pub fn start(settings: &Settings) -> Self {
        let mut workers = HashMap::new();
        for mut source in sources() {
            let value = Arc::new(Mutex::new(History::default()));
            let (timing, rx) = mpsc::channel::<Option<u64>>();
            workers.insert(
                source.defaults().id,
                Worker {
                    value: value.clone(),
                    timing,
                },
            );
            std::thread::spawn(move || {
                let mut delay = None;
                loop {
                    if let Some(ms) = delay {
                        let reading = source.sample();
                        value.lock().unwrap().push(reading);
                        match rx.recv_timeout(Duration::from_millis(ms)) {
                            Ok(v) => delay = v,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                        }
                    } else if let Ok(v) = rx.recv() {
                        delay = v;
                    } else {
                        break;
                    }
                }
            });
        }
        let feed = Self(workers);
        feed.configure(settings, None);
        feed
    }
    pub fn configure(&self, s: &Settings, old: Option<&Settings>) {
        for c in &s.columns {
            if old.is_some_and(|prev| {
                prev.columns
                    .iter()
                    .any(|p| p.id == c.id && p.ms == c.ms && p.enabled == c.enabled)
            }) {
                continue;
            }
            if let Some(w) = self.0.get(&c.id) {
                let _ = w.timing.send(c.enabled.then_some(c.ms));
            }
        }
    }
    pub fn items(&self, s: &Settings) -> Vec<Item> {
        let mut items: Vec<_> = s
            .columns
            .iter()
            .filter(|c| c.enabled)
            .filter_map(|c| {
                let value = self.0.get(&c.id)?.value.lock().unwrap().display(&c.format);
                let text = c.with_label(&value);
                Some(Item::new(
                    text,
                    (c.width * s.size + 7) / 14 + s.gap,
                    c.dark,
                    c.light,
                ))
            })
            .collect();
        if let Some(last) = items.last_mut() {
            last.width -= s.gap;
        }
        items
    }
}
// Prefer complete columns in registration order. Never clip half a metric.
pub fn widths(items: &[Item]) -> impl Iterator<Item = i32> + '_ {
    let mut total = items.iter().map(|i| i.width).sum::<i32>();
    items.iter().rev().map(move |i| {
        let width = total;
        total -= i.width;
        width
    })
}

#[test]
fn drops_whole_columns() {
    let items = [84, 82, 102, 102].map(|w| Item::new(String::new(), w, 0, 0));
    assert_eq!(widths(&items).collect::<Vec<_>>(), [370, 268, 166, 84]);
}

impl Column {
    pub fn with_label(&self, value: &str) -> String {
        let label = if self.kind == crate::settings::Kind::Memory && self.label == "内存" {
            ["内存", "已使用", "可用"][self.format.memory.min(2)]
        } else {
            &self.label
        };
        if label.is_empty() {
            value.to_owned()
        } else {
            format!("{label} {value}")
        }
    }

    // Measure the range of the configured format once, before the first sample.
    // Include the auto-precision transition (99.99 -> 100.0) and unit rollover.
    pub fn width_samples(&self) -> Vec<String> {
        use crate::settings::Kind;
        let mut samples = vec![self.with_label("—")];
        let mut add = |v| {
            let mut h = History::default();
            h.push(v);
            samples.push(self.with_label(&h.display(&self.format)));
        };
        match self.kind {
            Kind::Rate => {
                for power in (if self.format.min_mb { 2 } else { 0 })..=5 {
                    let scale = 1024f64.powi(power);
                    for n in [99.99, 1023.94, 1023.999] {
                        add(Value::Rate(n * scale));
                    }
                }
            }
            Kind::Memory if self.format.memory != 0 => {
                let total = match memory::Memory.sample() {
                    Value::Memory { total, .. } => total,
                    _ => 1024. * 1073741824.,
                };
                add(Value::Memory {
                    total,
                    available: if self.format.memory == 1 { 0. } else { total },
                });
            }
            Kind::Memory | Kind::Percent => add(Value::Percent(100.)),
            Kind::Text => {}
        }
        samples
    }
}
