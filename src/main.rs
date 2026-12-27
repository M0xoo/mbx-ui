//! Shows what mbx is doing: running builds, past ones, disk use and settings.
//! `mbx run` opens the window; `mbx run -- --snap now.png --scene now` renders it headless.

mod data;
mod demo;
mod screens;
mod ui;

use std::collections::HashMap;
use std::time::Duration;

use data::{Live, Past, Setting, Storage, Watcher};
use rune::{App, AppHandle, AppSpec, ColorScheme, TextEdit};

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    #[default]
    Now,
    History,
    Storage,
    Settings,
}

#[derive(Clone, PartialEq)]
pub enum Sheet {
    Cleanup,
    Clean { project: String, root: String, bytes: u64 },
    Explain { title: String, text: Option<String> },
}

#[derive(Default)]
pub struct State {
    pub handle: Option<AppHandle<State>>,
    pub dark: Option<bool>,
    pub tab: Tab,
    pub live: Option<Live>,
    pub build: Option<String>,
    pub history: Option<Vec<Past>>,
    pub past: Option<String>,
    pub filter: TextEdit,
    pub storage: Option<Storage>,
    pub settings: Vec<Setting>,
    pub search: TextEdit,
    pub editing: Option<String>,
    pub draft: TextEdit,
    pub draft_error: Option<String>,
    pub sheet: Option<Sheet>,
    pub busy: bool,
    pub error: Option<String>,
}

impl State {
    /// Runs `work` off the UI thread, then `done` with its result. Without a window it runs in place.
    fn job<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut State, T) + Send + 'static,
    ) {
        let Some(handle) = self.handle.clone() else {
            let out = work();
            return done(self, out);
        };
        std::thread::spawn(move || {
            let out = work();
            handle.update(move |s, _| done(s, out));
        });
    }

    pub fn open(&mut self, tab: Tab) {
        self.tab = tab;
        self.error = None;
        self.editing = None;
        match tab {
            Tab::Storage => self.load_storage(),
            Tab::Settings => self.load_settings(),
            _ => {}
        }
    }

    pub fn load_storage(&mut self) {
        self.job(data::storage, |s, r| match r {
            Ok(v) => s.storage = Some(v),
            Err(e) => s.error = Some(e),
        });
    }

    pub fn load_settings(&mut self) {
        self.job(data::settings, |s, r| match r {
            Ok(v) => s.settings = v,
            Err(e) => s.error = Some(e),
        });
    }

    pub fn setting(&self, key: &str) -> Option<&Setting> {
        self.settings.iter().find(|s| s.key == key)
    }

    /// Writes one setting through mbx, which checks it first. `None` goes back to the default.
    pub fn save(&mut self, key: String, value: Option<String>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.draft_error = None;
        self.error = None;
        self.job(
            move || {
                match &value {
                    Some(v) => data::mbx(&["settings", "set", &key, v]),
                    None => data::mbx(&["settings", "unset", &key]),
                }?;
                data::settings()
            },
            |s, r| {
                s.busy = false;
                match r {
                    Ok(v) => {
                        s.settings = v;
                        s.editing = None;
                    }
                    Err(e) if s.editing.is_some() => s.draft_error = Some(e),
                    Err(e) => s.error = Some(e),
                }
            },
        );
    }

    pub fn edit(&mut self, key: &str) {
        let value = self.setting(key).and_then(|s| s.value.clone()).unwrap_or_default();
        self.draft = TextEdit::new(&value);
        self.draft.focused = true;
        self.draft_error = None;
        self.editing = Some(key.to_string());
    }

    /// Runs a cleanup the user has confirmed, then reads the sizes again.
    pub fn clean(&mut self, args: Vec<String>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.sheet = None;
        self.error = None;
        self.job(
            move || {
                data::mbx(&args.iter().map(String::as_str).collect::<Vec<_>>())?;
                data::storage()
            },
            |s, r| {
                s.busy = false;
                match r {
                    Ok(v) => s.storage = Some(v),
                    Err(e) => s.error = Some(e),
                }
            },
        );
    }

    pub fn explain(&mut self, past: &Past) {
        let id = past.id.clone();
        self.sheet = Some(Sheet::Explain { title: format!("{}: {}", past.project, past.command), text: None });
        self.job(
            move || data::mbx(&["explain", "--last", "--build", &id]).unwrap_or_else(|e| e),
            |s, out| {
                if let Some(Sheet::Explain { text, .. }) = &mut s.sheet {
                    *text = Some(out);
                }
            },
        );
    }
}

fn watch(handle: AppHandle<State>) {
    let root = match data::cache_root() {
        Ok(root) => root,
        Err(e) => {
            handle.update(move |s, _| s.error = Some(e));
            return;
        }
    };
    let mut watcher = Watcher::new(root.clone());
    let mut known = HashMap::new();
    let mut last = Vec::new();
    let mut tick = 0u64;
    loop {
        if tick.is_multiple_of(10) {
            let past = data::history(&root, &mut known);
            if tick == 0 || past != last {
                last = past.clone();
                handle.update(move |s, _| s.history = Some(past));
            }
        }
        let live = watcher.refresh();
        let idle = live.builds.is_empty();
        handle.update(move |s, _| s.live = Some(live));
        std::thread::sleep(Duration::from_millis(if idle { 1000 } else { 500 }));
        tick += 1;
    }
}

fn load(s: &mut State) {
    let Ok(root) = data::cache_root() else { return };
    let mut watcher = Watcher::new(root.clone());
    std::thread::sleep(Duration::from_millis(500));
    s.live = Some(watcher.refresh());
    s.history = Some(data::history(&root, &mut HashMap::new()));
    s.load_settings();
    s.load_storage();
}

fn main() {
    let spec = AppSpec::<State> {
        min_size: Some((900.0, 560.0)),
        scenes: &[
            ("demo-now", demo::now),
            ("demo-history", demo::history),
            ("demo-storage", demo::storage),
            ("demo-settings", demo::settings),
            ("now", load),
            ("history", |s| {
                load(s);
                s.tab = Tab::History;
            }),
            ("storage", |s| s.open(Tab::Storage)),
            ("cleanup", |s| {
                s.open(Tab::Storage);
                s.sheet = Some(Sheet::Cleanup);
            }),
            ("settings", |s| s.open(Tab::Settings)),
            ("editing", |s| {
                s.open(Tab::Settings);
                s.edit("gc.max_total_size");
            }),
            ("explain", |s| {
                load(s);
                s.tab = Tab::History;
                let past = s.history.iter().flatten().find(|p| p.counts.miss > 3).cloned();
                if let Some(past) = past {
                    s.explain(&past);
                }
            }),
        ],
        ..AppSpec::new("mbx", (1080.0, 720.0), State::default, screens::view)
    };
    rune::set_app_id("dev.trywisp.mbx-ui");
    let app = App::new(spec).color_scheme(ColorScheme::System);
    let handle = app.handle();
    app.init(move || State { handle: None, dark: std::env::var("MBX_UI_DARK").ok().map(|v| v == "1"), ..State::default() })
        .on_ready(move |_| {
            let (own, watcher) = (handle.clone(), handle.clone());
            handle.update(move |s, _| {
                s.handle = Some(own);
                s.load_settings();
                s.load_storage();
            });
            std::thread::spawn(move || watch(watcher));
        })
        .run();
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    use rune::{Env, Runtime};

    use super::*;

    fn home() -> PathBuf {
        let name = std::thread::current().name().unwrap_or("test").replace(':', "-");
        std::env::temp_dir().join(format!("mbx-ui-{}-{name}", std::process::id()))
    }

    /// Tests never touch the real config or cache: mbx runs with a home of the test's own.
    pub fn isolate(command: &mut Command) {
        let real = PathBuf::from(std::env::var_os("HOME").unwrap());
        for (var, dir) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
            command.env(var, std::env::var_os(var).unwrap_or_else(|| real.join(dir).into()));
        }
        fs::create_dir_all(home().join("cache")).unwrap();
        command.env("HOME", home()).env("MBX_CACHE_DIR", home().join("cache"));
        for var in ["MBX_SCHEDULER_CPUS", "CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR"] {
            command.env_remove(var);
        }
    }

    fn app(tab: Tab) -> Runtime<State> {
        let mut s = State::default();
        s.open(tab);
        let mut rt = Runtime::new(s, screens::view, (1080.0, 720.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn click(rt: &mut Runtime<State>, role: &str, name: &str) {
        rt.click_by_role(role, name);
        rt.frame(1.0);
    }

    fn stored(key: &str) -> Option<String> {
        data::settings().unwrap().into_iter().find(|s| s.key == key).unwrap().value
    }

    #[test]
    fn a_switch_and_the_stepper_write_the_config() {
        let mut rt = app(Tab::Settings);
        assert_eq!(stored("gc.auto").as_deref(), Some("true"));
        click(&mut rt, "switch", "Clean up automatically");
        assert_eq!(stored("gc.auto").as_deref(), Some("false"));
        rt.update(|s, _| s.save("scheduler.cpus".into(), Some("2".into())));
        rt.frame(2.0);
        click(&mut rt, "button", "Compile slots: 3");
        assert_eq!(stored("scheduler.cpus").as_deref(), Some("3"));
        assert_eq!(rt.state.error, None);
        fs::remove_dir_all(home()).unwrap();
    }

    #[test]
    fn a_bad_value_is_refused_and_a_good_one_saved() {
        let mut rt = app(Tab::Settings);
        rt.update(|s, _| {
            s.edit("gc.max_total_size");
            s.draft = TextEdit::new("banana");
        });
        rt.frame(1.0);
        click(&mut rt, "button", "Save");
        assert!(rt.state.draft_error.as_ref().unwrap().contains("banana"));
        assert_eq!(stored("gc.max_total_size"), None);
        rt.update(|s, _| s.draft = TextEdit::new("150GiB"));
        rt.frame(2.0);
        click(&mut rt, "button", "Save");
        assert_eq!((rt.state.editing.as_ref(), rt.state.draft_error.as_ref()), (None, None));
        assert_eq!(stored("gc.max_total_size").as_deref(), Some("150GiB"));
        fs::remove_dir_all(home()).unwrap();
    }

    #[test]
    fn a_build_shows_in_history_and_its_folder_is_cleaned_only_once_confirmed() {
        let project = home().join("demo");
        fs::create_dir_all(project.join("src")).unwrap();
        fs::write(project.join("Cargo.toml"), "[package]\nname = \"demo\"\nedition = \"2024\"\n").unwrap();
        fs::write(project.join("src/lib.rs"), "pub fn one() -> u8 { 1 }\n").unwrap();
        let manifest = project.join("Cargo.toml");
        data::mbx(&["build", "--manifest-path", manifest.to_str().unwrap()]).unwrap();

        let past = data::history(&home().join("cache"), &mut HashMap::new());
        assert_eq!((past.len(), past[0].project.as_str(), past[0].finished), (1, "demo", true));
        assert!(past[0].counts.total() >= 1);

        let mut rt = app(Tab::Storage);
        let folders = |rt: &Runtime<State>| rt.state.storage.as_ref().unwrap().folders.len();
        assert_eq!((rt.state.error.as_ref(), folders(&rt)), (None, 1));
        click(&mut rt, "button", "Clean…");
        click(&mut rt, "button", "Cancel");
        assert_eq!(folders(&rt), 1);
        click(&mut rt, "button", "Clean…");
        click(&mut rt, "button", "Delete build folder");
        assert_eq!((rt.state.error.as_ref(), folders(&rt)), (None, 0));
        assert!(project.join("src/lib.rs").exists());
        fs::remove_dir_all(home()).unwrap();
    }
}
