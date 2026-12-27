//! Made-up builds for the README's screenshots: `--scene demo-now`, `demo-history`, `demo-storage`, `demo-settings`.

use crate::data::{Build, Counts, Live, Machine, Past, Storage, now_ms, parse_settings};
use crate::{State, Tab};

const GIB: u64 = 1 << 30;

fn counts(hit: u32, miss: u32, unconsulted: u32, bypass: u32) -> Counts {
    Counts { hit, miss, unconsulted, bypass }
}

pub fn now(s: &mut State) {
    let now = now_ms();
    let ago = |secs: f64| now - (secs * 1000.0) as u64;
    let build = |project: &str, command: &str, minutes: f64, counts: Counts, bars: &[(f64, f64)]| Build {
        id: format!("{project} {command}"),
        project: project.into(),
        command: command.into(),
        started_ms: ago(minutes * 60.0),
        counts,
        bars: bars.iter().map(|(start, len)| (ago(*start), (len * 1000.0) as u64)).collect(),
        ..Build::default()
    };
    let orchard = [(171.0, 4.0), (160.0, 9.0), (143.0, 2.0), (128.0, 14.0), (104.0, 3.0), (90.0, 6.0), (71.0, 11.0), (48.0, 2.0), (39.0, 8.0), (21.0, 5.0), (12.0, 4.0)];
    let lantern = [(152.0, 3.0), (131.0, 1.0), (112.0, 7.0), (83.0, 2.0), (66.0, 4.0), (44.0, 12.0), (18.0, 6.0)];
    let tidepool = [(95.0, 2.0), (88.0, 18.0), (57.0, 3.0), (33.0, 9.0), (15.0, 3.0)];
    let kestrel = [(29.0, 2.0), (24.0, 1.0), (14.0, 6.0)];
    s.live = Some(Live {
        at_ms: now,
        machine: Some(Machine {
            cpu: 0.71,
            cpu_builds: 0.48,
            memory: 15 * GIB,
            memory_builds: 5 * GIB,
            memory_total: 32 * GIB,
            disk_free: 412 * GIB,
            disk_total: 926 * GIB,
            written_per_s: 38 << 20,
        }),
        builds: vec![
            Build {
                running: vec![("orchard_server".into(), ago(6.2)), ("orchard_sync".into(), ago(1.4))],
                waiting: 5,
                oldest_ms: 9_000,
                ..build("orchard", "build --workspace", 4.2, counts(212, 38, 14, 5), &orchard)
            },
            Build {
                running: vec![("lantern_ui".into(), ago(3.1))],
                waiting: 3,
                oldest_ms: 6_400,
                ..build("lantern / desktop", "test --lib", 2.9, counts(96, 21, 8, 2), &lantern)
            },
            Build {
                waiting: 8,
                oldest_ms: 12_000,
                next: "tidepool_codec".into(),
                ..build("tidepool", "clippy --all-targets", 1.6, counts(140, 12, 3, 1), &tidepool)
            },
            Build {
                running: vec![("kestrel".into(), ago(4.8))],
                ..build("kestrel", "check", 0.6, counts(58, 4, 0, 0), &kestrel)
            },
        ],
        compiling: 4,
        waiting: 16,
        wait_ms: Some(7_200),
    });
    storage(s);
    settings(s);
    s.tab = Tab::Now;
}

pub fn history(s: &mut State) {
    let now = now_ms();
    let rows = [
        ("orchard", "build --workspace", 4, 96, counts(231, 18, 12, 4), 61, 142, 388),
        ("kestrel", "test", 11, 21, counts(60, 2, 1, 0), 4, 19, 74),
        ("lantern / desktop", "test --lib", 19, 74, counts(88, 31, 6, 2), 52, 97, 141),
        ("tidepool", "clippy --all-targets", 26, 43, counts(151, 5, 0, 1), 12, 38, 205),
        ("orchard", "test -p orchard-sync", 38, 35, counts(74, 9, 3, 0), 22, 41, 96),
        ("lantern", "build --release", 52, 214, counts(12, 186, 9, 6), 240, 611, 18),
        ("kestrel", "check", 67, 8, counts(61, 1, 0, 0), 1, 5, 70),
        ("tidepool", "bench", 81, 118, counts(40, 77, 4, 2), 63, 298, 52),
        ("orchard", "build --workspace", 95, 31, counts(262, 3, 0, 0), 5, 14, 421),
        ("lantern / desktop", "build", 110, 67, counts(97, 22, 5, 2), 31, 88, 160),
        ("kestrel", "test", 126, 24, counts(58, 4, 1, 0), 6, 22, 69),
    ];
    let past = rows.into_iter().map(|(project, command, minutes, took, counts, wait, compile, saved)| Past {
        id: format!("demo-{minutes}"),
        project: project.into(),
        command: command.into(),
        started_ms: now - minutes * 60_000,
        took_ms: took * 1000,
        finished: true,
        bypasses: if counts.bypass > 0 { vec![("build script".into(), counts.bypass.into())] } else { Vec::new() },
        counts,
        wait_ms: wait * 1000,
        compile_ms: compile * 1000,
        saved_ms: saved * 1000,
        slowest: Some((format!("{}_core", project.split(' ').next().unwrap_or(project)), compile * 210)),
    });
    s.history = Some(past.collect());
    s.tab = Tab::History;
}

pub fn storage(s: &mut State) {
    let folder = |project: &str, gib: f64| (project.to_string(), format!("/src/{project}"), (gib * GIB as f64) as u64);
    let folders = vec![
        folder("orchard", 14.2),
        folder("lantern / desktop", 9.8),
        folder("tidepool", 6.1),
        folder("lantern", 4.7),
        folder("kestrel", 1.9),
    ];
    s.storage = Some(Storage {
        targets: folders.iter().map(|f| f.2).sum(),
        incremental: 8 * GIB,
        cache: 21 * GIB,
        generated: GIB / 4,
        limit: Some(100 * GIB),
        cache_after: 21 * GIB,
        removes: [0, 2 * GIB, 0, 0],
        folders,
    });
    s.tab = Tab::Storage;
}

pub fn settings(s: &mut State) {
    s.settings = parse_settings(
        "scheduler.cpus = 6\nscheduler.memory is unset; default: 85% of physical memory\nscheduler.tests = true\nscheduler.suspend = false\n\
         learned_incremental = true\ncc = true\ngc.max_total_size = \"100GiB\"\ngc.auto = true\ntarget.max_age = \"30d\"\n\
         events = true\ngc.events_max_age = \"7d\"\ngc.events_max_sessions = \"256\"\n",
    );
    s.tab = Tab::Settings;
}
