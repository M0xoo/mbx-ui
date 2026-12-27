//! The four screens and the sheets over them.

use rune::{Color, Cx, El, ScrollSpec, col, el, row, text};

use crate::data::{Build, Live, Machine, Past, Setting, WINDOW_MS, now_ms};
use crate::ui::*;
use crate::{Sheet, State, Tab};

const PAD: f32 = 28.0;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = Paint::new(s.dark.unwrap_or(cx.env().system_dark));
    let (w, h) = cx.window_size();
    let mut tabs = row().h(48.0).w_full().center().gap(4.0).window_drag();
    for (tab, name) in [(Tab::Now, "Now"), (Tab::History, "History"), (Tab::Storage, "Storage"), (Tab::Settings, "Settings")] {
        let on = s.tab == tab;
        tabs = tabs.child(
            el().key(name)
                .role("tab")
                .label(name)
                .focusable(true)
                .h(28.0)
                .px(14.0)
                .center()
                .radius(7.0)
                .fill(if on { p.sel } else { Color::TRANSPARENT })
                .hover(p.sel)
                .on_press(move |s: &mut State| s.open(tab))
                .child(label(name, if on { STRONG } else { BODY }, if on { p.ink } else { p.dim }).a11y_hidden()),
        );
    }
    let screen = match s.tab {
        Tab::Now => now(s, p, w),
        Tab::History => history(s, p, w),
        Tab::Storage => storage(s, p, w),
        Tab::Settings => settings(s, p, w),
    };
    let mut root = col().w_full().h_full().fill(p.bg).child(tabs);
    if let Some(e) = &s.error {
        root = root.child(
            row().px(PAD).pb(8.0).child(text(e.clone()).key("error").w(w - 2.0 * PAD).wrap().max_lines(4).font(BODY).color(p.bad)),
        );
    }
    root = root.child(screen.key("screen").grow(1.0).min_h(0.0).w_full());
    if let Some(open) = &s.sheet {
        root = root.child(sheet(s, open, p, h));
    }
    root
}

fn head(p: Paint, title: String, sub: String, right: Option<El>) -> El {
    let words = col().gap(4.0).child(label(title, H1, p.ink)).child(label(sub, BODY, p.dim));
    let mut out = row().w_full().px(PAD).pt(14.0).pb(20.0).justify_between().center_y().child(words);
    if let Some(right) = right {
        out = out.child(right);
    }
    out
}

fn empty(p: Paint, title: &str, sub: &str) -> El {
    col().w_full().h_full().center().gap(6.0).child(label(title, H3, p.ink)).child(label(sub, BODY, p.dim))
}

fn two_lines(width: f32, top: El, bottom: El) -> El {
    col().w(width).gap(2.0).child(top.max_w(width)).child(bottom.max_w(width))
}

fn list(rows: El) -> El {
    rows.key("list").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default())
}

fn cores() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
}

fn slots(s: &State, p: Paint) -> El {
    let set = s.setting("scheduler.cpus").and_then(|c| c.value.as_ref()?.parse().ok());
    stepper(p, "Compile slots", set.unwrap_or(cores()), cores(), |s, n| s.save("scheduler.cpus".into(), Some(n.to_string())))
}

/// After the slots change, says which running builds still use the old number.
fn older_slots(s: &State, live: &Live) -> Option<String> {
    let set: u32 = s.setting("scheduler.cpus")?.value.as_ref()?.parse().ok()?;
    let old: Vec<u32> = live.builds.iter().filter_map(|b| b.slots).filter(|n| *n != set).collect();
    let was = old.first()?;
    let who = match old.len() {
        1 => "1 build started earlier and keeps its".to_string(),
        n => format!("{n} builds started earlier and keep their"),
    };
    let was = if old.iter().all(|n| n == was) { format!("{was} slots") } else { "old slots".into() };
    Some(format!("{who} {was}. New builds get {set}."))
}

const WHO: f32 = 210.0;
const WAIT: f32 = 100.0;
const DOING: f32 = 180.0;

fn now(s: &State, p: Paint, w: f32) -> El {
    let Some(live) = &s.live else { return empty(p, "Reading mbx's cache", "") };
    let machine = live.machine.as_ref().map_or_else(col, |m| machine(s, m, p, w));
    if live.builds.is_empty() {
        let none = empty(p, "Nothing is building", "Builds appear here as soon as they start.");
        return col().child(el().h(14.0)).child(machine).child(none.grow(1.0));
    }
    let sub = older_slots(s, live).unwrap_or_else(|| match live.wait_ms {
        Some(ms) if ms >= 1000 => format!("In the last minute, a compile waited {} for a free slot.", dur(ms)),
        _ => format!("{} builds running.", live.builds.len()),
    });
    let right = row().gap(12.0).center_y().child(label("Compile slots", BODY, p.dim)).child(slots(s, p));
    let track = w - 2.0 * PAD - 3.0 * 24.0 - WHO - WAIT - DOING;
    let mut axis = row().w(track).justify_between();
    for t in ["3 min ago", "2 min", "1 min", "now"] {
        axis = axis.child(label(t, SMALL, p.dim));
    }
    let header = row()
        .h(26.0)
        .px(PAD)
        .gap(24.0)
        .center_y()
        .child(el().w(WHO).child(label("Build", SMALL, p.dim)))
        .child(axis)
        .child(el().w(WAIT).child(label("Waiting", SMALL, p.dim)))
        .child(label("Compiling or next", SMALL, p.dim));
    let picked = live.builds.iter().find(|b| Some(&b.id) == s.build.as_ref()).unwrap_or(&live.builds[0]);
    let mut rows = col();
    for b in &live.builds {
        rows = rows.child(lane(b, p, track, live.at_ms, b.id == picked.id));
    }
    col()
        .child(head(p, format!("{} compiling, {} waiting", live.compiling, live.waiting), sub, Some(right)))
        .child(machine)
        .child(header)
        .child(list(rows))
        .child(outcomes(picked, p, w))
}

/// CPU, memory and disk side by side. The orange part of each bar is what mbx takes.
fn machine(s: &State, m: &Machine, p: Paint, w: f32) -> El {
    let gap = 40.0;
    let width = (w - 2.0 * PAD - 2.0 * gap) / 3.0;
    let meter = |name: &str, value: String, ours: String, mine: f64, used: f64, total: f64| {
        let share = |v: f64| (v / total.max(1e-9)).clamp(0.0, 1.0) as f32 * width;
        let bar = el()
            .size(width, 6.0)
            .radius(3.0)
            .fill(p.line)
            .child(el().key("used").absolute(0.0, 0.0).size(share(used), 6.0).radius(3.0).fill(p.bar))
            .child(el().key("ours").absolute(0.0, 0.0).size(share(mine), 6.0).radius(3.0).fill(p.hot));
        let top = row().w(width).justify_between().center_y();
        col()
            .key(name.to_string())
            .w(width)
            .gap(7.0)
            .child(top.child(label(name, SMALL, p.dim)).child(label(value, STRONG, p.ink)))
            .child(bar)
            .child(legend(p, &[(ours, p.hot)]))
    };
    let stored = s.storage.as_ref().map(|d| d.total());
    let mut disk = stored.map_or("Measuring mbx's folders".into(), |b| format!("{} by mbx", size(b)));
    if m.written_per_s >= 1 << 20 {
        disk += &format!(", writing {} MiB/s", m.written_per_s >> 20);
    }
    row()
        .px(PAD)
        .pb(22.0)
        .gap(gap)
        .child(meter(
            "CPU",
            format!("{:.0}%", m.cpu * 100.0),
            format!("{:.0}% by builds", m.cpu_builds * 100.0),
            m.cpu_builds as f64,
            m.cpu as f64,
            1.0,
        ))
        .child(meter(
            "Memory",
            format!("{} of {}", size(m.memory), size(m.memory_total)),
            format!("{} by builds", size(m.memory_builds)),
            m.memory_builds as f64,
            m.memory as f64,
            m.memory_total as f64,
        ))
        .child(meter(
            "Disk",
            format!("{} free of {}", size(m.disk_free), size(m.disk_total)),
            disk,
            stored.unwrap_or(0) as f64,
            m.disk_total.saturating_sub(m.disk_free) as f64,
            m.disk_total as f64,
        ))
}

fn lane(b: &Build, p: Paint, track: f32, now: u64, on: bool) -> El {
    let x = |ms: u64| (1.0 - now.saturating_sub(ms).min(WINDOW_MS) as f32 / WINDOW_MS as f32) * track;
    let mut line = el().w(track).h(26.0).child(el().absolute(0.0, 12.5).size(track, 1.0).fill(p.line));
    for (i, (start, len)) in b.bars.iter().enumerate() {
        let left = x(*start);
        line = line.child(
            el().key(format!("bar-{i}")).absolute(left, 4.0).size((x(start + len) - left - 1.0).max(2.0), 18.0).radius(3.0).fill(p.bar),
        );
    }
    for (i, (_, start)) in b.running.iter().enumerate() {
        let left = x(*start).min(track - 5.0);
        line = line.child(el().key(format!("on-{i}")).absolute(left, 4.0).size(track - left, 18.0).radius(3.0).fill(p.hot));
    }
    line = line.child(el().absolute(track - 2.0, 0.0).size(2.0, 26.0).fill(p.hot));

    let waiting = if b.waiting == 0 {
        el().w(WAIT).child(label("None", BODY, p.dim))
    } else {
        two_lines(WAIT, label(b.waiting.to_string(), NUMBER, p.ink), label(format!("up to {}", dur(b.oldest_ms)), SMALL, p.dim))
    };
    let doing = match b.running.first() {
        Some((name, start)) => {
            let more = if b.running.len() > 1 { format!(", {} more", b.running.len() - 1) } else { String::new() };
            two_lines(
                DOING,
                label(name.clone(), STRONG, p.ink),
                label(format!("compiling for {}{more}", dur(now.saturating_sub(*start))), SMALL, p.dim),
            )
        }
        None if b.waiting > 0 => two_lines(DOING, label(b.next.clone(), STRONG, p.dim), label("next", SMALL, p.dim)),
        None => el().w(DOING).child(label("Cargo is working", BODY, p.dim)),
    };
    let id = b.id.clone();
    row()
        .key(b.id.clone())
        .role("button")
        .label(format!("{}, {}, {} waiting", b.project, b.command, b.waiting))
        .focusable(true)
        .h(56.0)
        .w_full()
        .px(PAD)
        .gap(24.0)
        .center_y()
        .fill(if on { p.sel } else { p.bg })
        .on_press(move |s: &mut State| s.build = Some(id.clone()))
        .child(two_lines(WHO, label(b.project.clone(), STRONG, p.ink), label(b.command.clone(), SMALL, p.dim)))
        .child(line)
        .child(waiting)
        .child(doing)
}

fn detail(p: Paint, inner: El) -> El {
    col().w_full().child(el().w_full().h(1.0).fill(p.line)).child(inner.px(PAD).py(18.0))
}

fn outcomes(b: &Build, p: Paint, w: f32) -> El {
    let c = &b.counts;
    let all = [
        (c.hit, "from cache", p.hit),
        (c.miss, "compiled", p.hot),
        (c.unconsulted, "not looked up", p.grey),
        (c.bypass, "can't be cached", p.blue),
    ];
    let ran = dur(now_ms().saturating_sub(b.started_ms));
    let words = row()
        .gap(10.0)
        .center_y()
        .child(label(b.project.clone(), H3, p.ink))
        .child(label(format!("{} compiles in {ran}", c.total()), BODY, p.dim));
    let mut inner = col().gap(12.0).child(words);
    if c.total() > 0 {
        inner = inner
            .child(parts(w - 2.0 * PAD, 10.0, &all.map(|a| (a.0 as f64, a.2))))
            .child(legend(p, &all.map(|a| (format!("{} {}", a.0, a.1), a.2))));
    }
    detail(p, inner)
}

fn history(s: &State, p: Paint, w: f32) -> El {
    let Some(all) = &s.history else { return empty(p, "Reading past builds", "") };
    if all.is_empty() {
        return empty(p, "No builds recorded yet", "mbx records them while the History setting is on.");
    }
    let query = s.filter.text.to_lowercase();
    let shown: Vec<&Past> =
        all.iter().filter(|b| format!("{} {}", b.project, b.command).to_lowercase().contains(&query)).collect();
    let sum = |f: fn(&Past) -> u64| shown.iter().map(|b| f(b)).sum::<u64>();
    let (wait, compile, saved) = (sum(|b| b.wait_ms), sum(|b| b.compile_ms), sum(|b| b.saved_ms));
    let share = (100 * wait).checked_div(wait + compile).unwrap_or(0);
    let filter = field(p, "filter", "Filter by project or command", &s.filter, 240.0, |s| &mut s.filter, |_, _| {});
    let bar = w - 2.0 * PAD - 4.0 * 22.0 - 92.0 - 270.0 - 100.0 - 80.0;
    let cell = |w: f32, t: String, c: Color| el().w(w).child(label(t, BODY, c));
    let header = row()
        .h(26.0)
        .px(PAD)
        .gap(22.0)
        .center_y()
        .child(el().w(92.0).child(label("Started", SMALL, p.dim)))
        .child(el().w(270.0).child(label("Build", SMALL, p.dim)))
        .child(el().w(100.0).child(label("Took", SMALL, p.dim)))
        .child(el().w(bar).child(legend(p, &[("Waiting".into(), p.wait), ("Compiling".into(), p.hot)])))
        .child(label("From cache", SMALL, p.dim));
    let picked = shown.iter().find(|b| Some(&b.id) == s.past.as_ref()).or(shown.first()).copied();
    let now = now_ms();
    let mut rows = col();
    for b in &shown {
        let id = b.id.clone();
        let split = if b.finished {
            parts(bar, 10.0, &[(b.wait_ms as f64, p.wait), (b.compile_ms as f64, p.hot)])
        } else {
            el().w(bar).child(label("Stopped early", SMALL, p.dim))
        };
        let cached = if b.finished { format!("{} of {}", b.counts.hit, b.counts.total()) } else { String::new() };
        rows = rows.child(
            row()
                .key(b.id.clone())
                .role("button")
                .label(format!("{}, {}", b.project, b.command))
                .focusable(true)
                .h(52.0)
                .w_full()
                .px(PAD)
                .gap(22.0)
                .center_y()
                .fill(if picked.is_some_and(|x| x.id == b.id) { p.sel } else { p.bg })
                .on_press(move |s: &mut State| s.past = Some(id.clone()))
                .child(cell(92.0, clock(b.started_ms, now), p.dim))
                .child(two_lines(270.0, label(b.project.clone(), STRONG, p.ink), label(b.command.clone(), SMALL, p.dim)))
                .child(cell(100.0, dur(b.took_ms), p.ink))
                .child(split)
                .child(cell(80.0, cached, p.ink)),
        );
    }
    let sub = format!("Compiles spent {share}% of their time waiting for a slot. The cache saved {} of compiling.", dur(saved));
    let count = if shown.len() == 1 { "1 build".into() } else { format!("{} builds", shown.len()) };
    let mut out = col().child(head(p, count, sub, Some(filter))).child(header).child(list(rows));
    if let Some(b) = picked.filter(|b| b.finished) {
        out = out.child(past_detail(b, p));
    }
    out
}

fn past_detail(b: &Past, p: Paint) -> El {
    let fact = |top: String, bottom: String| col().gap(2.0).child(label(top, H3, p.ink)).child(label(bottom, SMALL, p.dim));
    let mut facts = row().gap(36.0).child(fact(dur(b.saved_ms), "of compiling saved by the cache".into()));
    if let Some((name, ms)) = &b.slowest {
        facts = facts.child(fact(format!("{}, {}", short(name), dur(*ms)), "slowest compile".into()));
    }
    if let Some((why, _)) = b.bypasses.first() {
        facts = facts.child(fact(format!("{} can't be cached", b.counts.bypass), format!("mostly: {why}")));
    }
    let mut line = row().w_full().justify_between().center_y().child(facts);
    if b.counts.miss > 0 {
        let past = b.clone();
        line = line.child(button(p, "explain", "Why did it compile?", false, move |s| s.explain(&past)));
    }
    detail(p, line)
}

fn short(name: &str) -> String {
    crate::data::short_name(name)
}

fn storage(s: &State, p: Paint, w: f32) -> El {
    let Some(d) = &s.storage else {
        return if s.error.is_some() { col() } else { empty(p, "Measuring", "mbx is adding up its folders.") };
    };
    let total = d.total();
    let over = d.limit.is_some_and(|l| total > l);
    let title = match d.limit {
        Some(l) if over => format!("Over your {} limit", size(l)),
        Some(l) => format!("{} of {}", size(total), size(l)),
        None => size(total),
    };
    let doomed = d.cache > 0 && d.cache_after == 0;
    let freed: u64 = d.removes.iter().sum();
    let next: String = match (doomed, freed) {
        (true, _) => "The next cleanup would empty the shared cache.".into(),
        (_, 0) => "Nothing to clean up.".into(),
        _ => format!("The next cleanup would free {}.", size(freed)),
    };
    let sub = if over { format!("{} used. {next}", size(total)) } else { next };
    let right = if s.busy {
        label("Cleaning up…", BODY, p.dim)
    } else {
        button(p, "cleanup", "Preview cleanup…", true, |s| s.sheet = Some(Sheet::Cleanup))
    };
    let width = w - 2.0 * PAD;
    let kinds = [
        (d.targets, "Build folders", p.grey),
        (d.incremental, "Incremental state", p.blue),
        (d.cache, "Shared cache", p.hit),
        (d.generated, "Generated sources", p.edge),
    ];
    let scale = total.max(d.limit.unwrap_or(0)).max(1) as f32;
    let mut bar = el().w(width).h(38.0).child(
        el().absolute(0.0, 6.0).child(parts(width * total as f32 / scale, 26.0, &kinds.map(|k| (k.0 as f64, k.2)))),
    );
    if let Some(l) = d.limit {
        bar = bar.child(el().key("limit").absolute((width * l as f32 / scale).min(width - 2.0), 0.0).size(2.0, 38.0).fill(p.ink));
    }
    let mut body = col()
        .px(PAD)
        .child(bar)
        .child(el().h(10.0))
        .child(legend(p, &kinds.map(|k| (format!("{} {}", k.1, size(k.0)), k.2))));
    if doomed && d.limit.is_some_and(|l| d.targets + d.incremental > l) {
        let words = col()
            .gap(2.0)
            .child(label("There's no room left for the shared cache", STRONG, p.ink))
            .child(label("Build folders and incremental state fill the limit by themselves, so cleanup empties the cache.", BODY, p.dim));
        body = body.child(el().h(20.0)).child(
            row().w(width).radius(10.0).fill(p.sel).px(16.0).py(14.0).justify_between().center_y().child(words).child(button(
                p,
                "limit-change",
                "Change limit",
                false,
                |s| {
                    s.open(Tab::Settings);
                    s.edit("gc.max_total_size");
                },
            )),
        );
    }
    body = body.child(el().h(24.0)).child(label("Build folders", H3, p.ink)).child(el().h(6.0));
    let most = d.folders.first().map_or(1, |f| f.2) as f32;
    let meter = width - 230.0 - 80.0 - 74.0 - 3.0 * 20.0;
    for (project, root, bytes) in &d.folders {
        let clean = Sheet::Clean { project: project.clone(), root: root.clone(), bytes: *bytes };
        body = body.child(
            row()
                .key(root.clone())
                .h(42.0)
                .gap(20.0)
                .center_y()
                .child(el().w(230.0).child(label(project.clone(), STRONG, p.ink).max_w(230.0)))
                .child(el().w(meter).child(el().size((meter * *bytes as f32 / most).max(3.0), 8.0).radius(3.0).fill(p.bar)))
                .child(row().w(80.0).justify_end().child(label(size(*bytes), BODY, p.ink)))
                .child(button(p, "clean", "Clean…", false, move |s| {
                    if !s.busy {
                        s.sheet = Some(clean.clone());
                    }
                })),
        );
    }
    col().child(head(p, title, sub, Some(right))).child(list(body.pb(24.0)))
}

const GROUPS: [(&str, &[(&str, &str)]); 4] = [
    (
        "Speed",
        &[
            ("scheduler.cpus", "Compile slots"),
            ("scheduler.memory", "Memory for compiles"),
            ("scheduler.tests", "Tests use slots too"),
            ("scheduler.suspend", "Pause compiles when memory is short"),
        ],
    ),
    ("Cache", &[("learned_incremental", "Learn incremental state"), ("cc", "Cache C and C++")]),
    (
        "Storage",
        &[
            ("gc.max_total_size", "Total limit"),
            ("gc.auto", "Clean up automatically"),
            ("target.max_age", "Delete unused build folders after"),
        ],
    ),
    (
        "History",
        &[("events", "Record builds"), ("gc.events_max_age", "Keep for"), ("gc.events_max_sessions", "Builds to keep")],
    ),
];

/// Tables, which `mbx settings set` can't write, and a secret this window shouldn't show.
const FILE_ONLY: [&str; 2] = ["linker.profiles", "remote.token"];

fn settings(s: &State, p: Paint, w: f32) -> El {
    if s.settings.is_empty() {
        return if s.error.is_some() { col() } else { empty(p, "Reading settings", "") };
    }
    let search = field(p, "search", "Search all settings", &s.search, 240.0, |s| &mut s.search, |_, _| {});
    let gap = 56.0;
    let half = (w - 2.0 * PAD - gap) / 2.0;
    let query = s.search.text.trim().to_lowercase();
    let name_of = |key: &str| GROUPS.iter().flat_map(|g| g.1).find(|k| k.0 == key).map(|k| k.1);
    let mut left = col().w(half);
    let mut right = col().w(half);
    if query.is_empty() {
        for (i, (group, keys)) in GROUPS.iter().enumerate() {
            let mut out = col().pb(18.0).child(label(*group, H3, p.ink));
            for (key, name) in *keys {
                if let Some(x) = s.setting(key) {
                    out = out.child(setting(s, x, Some(name), p, half));
                }
            }
            if i < 2 { left = left.child(out) } else { right = right.child(out) }
        }
    } else {
        let found: Vec<_> = s
            .settings
            .iter()
            .map(|x| (x, name_of(&x.key)))
            .filter(|(x, name)| x.key.contains(&query) || name.is_some_and(|n| n.to_lowercase().contains(&query)))
            .collect();
        if found.is_empty() {
            left = left.child(label("No setting matches.", BODY, p.dim));
        }
        for (i, (x, name)) in found.into_iter().enumerate() {
            let item = setting(s, x, name, p, half);
            if i % 2 == 0 { left = left.child(item) } else { right = right.child(item) }
        }
    }
    let body = row().px(PAD).gap(gap).items_start().child(left).child(right);
    col().child(head(p, "Settings".into(), "Saved to mbx's own config file.".into(), Some(search))).child(list(col().child(body)))
}

fn setting(s: &State, x: &Setting, name: Option<&str>, p: Paint, width: f32) -> El {
    let title = name.unwrap_or(&x.key).to_string();
    let key = x.key.clone();
    let control = match x.value.as_deref() {
        _ if x.key == "scheduler.cpus" => slots(s, p),
        _ if FILE_ONLY.contains(&x.key.as_str()) => label("Set in the config file", SMALL, p.dim),
        Some(v @ ("true" | "false")) => {
            let on = v == "true";
            switch(p, &title, on, move |s| s.save(key.clone(), Some((!on).to_string())))
        }
        value => {
            let shown = match value {
                Some(v) => v.to_string(),
                None if x.default.is_empty() => "Not set".into(),
                None => "Automatic".into(),
            };
            el().key("value")
                .role("button")
                .label(format!("{title}: {shown}"))
                .focusable(true)
                .h(28.0)
                .px(12.0)
                .max_w(width * 0.45)
                .center()
                .radius(7.0)
                .border(1.0, p.edge)
                .hover(p.sel)
                .on_press(move |s: &mut State| s.edit(&key))
                .child(label(shown, BODY, p.ink).a11y_hidden())
        }
    };
    let mut words = col().gap(3.0).child(label(title.clone(), STRONG, p.ink));
    if name.is_some() {
        words = words.child(label(x.key.clone(), MONO, p.dim));
    }
    let line = row().w(width).h(56.0).justify_between().center_y().child(words).child(control);
    let mut out = col().key(x.key.clone()).w(width).child(line);
    if s.editing.as_ref() == Some(&x.key) {
        out = out.child(editor(s, x, &title, p, width));
    }
    out.child(el().w(width).h(1.0).fill(p.line))
}

fn submit(s: &mut State) {
    if let Some(key) = s.editing.clone() {
        let value = s.draft.text.trim().to_string();
        s.save(key, Some(value));
    }
}

fn editor(s: &State, x: &Setting, title: &str, p: Paint, width: f32) -> El {
    let key = x.key.clone();
    let line = row()
        .gap(8.0)
        .center_y()
        .child(field(p, "draft", title, &s.draft, width - 240.0, |s| &mut s.draft, |s, _| submit(s)))
        .child(button(p, "save", "Save", true, submit))
        .child(button(p, "default", "Default", false, move |s| s.save(key.clone(), None)))
        .child(button(p, "cancel", "Cancel", false, |s| s.editing = None));
    let mut out = col().key("editor").gap(8.0).pb(14.0).child(line);
    if !x.default.is_empty() {
        out = out.child(text(format!("Default: {}", x.default)).w(width).wrap().font(SMALL).color(p.dim));
    }
    if let Some(e) = &s.draft_error {
        out = out.child(text(e.clone()).key("draft-error").w(width).wrap().font(SMALL).color(p.bad));
    }
    out
}

fn sheet(s: &State, open: &Sheet, p: Paint, h: f32) -> El {
    let wide = matches!(open, Sheet::Explain { .. });
    let width = if wide { 760.0 } else { 440.0 };
    let inner = width - 48.0;
    let mut body = col().gap(10.0);
    let mut buttons = row().gap(8.0).w(inner).justify_end().pt(8.0);
    let close = |name: &str| button(p, "close", name, false, |s| s.sheet = None);
    let title = match open {
        Sheet::Cleanup => {
            let d = s.storage.clone().unwrap_or_default();
            for (name, gone, had) in [
                ("Build folders", d.removes[0], d.targets),
                ("Incremental state", d.removes[1], d.incremental),
                ("Shared cache", d.removes[2], d.cache),
                ("Generated sources", d.removes[3], d.generated),
            ] {
                let left = size(had.saturating_sub(gone));
                body = body.child(
                    row()
                        .w(inner)
                        .justify_between()
                        .child(label(name, BODY, p.ink))
                        .child(label(format!("removes {}, keeps {left}", size(gone)), BODY, p.dim)),
                );
            }
            body = body.child(
                text("This is what mbx would remove right now. Anything a running build uses is kept.").w(inner).wrap().font(BODY).color(p.dim),
            );
            buttons = buttons.child(close("Cancel"));
            if d.removes.iter().sum::<u64>() > 0 {
                buttons = buttons.child(button(p, "confirm", "Clean up", true, |s| s.clean(vec!["gc".into()])));
            }
            "Clean up now?".to_string()
        }
        Sheet::Clean { project, root, bytes } => {
            let words = format!(
                "This deletes its build folder ({}) and its incremental state. The next build there takes longer. Anything a running build uses is kept.",
                size(*bytes)
            );
            let args = vec!["clean".to_string(), root.clone()];
            body = body.child(text(words).w(inner).wrap().font(BODY).color(p.dim)).child(text(root.clone()).w(inner).wrap().font(MONO).color(p.dim));
            buttons = buttons
                .child(close("Cancel"))
                .child(button(p, "confirm", "Delete build folder", true, move |s| s.clean(args.clone())));
            format!("Clean {project}?")
        }
        Sheet::Explain { title, text: out } => {
            let words = out.clone().unwrap_or_else(|| "Comparing with earlier builds…".into());
            body = body.child(
                el().key("explanation")
                    .w(inner)
                    .h((h - 240.0).max(200.0))
                    .scroll(ScrollSpec::default())
                    .child(text(words).w(inner).wrap().selectable(true).font(MONO).color(p.ink)),
            );
            buttons = buttons.child(close("Close"));
            title.clone()
        }
    };
    el().key("backdrop").absolute(0.0, 0.0).w_full().h_full().center().fill(Color::BLACK.alpha(0.4)).child(
        col()
            .key("sheet")
            .role("dialog")
            .label(title.clone())
            .modal(true, |s: &mut State| s.sheet = None)
            .w(width)
            .padding(24.0)
            .gap(14.0)
            .fill(p.bg)
            .radius(12.0)
            .border(1.0, p.line)
            .child(label(title, H3, p.ink).max_w(inner))
            .child(body)
            .child(buttons),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_from_before_a_slot_change_are_named() {
        let builds = [Some(2), Some(2), Some(8), None].map(|slots| Build { slots, ..Build::default() });
        let live = Live { builds: builds.to_vec(), ..Live::default() };
        let mut s = State::default();
        assert_eq!(older_slots(&s, &live), None);
        s.settings = vec![Setting { key: "scheduler.cpus".into(), value: Some("8".into()), default: String::new() }];
        assert_eq!(
            older_slots(&s, &live).as_deref(),
            Some("2 builds started earlier and keep their 2 slots. New builds get 8.")
        );
        s.settings[0].value = Some("2".into());
        assert_eq!(older_slots(&s, &live).as_deref(), Some("1 build started earlier and keeps its 8 slots. New builds get 2."));
    }
}
