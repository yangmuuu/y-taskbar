#![windows_subsystem = "windows"]
mod dialog;
mod emoji;
mod metrics;
mod modern;
mod overlay;
mod render;
mod settings;
mod system;
mod taskbar;
mod tray;

use gpui_kit::{
    component::input::{Input, InputEvent, InputState},
    prelude::*,
    *,
};
use settings::Settings;
use std::collections::HashMap;
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
};
fn owner() -> usize {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == std::process::id() {
            hwnd.0 as usize
        } else {
            0
        }
    }
}

struct Dashboard {
    config: Settings,
    labels: HashMap<String, Entity<InputState>>,
    items: Vec<metrics::Item>,
    light: bool,
    control: std::sync::Arc<std::sync::Mutex<overlay::Control>>,
    status: String,
    saved: bool,
    confirm_reset: bool,
    page: usize,
    expanded: Option<String>,
    picker: Option<String>,
    logo: std::sync::Arc<Image>,
    smile: std::sync::Arc<Image>,
    scroll: ScrollHandle,
    tray: Option<tray::Tray>,
    startup: bool,
    admin: bool,
    error: String,
}
fn row() -> Div {
    div().flex().items_center().gap_2()
}
fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_3()
        .bg(rgb(0xf7f9fa))
        .rounded_lg()
        .border_1()
        .border_color(rgb(0xe1e7ed))
}
fn muted(s: impl Into<SharedString>) -> Div {
    div().text_xs().text_color(rgb(0x596b80)).child(s.into())
}
fn btn(id: impl Into<SharedString>, label: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    div()
        .id(id.into())
        .cursor_pointer()
        .flex()
        .justify_center()
        .items_center()
        .px_2()
        .h(px(30.))
        .rounded_md()
        .bg(rgb(if active { 0xe1f4ee } else { 0xf4f5f7 }))
        .text_color(rgb(if active { 0x006d54 } else { 0x425568 }))
        .hover(|s| s.bg(rgb(0xd7eae9)))
        .child(label.into())
}
fn switch(id: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    div()
        .id(id.into())
        .cursor_pointer()
        .flex()
        .items_center()
        .w(px(31.))
        .h(px(18.))
        .px(px(3.))
        .rounded_full()
        .bg(rgb(if on { 0x078879 } else { 0xb9c4cd }))
        .when(on, |r| r.justify_end())
        .child(div().size(px(12.)).rounded_full().bg(rgb(0xffffff)))
}
#[derive(Clone)]
struct DragMetric(String);
impl Render for DragMetric {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(rgb(0x12343c))
            .text_color(rgb(0xffffff))
            .child(self.0.clone())
    }
}
impl Dashboard {
    fn reset_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_reset = false;
        let defaults = Settings::default();
        if defaults.save().is_err() {
            self.saved = false;
            cx.notify();
            return;
        }
        self.saved = true;
        self.error.clear();
        self.config = defaults;
        self.labels = Self::labels(&self.config, window, cx);
        self.light = false;
        self.expanded = None;
        self.picker = None;
        self.page = 0;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.control.lock().unwrap().set(&self.config);
        if system::disable_startup().is_err() {
            self.error = "开机自启未关闭".into();
        }
        self.startup = system::startup();
        cx.notify();
    }
    fn apply(&mut self, cx: &mut Context<Self>) {
        self.confirm_reset = false;
        self.saved = self.config.save().is_ok();
        self.control.lock().unwrap().set(&self.config);
        cx.notify();
    }
    fn labels(
        config: &Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> HashMap<String, Entity<InputState>> {
        config
            .columns
            .iter()
            .map(|col| {
                let id = col.id.clone();
                let state =
                    cx.new(|cx| InputState::new(window, cx).default_value(col.label.clone()));
                cx.subscribe(&state, move |this, entity, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        if let Some(c) = this.config.columns.iter_mut().find(|c| c.id == id) {
                            c.label = emoji::label(&entity.read(cx).value());
                            this.apply(cx);
                        }
                    }
                })
                .detach();
                (col.id.clone(), state)
            })
            .collect()
    }

    fn step(
        cx: &mut Context<Self>,
        id: impl Into<String>,
        value: String,
        update: impl Fn(&mut Settings, i32) + Copy + 'static,
    ) -> Div {
        let id = id.into();
        row()
            .gap_1()
            .child(
                btn(format!("{id}-"), "−", false)
                    .w(px(25.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        update(&mut this.config, -1);
                        this.apply(cx)
                    })),
            )
            .child(div().w(px(46.)).text_center().child(value))
            .child(
                btn(format!("{id}+"), "+", false)
                    .w(px(25.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        update(&mut this.config, 1);
                        this.apply(cx)
                    })),
            )
    }

    fn options(&self, index: usize, cx: &mut Context<Self>) -> Div {
        use settings::Kind;
        let c = &self.config.columns[index];
        let f = &c.format;
        let choice = |cx: &mut Context<Self>,
                      title: &'static str,
                      options: &[&'static str],
                      active: usize,
                      set: fn(&mut settings::Format, usize)| {
            row()
                .child(title)
                .child(div().flex_1())
                .children(options.iter().enumerate().map(|(i, &label)| {
                    btn(format!("{index}-{title}-{i}"), label, active == i).on_click(cx.listener(
                        move |this, _, _, cx| {
                            set(&mut this.config.columns[index].format, i);
                            this.apply(cx)
                        },
                    ))
                }))
        };
        let i = index;
        let mut menu = card()
            .gap_2()
            .child(
                row()
                    .child("刷新间隔 (ms)")
                    .child(Self::step(
                        cx,
                        format!("freq{i}"),
                        if c.ms >= 60000 && c.ms % 60000 == 0 {
                            format!("{} 分", c.ms / 60000)
                        } else if c.ms >= 10000 {
                            format!("{} 秒", c.ms / 1000)
                        } else {
                            format!("{}", c.ms)
                        },
                        move |s, d| {
                            let c = &mut s.columns[i];
                            let at = if d < 0 { c.ms.saturating_sub(1) } else { c.ms };
                            let step = match at {
                                0..2000 => 250,
                                2000..10000 => 1000,
                                10000..60000 => 5000,
                                60000..300000 => 30000,
                                _ => 60000,
                            };
                            c.ms = (c.ms as i64 + (d * step) as i64).clamp(250, 3600000) as u64;
                        },
                    ))
                    .child(div().flex_1())
                    .child("列宽")
                    .child(Self::step(
                        cx,
                        format!("width{i}"),
                        if c.width == 0 {
                            "自动".into()
                        } else {
                            c.width.to_string()
                        },
                        move |s, d| {
                            let c = &mut s.columns[i];
                            c.width = if c.width == 0 {
                                if d > 0 { 64 } else { 0 }
                            } else if c.width <= 16 && d < 0 {
                                0
                            } else {
                                (c.width + d * 2).clamp(16, 600)
                            };
                        },
                    )),
            )
            .child(div().h(px(1.)).bg(rgb(0xe0e8ed)));
        match c.kind {
            Kind::Memory => {
                menu = menu.child(choice(
                    cx,
                    "显示方式",
                    &["占用率", "已使用", "可用"],
                    f.memory,
                    |f, i| f.memory = i,
                ));
                if f.memory != 0 {
                    menu = menu.child(choice(
                        cx,
                        "单位 G",
                        &["显示", "隐藏"],
                        f.hide_g as usize,
                        |f, i| f.hide_g = i == 1,
                    ));
                }
            }
            Kind::Rate => {
                menu = menu
                    .child(choice(
                        cx,
                        "速率格式",
                        &["1.2 MB/s", "1.2M"],
                        f.short as usize,
                        |f, i| f.short = i == 1,
                    ))
                    .child(choice(
                        cx,
                        "最小单位",
                        &["自动", "MB/s"],
                        f.min_mb as usize,
                        |f, i| f.min_mb = i == 1,
                    ));
            }
            Kind::Percent => {}
            Kind::Text => return menu,
        }
        if c.kind == Kind::Percent || (c.kind == Kind::Memory && f.memory == 0) {
            menu = menu.child(choice(
                cx,
                "百分号",
                &["显示", "隐藏"],
                f.hide_percent as usize,
                |f, i| f.hide_percent = i == 1,
            ));
        }
        menu.child(choice(
            cx,
            "小数位",
            &["自动", "0 位", "1 位"],
            f.decimals,
            |f, i| f.decimals = i,
        ))
        .child(choice(
            cx,
            "平滑",
            &["关", "2 次平均", "3 次平均"],
            f.smooth,
            |f, i| f.smooth = i,
        ))
    }

    fn column(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let c = &self.config.columns[i];
        let color = |cx: &mut Context<Self>, dark: bool| {
            let v = if dark { c.dark } else { c.light };
            row()
                .id(SharedString::from(format!("color-{i}-{dark}")))
                .cursor_pointer()
                .size(px(30.))
                .justify_center()
                .rounded_full()
                .hover(|s| s.bg(rgb(0xe9f1f2)))
                .child(
                    div()
                        .size(px(22.))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(0xdce3e6))
                        .p(px(2.))
                        .child(div().size_full().rounded_full().bg(rgb(v))),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let handle = owner();
                    let id = this.config.columns[i].id.clone();
                    cx.spawn(async move |view, cx| {
                        let result = cx
                            .background_executor()
                            .spawn(async move { dialog::color(HWND(handle as _), v) })
                            .await;
                        if let (Some(view), Some(v)) = (view.upgrade(), result) {
                            view.update(cx, |this, cx| {
                                if let Some(col) =
                                    this.config.columns.iter_mut().find(|col| col.id == id)
                                {
                                    if dark {
                                        col.dark = v;
                                    } else {
                                        col.light = v;
                                    }
                                    this.apply(cx);
                                }
                            });
                        }
                    })
                    .detach();
                }))
        };

        let open = self.expanded.as_ref() == Some(&c.id);
        let picking = self.picker.as_ref() == Some(&c.id);
        let header = row()
            .id(SharedString::from(format!("row{i}")))
            .drag_over::<DragMetric>(|s, _, _, _| s.bg(rgb(0xe6f8f3)))
            .on_drop(cx.listener(move |this, metric: &DragMetric, _, cx| {
                if let Some(origin) = this.config.columns.iter().position(|c| c.id == metric.0) {
                    if origin != i {
                        let col = this.config.columns.remove(origin);
                        this.config.columns.insert(i, col);
                        this.apply(cx);
                    }
                }
            }))
            .h(px(51.))
            .justify_between()
            .child(
                row()
                    .w(px(132.))
                    .gap_3()
                    .child(
                        div()
                            .id(SharedString::from(format!("grip{i}")))
                            .cursor(CursorStyle::OpenHand)
                            .w(px(22.))
                            .h(px(34.))
                            .flex()
                            .flex_col()
                            .justify_center()
                            .items_center()
                            .gap(px(3.))
                            .rounded_md()
                            .hover(|s| s.bg(rgb(0xf1f5f6)))
                            .children((0..3).map(|_| {
                                row().gap(px(3.)).children(
                                    (0..2).map(|_| {
                                        div().size(px(3.)).rounded_full().bg(rgb(0x8595a2))
                                    }),
                                )
                            }))
                            .on_drag(DragMetric(c.id.clone()), |info, _, _, cx| {
                                cx.new(|_| info.clone())
                            }),
                    )
                    .child(
                        switch(format!("enabled-{i}"), c.enabled).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let c = &mut this.config.columns[i];
                                c.enabled = !c.enabled;
                                this.apply(cx)
                            },
                        )),
                    )
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(c.id.clone())),
            )
            .child(
                row()
                    .w(px(158.))
                    .gap_1()
                    .child(div().w(px(120.)).child(Input::new(&self.labels[&c.id])))
                    .child(
                        btn(format!("emoji{i}"), "", picking)
                            .child(img(self.smile.clone()).size(px(18.)))
                            .text_size(px(20.))
                            .w(px(32.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.expanded = None;
                                if !picking {
                                    this.scroll.scroll_to_item(i + 1);
                                }
                                this.picker = if picking {
                                    None
                                } else {
                                    Some(this.config.columns[i].id.clone())
                                };
                                cx.notify();
                            })),
                    ),
            )
            .child(
                row()
                    .w(px(102.))
                    .justify_center()
                    .gap(px(20.))
                    .child(color(cx, true))
                    .child(color(cx, false)),
            )
            .child(
                btn(
                    format!("expand{i}"),
                    if open { "收起" } else { "设置" },
                    open,
                )
                .w(px(72.))
                .text_xs()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.picker = None;
                    if !open {
                        this.scroll.scroll_to_top_of_item(i + 1);
                    }
                    this.expanded = if open {
                        None
                    } else {
                        Some(this.config.columns[i].id.clone())
                    };
                    cx.notify();
                })),
            );
        div()
            .border_b_1()
            .border_color(rgb(0xebeff1))
            .child(header)
            .when(open, |v| v.child(div().pb_2().child(self.options(i, cx))))
            .when(picking, |v| {
                v.child(
                    row()
                        .pb_3()
                        .justify_between()
                        .children(
                            [
                                "🔥", "⚡", "🧠", "💾", "🚀", "📡", "🌐", "⬆️", "⬇️", "🐱", "❤️",
                                "🟢",
                            ]
                            .iter()
                            .enumerate()
                            .map(|(j, &icon)| {
                                btn(format!("pick{i}-{j}"), icon, false)
                                    .w(px(34.))
                                    .font_family("Segoe UI Emoji")
                                    .text_size(px(17.))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let id = &this.config.columns[i].id;
                                        this.labels[id].clone().update(cx, |state, cx| {
                                            state.set_value(icon, window, cx)
                                        });
                                        this.config.columns[i].label = icon.into();
                                        this.apply(cx);
                                        this.picker = None;
                                        cx.notify();
                                    }))
                            }),
                        )
                        .child(
                            btn(format!("label{i}"), "默认", false).on_click(cx.listener(
                                move |this, _, window, cx| {
                                    let id = &this.config.columns[i].id;
                                    if let Some(c) =
                                        Settings::default().columns.iter().find(|c| c.id == *id)
                                    {
                                        this.labels[id].clone().update(cx, |state, cx| {
                                            state.set_value(c.label.clone(), window, cx)
                                        });
                                        this.config.columns[i].label = c.label.clone();
                                        this.apply(cx);
                                    }
                                    this.picker = None;
                                    cx.notify();
                                },
                            )),
                        ),
                )
            })
    }
}
impl Render for Dashboard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.config;
        let offset = s.offset;
        let preview = row()
            .id("preview")
            .overflow_x_scroll()
            .rounded_lg()
            .px_2()
            .h(px(54.))
            .flex_1()
            .gap(px(s.gap as f32))
            .bg(rgb(if self.light { 0xeef3f5 } else { 0x122631 }))
            .font_family(SharedString::from(s.font.clone()))
            .text_size(px(s.size as f32))
            .font_weight(if s.bold {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .pt(px(s.top as f32))
            .pb(px(s.bottom as f32))
            .children(self.items.iter().enumerate().map(|(i, item)| {
                let gap = if i + 1 < self.items.len() { s.gap } else { 0 };
                div()
                    .flex_none()
                    .w(px((item.width - gap).max(1) as f32))
                    .truncate()
                    .text_color(rgb(if self.light { item.light } else { item.dark }))
                    .child(item.text.clone())
            }));

        let controls =
            match self.page {
                1 => div()
                    .flex()
                    .flex_col()
                    .gap_5()
                    .px_1()
                    .child(
                        row()
                            .child("字体")
                            .child(btn("font", format!("{}  ▾", s.font), false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    let handle = owner();
                                    let config = this.config.clone();
                                    cx.spawn(async move |view, cx| {
                                        let result = cx
                                            .background_executor()
                                            .spawn(async move {
                                                dialog::font(HWND(handle as _), &config)
                                            })
                                            .await;
                                        if let (Some(view), Some((name, size, bold))) =
                                            (view.upgrade(), result)
                                        {
                                            view.update(cx, |this, cx| {
                                                this.config.font = name;
                                                this.config.size = size;
                                                this.config.bold = bold;
                                                this.apply(cx);
                                            });
                                        }
                                    })
                                    .detach();
                                }),
                            ))
                            .child(Self::step(cx, "size", s.size.to_string(), |s, d| {
                                s.size = (s.size + d).clamp(8, 32)
                            }))
                            .child(btn("bold", "加粗", s.bold).on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.config.bold = !this.config.bold;
                                    this.apply(cx)
                                },
                            )))
                            .child(div().flex_1()),
                    )
                    .child(
                        row()
                            .justify_between()
                            .child(row().child("列间距").child(Self::step(
                                cx,
                                "gap",
                                s.gap.to_string(),
                                |s, d| s.gap = (s.gap + d).clamp(0, 48),
                            )))
                            .child(row().child("上边距").child(Self::step(
                                cx,
                                "top",
                                s.top.to_string(),
                                |s, d| s.top = (s.top + d).clamp(0, 24),
                            )))
                            .child(row().child("下边距").child(Self::step(
                                cx,
                                "bottom",
                                s.bottom.to_string(),
                                |s, d| s.bottom = (s.bottom + d).clamp(0, 24),
                            ))),
                    )
                    .child(div().h(px(1.)).bg(rgb(0xe9edf1)))
                    .child(
                        row()
                            .child("停靠位置")
                            .child(btn("start", "靠近开始", offset >= 0).on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.config.offset = 0;
                                    this.apply(cx)
                                },
                            )))
                            .child(btn("tray", "靠近托盘", offset < 0).on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.config.offset = -1;
                                    this.apply(cx)
                                },
                            )))
                            .child(div().flex_1())
                            .when(offset >= 0, |r| {
                                r.child("偏移").child(Self::step(
                                    cx,
                                    "offset",
                                    offset.to_string(),
                                    |s, d| s.offset = (s.offset + d * 5).clamp(0, 100),
                                ))
                            }),
                    )
                    .child(
                        row()
                            .child(btn("auto", "紧凑排列", false).on_click(cx.listener(
                                |this, _, _, cx| {
                                    for c in &mut this.config.columns {
                                        c.width = 0;
                                    }
                                    this.config.gap = 0;
                                    this.apply(cx)
                                },
                            )))
                            .child(div().flex_1()),
                    ),
                _ => div()
                    .flex()
                    .flex_col()
                    .child(
                        row()
                            .justify_between()
                            .h(px(26.))
                            .child(
                                row()
                                    .w(px(132.))
                                    .gap_3()
                                    .child(muted("排序"))
                                    .child(muted("监控项")),
                            )
                            .child(muted("标签").w(px(158.)))
                            .child(
                                row()
                                    .w(px(102.))
                                    .justify_center()
                                    .gap(px(20.))
                                    .child(muted("深色").w(px(30.)).text_center())
                                    .child(muted("浅色").w(px(30.)).text_center()),
                            )
                            .child(div().w(px(72.))),
                    )
                    .children((0..s.columns.len()).map(|i| self.column(i, cx))),
            };
        let message = if !self.saved {
            "保存失败"
        } else if !self.error.is_empty() {
            &self.error
        } else if self.status.starts_with("已挂载") {
            ""
        } else {
            &self.status
        };
        let bg = if self.light { 0xeef3f5 } else { 0x122631 };
        div()
            .size_full()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x192c38))
            .font_family("Microsoft YaHei UI")
            .text_sm()
            .flex()
            .flex_col()
            .px_5()
            .child(
                row()
                    .h(px(62.))
                    .flex_none()
                    .child(img(self.logo.clone()).size(px(33.)))
                    .child(
                        div()
                            .font_family("Segoe UI")
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(19.))
                            .child("Y Taskbar"),
                    )
                    .child(div().flex_1())
                    .children(["监控", "外观"].into_iter().enumerate().map(|(i, label)| {
                        div()
                            .id(label)
                            .px_3()
                            .py_2()
                            .cursor_pointer()
                            .text_color(rgb(if i == self.page { 0x007d70 } else { 0x71808c }))
                            .border_b_2()
                            .border_color(rgb(if i == self.page { 0x079a85 } else { 0xffffff }))
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.scroll.set_offset(point(px(0.), px(0.)));
                                this.confirm_reset = false;
                                this.page = i;
                                this.expanded = None;
                                this.picker = None;
                                cx.notify()
                            }))
                    })),
            )
            .child(
                row()
                    .flex_none()
                    .h(px(58.))
                    .rounded_lg()
                    .bg(rgb(bg))
                    .px_3()
                    .child(
                        div()
                            .rounded_full()
                            .size(px(7.))
                            .bg(rgb(if message.is_empty() {
                                0x25d6ae
                            } else {
                                0xf8b45b
                            })),
                    )
                    .child(preview)
                    .when(!message.is_empty(), |r| r.child(muted(message.to_owned())))
                    .child(
                        div()
                            .id("theme")
                            .cursor_pointer()
                            .rounded_md()
                            .px_2()
                            .py_1()
                            .bg(rgb(if self.light { 0xffffff } else { 0x213b48 }))
                            .text_color(rgb(if self.light { 0x3e5362 } else { 0xc3d7df }))
                            .text_xs()
                            .child(if self.light {
                                "切换深色"
                            } else {
                                "切换浅色"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.light = !this.light;
                                cx.notify()
                            })),
                    ),
            )
            .child(
                controls
                    .id("controls")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .pt_3(),
            )
            .child(if self.confirm_reset {
                row()
                    .h(px(54.))
                    .flex_none()
                    .text_sm()
                    .child("恢复全部默认设置并关闭开机自启？")
                    .child(div().flex_1())
                    .child(
                        btn("cancel", "取消", false).on_click(cx.listener(|this, _, _, cx| {
                            this.confirm_reset = false;
                            cx.notify()
                        })),
                    )
                    .child(
                        div()
                            .id("confirm")
                            .cursor_pointer()
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .child("确认恢复")
                            .bg(rgb(0xb83a39))
                            .text_color(rgb(0xffffff))
                            .hover(|s| s.bg(rgb(0xa62f31)))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.reset_all(window, cx)),
                            ),
                    )
            } else {
                row()
                    .flex_none()
                    .h(px(54.))
                    .text_xs()
                    .text_color(rgb(0x536777))
                    .child(switch("startup", self.startup).on_click(cx.listener(
                        |this, _, _, cx| {
                            match system::toggle_startup() {
                                Ok(on) => {
                                    this.startup = on;
                                    this.error.clear()
                                }
                                Err(_) => this.error = "启动项修改失败".into(),
                            }
                            cx.notify()
                        },
                    )))
                    .child("开机自启")
                    .child(div().flex_1())
                    .child(
                        btn("reset-all", "全部恢复默认", false)
                            .bg(rgb(0xffffff))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_reset = true;
                                cx.notify()
                            })),
                    )
                    .child(
                        btn(
                            "admin",
                            if self.admin {
                                "管理员模式"
                            } else {
                                "以管理员身份重启"
                            },
                            self.admin,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.admin {
                                return;
                            }
                            let handle = owner();
                            cx.spawn(async move |view, cx| {
                                let ok = cx
                                    .background_executor()
                                    .spawn(async move { system::elevate(handle) })
                                    .await;
                                if let Some(view) = view.upgrade() {
                                    view.update(cx, |this, cx| {
                                        if ok {
                                            cx.quit()
                                        } else {
                                            this.error = "未提升权限".into();
                                            cx.notify()
                                        }
                                    });
                                }
                            })
                            .detach();
                        })),
                    )
            })
    }
}
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--taskbar-host") {
        overlay::host();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--elevated") {
        system::wait_for_host();
    }
    system::migrate_startup();
    let silent = std::env::args().any(|v| v == "--silent");
    if std::env::args().nth(1).as_deref() != Some("--elevated") && tray::activate_existing(silent) {
        return;
    }
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        const WIDTH: i32 = 640;
        const HEIGHT: i32 = 480;
        let size = size(px(WIDTH as f32), px(HEIGHT as f32));
        let options = WindowOptions {
            show: !silent,
            focus: !silent,
            titlebar: Some(TitlebarOptions {
                title: Some("Y Taskbar".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
            window_min_size: Some(gpui_kit::size(px(640.), px(448.))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| {
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(250))
                            .await;
                        let Some(view) = this.upgrade() else { break };
                        view.update(cx, |view: &mut Dashboard, cx| {
                            if view.tray.as_ref().is_some_and(|tray| !tray.visible()) {
                                return;
                            }
                            let (status, items) = {
                                let c = view.control.lock().unwrap();
                                (c.status.clone(), c.items.clone())
                            };
                            if status != view.status || items != view.items {
                                view.items = items;
                                view.status = status;
                                cx.notify();
                            }
                        });
                    }
                })
                .detach();
                let (config, saved) = Settings::initialize();
                let control = overlay::start();
                control.lock().unwrap().set(&config);
                Dashboard {
                    labels: Dashboard::labels(&config, window, cx),
                    config,
                    saved,
                    confirm_reset: false,
                    page: 0,
                    expanded: None,
                    picker: None,
                    scroll: ScrollHandle::new(),
                    smile: std::sync::Arc::new(Image::from_bytes(
                        ImageFormat::Png,
                        include_bytes!("../img/smile.png").to_vec(),
                    )),
                    logo: std::sync::Arc::new(Image::from_bytes(
                        ImageFormat::Png,
                        include_bytes!("../img/icon-64.png").to_vec(),
                    )),
                    tray: tray::Tray::attach(window, WIDTH, HEIGHT),
                    startup: system::startup(),
                    admin: system::admin(),
                    error: String::new(),
                    control,
                    status: taskbar::Taskbar::detect()
                        .map(|b| format!("{} × {} · {}%", b.width, b.height, b.scale_percent()))
                        .unwrap_or_default(),

                    items: Vec::new(),
                    light: false,
                }
            })
        })
        .detach_and_log_err(cx);
    });
}
