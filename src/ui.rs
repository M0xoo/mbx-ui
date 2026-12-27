//! Colours, type and the few controls the screens share.

use rune::{Color, El, TextEdit, TextStyle, Tx, el, row, text, text_input};

use crate::State;

#[derive(Clone, Copy)]
pub struct Paint {
    pub bg: Color,
    pub ink: Color,
    pub dim: Color,
    pub line: Color,
    pub sel: Color,
    pub edge: Color,
    pub bar: Color,
    pub hot: Color,
    pub hit: Color,
    pub grey: Color,
    pub blue: Color,
    pub wait: Color,
    pub bad: Color,
}

impl Paint {
    pub fn new(dark: bool) -> Self {
        let c = |light: u32, night: u32| Color::srgb(if dark { night } else { light });
        Paint {
            bg: c(0xfbfcfa, 0x171a18),
            ink: c(0x1c211e, 0xe8ece9),
            dim: c(0x626b65, 0x929c95),
            line: c(0xe4e8e3, 0x272c29),
            sel: c(0xeff3ee, 0x1f2421),
            edge: c(0xc3ccc5, 0x46514a),
            bar: c(0x8fa096, 0x66756c),
            hot: c(0xd9680f, 0xf08a3c),
            hit: c(0x1f8a62, 0x3fae83),
            grey: c(0xa9b4ad, 0x5b665f),
            blue: c(0x5e6f9e, 0x8c9dcc),
            wait: c(0xcdd5cf, 0x3a433d),
            bad: c(0xb3261e, 0xf2867c),
        }
    }
}

pub const H1: TextStyle = TextStyle::new(26.0, 650.0);
pub const H3: TextStyle = TextStyle::new(15.0, 600.0);
pub const NUMBER: TextStyle = TextStyle::new(19.0, 600.0);
pub const STRONG: TextStyle = TextStyle::new(13.0, 550.0);
pub const BODY: TextStyle = TextStyle::new(13.0, 400.0);
pub const SMALL: TextStyle = TextStyle::new(12.0, 400.0);
pub const MONO: TextStyle = TextStyle::new(11.5, 400.0).mono();

pub fn label(s: impl Into<String>, font: TextStyle, color: Color) -> El {
    text(s.into()).font(font).color(color).max_lines(1)
}

pub fn button(p: Paint, key: &str, name: &str, primary: bool, on: impl Fn(&mut State) + 'static) -> El {
    let (fill, ink) = if primary { (p.ink, p.bg) } else { (p.bg, p.ink) };
    el().key(key.to_string())
        .role("button")
        .label(name)
        .focusable(true)
        .h(28.0)
        .px(12.0)
        .center()
        .radius(7.0)
        .fill(fill)
        .hover(if primary { p.ink.alpha(0.85) } else { p.sel })
        .border(1.0, if primary { p.ink } else { p.edge })
        .on_press(on)
        .child(label(name, BODY, ink).a11y_hidden())
}

pub fn switch(p: Paint, name: &str, on: bool, press: impl Fn(&mut State) + 'static) -> El {
    let knob = el().key("knob").size(18.0, 18.0).radius(9.0).fill(Color::WHITE).absolute(if on { 18.0 } else { 2.0 }, 2.0);
    el().key("switch")
        .role("switch")
        .label(name)
        .checked(on)
        .focusable(true)
        .size(38.0, 22.0)
        .radius(11.0)
        .fill(if on { p.hit } else { p.edge })
        .motion(rune::tok::motion::SNAPPY)
        .on_press(press)
        .child(knob)
}

pub fn stepper(p: Paint, name: &str, value: u32, max: u32, press: fn(&mut State, u32)) -> El {
    let step = |key: &str, sign: &str, to: u32| {
        let ok = (1..=max).contains(&to);
        el().key(key.to_string())
            .role("button")
            .label(format!("{name}: {to}"))
            .focusable(ok)
            .disabled(!ok)
            .size(30.0, 26.0)
            .center()
            .radius(6.0)
            .hover(p.sel)
            .on_press(move |s: &mut State| press(s, to))
            .child(label(sign, BODY, if ok { p.ink } else { p.edge }).a11y_hidden())
    };
    row()
        .key("stepper")
        .h(28.0)
        .center_y()
        .radius(7.0)
        .border(1.0, p.edge)
        .child(step("less", "−", value.saturating_sub(1)))
        .child(el().w(52.0).center().child(label(format!("{value} of {max}"), BODY, p.ink)))
        .child(step("more", "+", value + 1))
}

pub fn field(
    p: Paint,
    key: &'static str,
    name: &str,
    edit: &TextEdit,
    width: f32,
    get: fn(&mut State) -> &mut TextEdit,
    submit: fn(&mut State, &mut Tx),
) -> El {
    row().h(30.0).w(width).px(10.0).center_y().radius(7.0).border(1.0, p.edge).child(
        text_input(edit, BODY.lh(20.0))
            .key(key)
            .label(name)
            .single_line()
            .grow(1.0)
            .color(p.ink)
            .placeholder(name, p.dim)
            .on_edit(get)
            .on_submit(submit),
    )
}

/// Proportions side by side; parts of zero are left out.
pub fn parts(width: f32, height: f32, values: &[(f64, Color)]) -> El {
    let shown: Vec<_> = values.iter().filter(|v| v.0 > 0.0).collect();
    let total: f64 = shown.iter().map(|v| v.0).sum();
    let room = width - 2.0 * shown.len().saturating_sub(1) as f32;
    let mut bar = row().h(height).w(width).gap(2.0);
    for (i, (v, color)) in shown.into_iter().enumerate() {
        let w = (room * (v / total) as f32).max(3.0);
        bar = bar.child(el().key(format!("part-{i}")).size(w, height).shrink().radius(3.0).fill(*color));
    }
    bar
}

pub fn legend(p: Paint, items: &[(String, Color)]) -> El {
    let mut out = row().gap(16.0).center_y();
    for (name, color) in items {
        out = out.child(
            row().gap(6.0).center_y().child(el().size(8.0, 8.0).radius(2.0).fill(*color)).child(label(name.clone(), SMALL, p.dim)),
        );
    }
    out
}

pub fn dur(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        _ if ms == 0 => "0 s".into(),
        0..10 => format!("{:.1} s", ms as f64 / 1000.0),
        10..60 => format!("{s} s"),
        60..3600 => format!("{} min {} s", s / 60, s % 60),
        _ => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}

pub fn size(bytes: u64) -> String {
    const GIB: f64 = (1u64 << 30) as f64;
    match bytes as f64 / GIB {
        g if g >= 100.0 => format!("{g:.0} GiB"),
        g if g >= 1.0 => format!("{g:.1} GiB"),
        g if bytes >> 20 > 0 => format!("{:.0} MiB", g * 1024.0),
        _ if bytes == 0 => "0 B".into(),
        _ => format!("{} KiB", bytes.div_ceil(1024)),
    }
}

/// Seconds east of UTC, asked of the system once.
fn zone() -> i64 {
    static ZONE: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *ZONE.get_or_init(|| {
        let out = std::process::Command::new("/bin/date").arg("+%z").output();
        let z: i64 = out.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok()).unwrap_or(0);
        (z / 100 * 60 + z % 100) * 60
    })
}

/// `03:13` today, `26 Dec 03:13` before that.
pub fn clock(ms: u64, now: u64) -> String {
    let local = |ms: u64| ms as i64 / 1000 + zone();
    let (t, today) = (local(ms), local(now).div_euclid(86_400));
    let (day, s) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    let time = format!("{:02}:{:02}", s / 3600, s % 3600 / 60);
    if day == today {
        return time;
    }
    let (m, d) = month_day(day);
    let name = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][m];
    format!("{d} {name} {time}")
}

/// Zero-based month and day of the month, for days since 1970 (Hinnant's civil_from_days).
fn month_day(days: i64) -> (usize, i64) {
    let z = days + 719_468;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    (((mp + 2) % 12) as usize, doy - (153 * mp + 2) / 5 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(month_day(0), (0, 1));
        assert_eq!(month_day(20_814), (11, 27));
        assert_eq!(month_day(19_782), (1, 29));
    }

    #[test]
    fn words() {
        assert_eq!(dur(4600), "4.6 s");
        assert_eq!(dur(107_000), "1 min 47 s");
        assert_eq!(size(115 << 30), "115 GiB");
        assert_eq!(size(0), "0 B");
    }
}
