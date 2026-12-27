//! Reads what mbx records about itself, and runs its commands. Nothing here writes mbx's files:
//! settings go through `mbx settings`, cleanup through `mbx gc` and `mbx clean`.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::Value;
use sysinfo::{Disks, System};

pub const WINDOW_MS: u64 = 180_000;

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// A Finder launch has no shell PATH, so the usual install places are tried too.
fn mbx_bin() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain([
            home().join(".local/bin"),
            home().join(".cargo/bin"),
            home().join(".local/share/mise/shims"),
            "/opt/homebrew/bin".into(),
            "/usr/local/bin".into(),
        ])
        .map(|d| d.join("mbx"))
        .find(|p| p.is_file())
        .unwrap_or_else(|| "mbx".into())
}

pub fn mbx(args: &[&str]) -> Result<String, String> {
    let mut command = Command::new(mbx_bin());
    command.args(args).current_dir(home());
    #[cfg(test)]
    crate::tests::isolate(&mut command);
    let out = command.output()
        .map_err(|e| format!("Couldn't run mbx: {e}"))?;
    if out.status.success() {
        // `mbx explain` reports on stderr.
        let said = if out.stdout.is_empty() { &out.stderr } else { &out.stdout };
        Ok(String::from_utf8_lossy(said).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("mbx[error]: ").to_string())
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Counts {
    pub hit: u32,
    pub miss: u32,
    pub unconsulted: u32,
    pub bypass: u32,
}

impl Counts {
    pub fn total(&self) -> u32 {
        self.hit + self.miss + self.unconsulted + self.bypass
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Build {
    pub id: String,
    pub project: String,
    pub command: String,
    pub started_ms: u64,
    pub counts: Counts,
    /// Compiles in the last three minutes: start and length.
    pub bars: Vec<(u64, u64)>,
    /// Compiling now: name and start.
    pub running: Vec<(String, u64)>,
    pub waiting: usize,
    pub oldest_ms: u64,
    pub next: String,
    /// The slots it started with. A build keeps them when the setting changes.
    pub slots: Option<u32>,
}

/// The whole Mac, and the part of it the builds take. CPU is a share of all cores, from 0 to 1.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Machine {
    pub cpu: f32,
    pub cpu_builds: f32,
    pub memory: u64,
    pub memory_builds: u64,
    pub memory_total: u64,
    pub disk_free: u64,
    pub disk_total: u64,
    pub written_per_s: u64,
}

struct Meter {
    system: System,
    disks: Disks,
    read_at: Instant,
}

impl Meter {
    fn new() -> Option<Self> {
        let mut system = System::new().ok()?;
        system.refresh_cpu_usage();
        Some(Meter { system, disks: Disks::new_with_refreshed_list().ok()?, read_at: Instant::now() })
    }

    fn read(&mut self, builds: &Usage) -> Machine {
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        self.disks.refresh(false);
        let elapsed = self.read_at.elapsed().as_secs_f64().max(0.1);
        self.read_at = Instant::now();
        let root = self.disks.iter().find(|d| d.mount_point() == Path::new("/"));
        let written = self.disks.iter().map(|d| d.usage().written_bytes).max().unwrap_or(0);
        let cpu = (self.system.global_cpu_usage() / 100.0).clamp(0.0, 1.0);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
        let memory = self.system.used_memory();
        Machine {
            cpu,
            cpu_builds: (builds.cpu / 100.0 / cores).min(cpu),
            memory,
            memory_builds: builds.memory.min(memory),
            memory_total: self.system.total_memory(),
            disk_free: root.map_or(0, |d| d.available_space()),
            disk_total: root.map_or(0, |d| d.total_space()),
            written_per_s: (written as f64 / elapsed) as u64,
        }
    }
}

#[derive(Default)]
struct Usage {
    cpu: f32,
    memory: u64,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Live {
    pub machine: Option<Machine>,
    pub at_ms: u64,
    pub builds: Vec<Build>,
    pub compiling: usize,
    pub waiting: usize,
    /// How long the latest compiles waited, on average.
    pub wait_ms: Option<u64>,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Past {
    pub id: String,
    pub project: String,
    pub command: String,
    pub started_ms: u64,
    pub took_ms: u64,
    pub finished: bool,
    pub counts: Counts,
    pub wait_ms: u64,
    pub compile_ms: u64,
    pub saved_ms: u64,
    pub slowest: Option<(String, u64)>,
    pub bypasses: Vec<(String, u64)>,
}

#[derive(Deserialize)]
struct Started {
    ts_ms: u64,
    session: String,
    pid: u32,
    workspace_root: String,
    #[serde(default)]
    command: Vec<String>,
}

#[derive(Deserialize)]
struct Outcome {
    kind: String,
}

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    outcome: Option<Outcome>,
}

#[derive(Deserialize)]
struct Finished {
    ts_ms: u64,
    stats: Value,
}

#[derive(Deserialize)]
struct Lease {
    name: String,
    build_id: String,
    written: Written,
}

#[derive(Deserialize)]
struct Written {
    wall_ms: u64,
}

#[derive(Deserialize)]
struct Waiter {
    pid: u32,
    name: String,
    first_arrival_ms: u64,
    ticket: u64,
    global_capacity: u32,
    build: (String, u32),
}

#[derive(Deserialize, Clone)]
struct Observation {
    ts_ms: u64,
    build_id: String,
    #[serde(default)]
    run_ms: u64,
    #[serde(default)]
    admission_wait_ms: u64,
}

/// `445a0df5487d/wisp-native/calls [test]` and `cc:zstd_lazy.c` as a person would say them.
pub fn short_name(name: &str) -> String {
    let name = name.split(" [").next().unwrap_or(name);
    let name = name.strip_prefix("cc:").unwrap_or(name);
    name.rsplit('/').next().unwrap_or(name).to_string()
}

/// The checkout's folder, with the folder inside it when the workspace isn't at its root.
pub fn project_name(root: &str) -> String {
    let path = Path::new(root);
    let last = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let checkout = path.ancestors().skip(1).find(|p| p.join(".git").exists());
    match checkout {
        Some(c) if !path.join(".git").exists() => format!("{} / {}", last(c), last(path)),
        _ => last(path),
    }
}

struct Session {
    start: Started,
    project: String,
    path: PathBuf,
    offset: u64,
    counts: Counts,
    done: bool,
}

/// Follows the running builds. Each refresh reads only what was appended since the last one.
pub struct Watcher {
    root: PathBuf,
    meter: Option<Meter>,
    sessions: HashMap<PathBuf, Option<Session>>,
    /// mbx names a build differently in its scheduler and its sessions; the process tree links them.
    build_of: HashMap<String, String>,
    slots_of: HashMap<String, u32>,
    observations: Vec<Observation>,
    observed: u64,
}

fn read_from(path: &Path, offset: &mut u64) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len < *offset {
        *offset = 0;
    }
    f.seek(SeekFrom::Start(*offset)).ok()?;
    let mut buf = Vec::new();
    f.take(len - *offset).read_to_end(&mut buf).ok()?;
    let end = buf.iter().rposition(|b| *b == b'\n')? + 1;
    buf.truncate(end);
    *offset += end as u64;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn read_dir_json<T: for<'a> Deserialize<'a>>(dir: PathBuf) -> Vec<(String, T)> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .filter_map(|e| {
            let text = fs::read_to_string(e.path()).ok()?;
            Some((e.file_name().to_string_lossy().into_owned(), serde_json::from_str(&text).ok()?))
        })
        .collect()
}

struct Process {
    parent: u32,
    cpu: f32,
    memory: u64,
}

fn processes() -> HashMap<u32, Process> {
    let out = Command::new("/bin/ps").args(["-axo", "pid=,ppid=,pcpu=,rss="]).env("LC_ALL", "C").output();
    parse_processes(&out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default())
}

fn parse_processes(text: &str) -> HashMap<u32, Process> {
    text.lines()
        .filter_map(|l| {
            let mut n = l.split_whitespace();
            let (pid, parent) = (n.next()?.parse().ok()?, n.next()?.parse().ok()?);
            let (cpu, kib) = (n.next()?.parse().ok()?, n.next()?.parse::<u64>().ok()?);
            Some((pid, Process { parent, cpu, memory: kib * 1024 }))
        })
        .collect()
}

/// The closest of `wanted` at or above `pid` in the process tree.
fn owner(mut pid: u32, all: &HashMap<u32, Process>, wanted: &HashMap<u32, String>) -> Option<String> {
    for _ in 0..40 {
        if let Some(id) = wanted.get(&pid) {
            return Some(id.clone());
        }
        pid = all.get(&pid)?.parent;
    }
    None
}

pub fn sessions_dir(root: &Path) -> PathBuf {
    root.join("actions/sessions/v1")
}

pub fn cache_root() -> Result<PathBuf, String> {
    let store = mbx(&["cache", "dir"])?;
    Path::new(store.trim()).parent().map(Path::to_path_buf).ok_or_else(|| "mbx has no cache folder".into())
}

impl Watcher {
    pub fn new(root: PathBuf) -> Self {
        let log = root.join("scheduler/observations.jsonl");
        let len = fs::metadata(&log).map_or(0, |m| m.len());
        Watcher {
            root,
            meter: Meter::new(),
            sessions: HashMap::new(),
            build_of: HashMap::new(),
            slots_of: HashMap::new(),
            observations: Vec::new(),
            observed: len.saturating_sub(1 << 20),
        }
    }

    pub fn refresh(&mut self) -> Live {
        let now = now_ms();
        let processes = processes();
        self.follow_sessions(&processes);

        let leases: Vec<(String, Lease)> = read_dir_json(self.root.join("scheduler/leases"));
        let mut waiters: Vec<(String, Waiter)> = read_dir_json(self.root.join("scheduler/waiters"));
        waiters.sort_by_key(|(_, w)| w.ticket);
        let by_pid: HashMap<u32, String> =
            self.running().map(|s| (s.start.pid, s.start.session.clone())).collect();
        let owners = leases
            .iter()
            .filter_map(|(file, l)| Some((file.split('-').next()?.parse().ok()?, l.build_id.clone())))
            .chain(waiters.iter().map(|(_, w)| (w.pid, w.build.0.clone())));
        for (pid, build) in owners.collect::<Vec<(u32, String)>>() {
            if self.build_of.contains_key(&build) {
                continue;
            }
            if let Some(id) = owner(pid, &processes, &by_pid) {
                self.build_of.insert(build, id);
            }
        }

        if let Some(text) = read_from(&self.root.join("scheduler/observations.jsonl"), &mut self.observed) {
            self.observations.extend(text.lines().filter_map(|l| serde_json::from_str(l).ok()));
        }
        self.observations.retain(|o: &Observation| o.ts_ms + WINDOW_MS > now);

        let mut builds: BTreeMap<String, Build> = self
            .running()
            .map(|s| {
                let build = Build {
                    id: s.start.session.clone(),
                    project: s.project.clone(),
                    command: s.start.command.join(" "),
                    started_ms: s.start.ts_ms,
                    counts: s.counts.clone(),
                    ..Build::default()
                };
                (build.id.clone(), build)
            })
            .collect();
        for o in &self.observations {
            if let Some(b) = self.build_of.get(&o.build_id).and_then(|id| builds.get_mut(id)) {
                b.bars.push((o.ts_ms.saturating_sub(o.run_ms), o.run_ms));
            }
        }
        for (_, l) in &leases {
            if let Some(b) = self.build_of.get(&l.build_id).and_then(|id| builds.get_mut(id)) {
                b.running.push((short_name(&l.name), l.written.wall_ms));
            }
        }
        for (_, w) in &waiters {
            if let Some(b) = self.build_of.get(&w.build.0).and_then(|id| builds.get_mut(id)) {
                if b.waiting == 0 {
                    b.next = short_name(&w.name);
                }
                b.waiting += 1;
                self.slots_of.insert(b.id.clone(), w.global_capacity);
                b.oldest_ms = b.oldest_ms.max(now.saturating_sub(w.first_arrival_ms));
            }
        }
        let recent: Vec<u64> =
            self.observations.iter().filter(|o| o.ts_ms + 60_000 > now).map(|o| o.admission_wait_ms).collect();
        let mut builds: Vec<Build> = builds.into_values().collect();
        self.slots_of.retain(|id, _| builds.iter().any(|b| b.id == *id));
        for b in &mut builds {
            b.slots = self.slots_of.get(&b.id).copied();
        }
        builds.sort_by_key(|b| b.started_ms);
        let mut usage = Usage::default();
        for (pid, process) in &processes {
            if owner(*pid, &processes, &by_pid).is_some() {
                usage.cpu += process.cpu;
                usage.memory += process.memory;
            }
        }
        Live {
            machine: self.meter.as_mut().map(|m| m.read(&usage)),
            at_ms: now,
            builds,
            compiling: leases.len(),
            waiting: waiters.len(),
            wait_ms: (!recent.is_empty()).then(|| recent.iter().sum::<u64>() / recent.len() as u64),
        }
    }

    fn running(&self) -> impl Iterator<Item = &Session> {
        self.sessions.values().flatten().filter(|s| !s.done)
    }

    fn follow_sessions(&mut self, processes: &HashMap<u32, Process>) {
        let mut seen = HashSet::new();
        for e in fs::read_dir(sessions_dir(&self.root)).into_iter().flatten().flatten() {
            let path = e.path();
            if path.extension().is_none_or(|x| x != "jsonl") {
                continue;
            }
            seen.insert(path.clone());
            if let Entry::Vacant(slot) = self.sessions.entry(path.clone()) {
                let Some(start) = first_line(&path) else { continue };
                let session = processes.contains_key(&start.pid).then(|| Session {
                    project: project_name(&start.workspace_root),
                    start,
                    path,
                    offset: 0,
                    counts: Counts::default(),
                    done: false,
                });
                slot.insert(session);
            }
        }
        self.sessions.retain(|p, _| seen.contains(p));
        for slot in self.sessions.values_mut() {
            let Some(s) = slot else { continue };
            for line in read_from(&s.path, &mut s.offset).unwrap_or_default().lines() {
                let Ok(line) = serde_json::from_str::<Line>(line) else { continue };
                match (line.kind.as_str(), line.outcome.as_ref().map(|o| o.kind.as_str())) {
                    ("session_finished", _) => s.done = true,
                    ("action", Some("hit")) => s.counts.hit += 1,
                    ("action", Some("miss")) => s.counts.miss += 1,
                    ("action", Some("unconsulted")) => s.counts.unconsulted += 1,
                    ("action", Some(_)) => s.counts.bypass += 1,
                    _ => {}
                }
            }
            if s.done || !processes.contains_key(&s.start.pid) {
                *slot = None;
            }
        }
    }
}

fn first_line(path: &Path) -> Option<Started> {
    let mut buf = Vec::new();
    File::open(path).ok()?.take(64 << 10).read_to_end(&mut buf).ok()?;
    let end = buf.iter().position(|b| *b == b'\n')?;
    serde_json::from_slice(&buf[..end]).ok()
}

fn last_line(path: &Path) -> Option<Finished> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(256 << 10))).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    let line = buf.split(|b| *b == b'\n').rfind(|l| !l.is_empty())?;
    serde_json::from_slice(line).ok()
}

/// Every recorded build that has ended, newest first. `known` keeps the ones already read.
pub fn history(root: &Path, known: &mut HashMap<PathBuf, Past>) -> Vec<Past> {
    let pids = processes();
    let mut seen = HashSet::new();
    for e in fs::read_dir(sessions_dir(root)).into_iter().flatten().flatten() {
        let path = e.path();
        if path.extension().is_none_or(|x| x != "jsonl") {
            continue;
        }
        seen.insert(path.clone());
        if known.contains_key(&path) {
            continue;
        }
        let Some(start) = first_line(&path) else { continue };
        let end = last_line(&path);
        if end.is_none() && pids.contains_key(&start.pid) {
            continue;
        }
        let modified = e.metadata().ok().and_then(|m| m.modified().ok());
        let modified = modified.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
        known.insert(path, past(start, end, modified));
    }
    known.retain(|p, _| seen.contains(p));
    let mut all: Vec<Past> = known.values().filter(|p| !p.finished || p.counts.total() > 0).cloned().collect();
    all.sort_by_key(|p| std::cmp::Reverse(p.started_ms));
    all
}

fn past(start: Started, end: Option<Finished>, modified_ms: u64) -> Past {
    let mut p = Past {
        project: project_name(&start.workspace_root),
        id: start.session,
        command: start.command.join(" "),
        started_ms: start.ts_ms,
        took_ms: modified_ms.saturating_sub(start.ts_ms),
        ..Past::default()
    };
    let Some(end) = end else { return p };
    let s = &end.stats;
    let n = |v: &Value| v.as_u64().unwrap_or(0);
    let ms = |v: &Value| n(v) / 1_000_000;
    p.finished = true;
    p.took_ms = end.ts_ms.saturating_sub(start.ts_ms);
    p.bypasses = s["bypasses"]
        .as_object()
        .map(|o| o.iter().map(|(k, v)| (k.replace('-', " "), n(v))).collect())
        .unwrap_or_default();
    p.bypasses.sort_by_key(|b| std::cmp::Reverse(b.1));
    p.counts = Counts {
        hit: n(&s["hits"]) as u32,
        miss: n(&s["misses"]) as u32,
        unconsulted: n(&s["unconsulted"]) as u32,
        bypass: p.bypasses.iter().map(|b| b.1 as u32).sum(),
    };
    p.wait_ms = ms(&s["wrapper_phases_ns"]["permit_wait"]);
    p.compile_ms = s["compiler"].as_object().map_or(0, |o| o.values().map(|v| ms(&v["duration_ns"])).sum());
    p.saved_ms = ms(&s["estimated_compiler_duration_avoided_ns"]);
    p.slowest = s["slow_compilations"].as_array().and_then(|a| {
        a.iter()
            .map(|c| (c["crate_name"].as_str().unwrap_or("?").to_string(), ms(&c["duration_ns"])))
            .max_by_key(|c| c.1)
    });
    p
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Storage {
    pub targets: u64,
    pub incremental: u64,
    pub cache: u64,
    pub generated: u64,
    pub limit: Option<u64>,
    /// What `mbx gc` would leave of the shared cache, and what it would remove of each kind.
    pub cache_after: u64,
    pub removes: [u64; 4],
    pub folders: Vec<(String, String, u64)>,
}

impl Storage {
    pub fn total(&self) -> u64 {
        self.targets + self.incremental + self.cache + self.generated
    }
}

pub fn storage() -> Result<Storage, String> {
    let gc = std::thread::spawn(|| mbx(&["gc", "--dry-run", "--json"]));
    let projects = mbx(&["cache", "projects"])?;
    let gc: Value = serde_json::from_str(&gc.join().map_err(|_| "mbx gc stopped")??).map_err(|e| e.to_string())?;
    let n = |part: &str, key: &str| gc[part][key].as_u64().unwrap_or(0);
    let removes = [
        n("targets", "removed_bytes") + n("targets", "removed_unit_bytes"),
        n("incremental", "removed_bytes"),
        n("action_store", "removed_bytes"),
        n("generated", "removed_bytes"),
    ];
    Ok(Storage {
        targets: n("targets", "remaining_bytes") + removes[0],
        incremental: n("incremental", "remaining_bytes") + removes[1],
        cache: n("action_store", "remaining_bytes") + removes[2],
        generated: n("generated", "remaining_bytes") + removes[3],
        limit: gc["max_total_bytes"].as_u64(),
        cache_after: n("action_store", "remaining_bytes"),
        removes,
        folders: folders(&projects),
    })
}

fn folders(projects: &str) -> Vec<(String, String, u64)> {
    let mut all: Vec<_> = projects
        .lines()
        .filter_map(|l| {
            let mut cols = l.split('\t');
            let root = cols.next()?.to_string();
            let size = cols.find(|c| c.ends_with("managed targets"))?.trim_end_matches(" managed targets");
            Some((project_name(&root), root, parse_size(size)?))
        })
        .filter(|f| f.2 > 0)
        .collect();
    all.sort_by_key(|f| std::cmp::Reverse(f.2));
    all
}

pub fn parse_size(s: &str) -> Option<u64> {
    let (n, unit) = s.trim().split_once(' ')?;
    let power = ["B", "KiB", "MiB", "GiB", "TiB"].iter().position(|u| *u == unit)?;
    Some((n.parse::<f64>().ok()? * 1024f64.powi(power as i32)) as u64)
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Setting {
    pub key: String,
    /// None when unset, and then `default` may say what mbx does instead.
    pub value: Option<String>,
    pub default: String,
}

pub fn settings() -> Result<Vec<Setting>, String> {
    Ok(parse_settings(&mbx(&["settings", "ls"])?))
}

pub fn parse_settings(text: &str) -> Vec<Setting> {
    text.lines()
        .filter_map(|l| {
            if let Some((key, value)) = l.split_once(" = ") {
                let value = value.trim();
                let value = serde_json::from_str::<String>(value).unwrap_or_else(|_| value.to_string());
                return Some(Setting { key: key.to_string(), value: Some(value), default: String::new() });
            }
            let (key, rest) = l.split_once(" is unset")?;
            let default = rest.trim_start_matches("; default: ").replace('`', "");
            Some(Setting { key: key.to_string(), value: None, default })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_lines() {
        let s = parse_settings("gc.auto = true\ngc.max_total_size = \"100GiB\"\ngc.max_size is unset; default: 5% of `x`\nremote.url is unset\n");
        assert_eq!(s[0].value.as_deref(), Some("true"));
        assert_eq!(s[1].value.as_deref(), Some("100GiB"));
        assert_eq!((s[2].value.as_deref(), s[2].default.as_str()), (None, "5% of x"));
        assert_eq!((s[3].key.as_str(), s[3].default.as_str()), ("remote.url", ""));
    }

    #[test]
    fn names_and_sizes() {
        assert_eq!(short_name("445a0df5487d/wisp-native/calls [test]"), "calls");
        assert_eq!(short_name("cc:zstd_lazy.c"), "zstd_lazy.c");
        assert_eq!(short_name("ts_rs_macros [opt1 lto-default cgu- debug0]"), "ts_rs_macros");
        assert_eq!(parse_size("17.0 GiB"), Some(17 << 30));
        assert_eq!(parse_size("0 B"), Some(0));
        let f = folders("/x/a\t1.0 GiB action cache\t0 B managed targets\t1 identities\tlive\n/x/b\t0 B action cache\t2.0 GiB managed targets\t1 identities\tlive\n");
        assert_eq!(f, [("b".into(), "/x/b".into(), 2u64 << 30)]);
    }

    #[test]
    fn a_compile_belongs_to_the_build_above_it() {
        let all = parse_processes("  1 0 0.0 100\n 10 1 1.5 200\n 11 10 98.0 4096\n 20 1 5.0 1\n");
        let builds = HashMap::from([(10, "b".to_string())]);
        assert_eq!(owner(11, &all, &builds).as_deref(), Some("b"));
        assert_eq!(owner(20, &all, &builds), None);
        assert_eq!((all[&11].cpu, all[&11].memory), (98.0, 4 << 20));
    }

    #[test]
    fn a_partial_line_waits_for_its_end() {
        let path = std::env::temp_dir().join(format!("mbx-ui-tail-{}", std::process::id()));
        let mut at = 0;
        fs::write(&path, "one\ntw").unwrap();
        assert_eq!(read_from(&path, &mut at).as_deref(), Some("one\n"));
        fs::write(&path, "one\ntwo\n").unwrap();
        assert_eq!(read_from(&path, &mut at).as_deref(), Some("two\n"));
        fs::remove_file(&path).unwrap();
    }
}
