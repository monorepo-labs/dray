//! Types into a text box through a real IBus, faster than it answers.
//!
//! ```bash
//! sudo apt install xvfb xdotool openbox ibus ibus-hangul ibus-mozc ibus-libpinyin
//! cargo test --workspace --test ibus -- --ignored
//! ```
//!
//! It runs on an X server, a session bus and an IBus of its own, so it touches nothing on the
//! desktop. A case whose input method isn't installed is skipped, and says so.

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() {
    if std::env::var_os("BOX").is_some() {
        text_box::run();
    } else if std::env::var_os("CASE").is_some() {
        inside::run();
    } else if std::env::args().any(|arg| arg == "--ignored") {
        outside::run();
    } else {
        println!("ibus: skipped, run it with --ignored");
    }
}

/// The app under test.
#[cfg(target_os = "linux")]
mod text_box {
    use std::time::Duration;

    use rune::{App, AppSpec, Color, Cx, El, TextEdit, TextStyle, col, text_input};

    #[derive(Default)]
    struct State {
        note: TextEdit,
    }

    pub fn run() {
        App::new(AppSpec::new("ibus-box", (640.0, 400.0), State::default, view)).run();
    }

    fn view(state: &State, _: &mut Cx<State>) -> El {
        // A window with work to do is what lets keys pile up at IBus.
        std::thread::sleep(Duration::from_millis(12));
        std::fs::write(std::env::var("BOX").unwrap(), &state.note.text).unwrap();
        col().w_full().h_full().padding(24.0).fill(Color::BLACK).child(
            text_input(&state.note, TextStyle::new(16.0, 400.0).lh(24.0))
                .key("note")
                .label("Note")
                .w_full()
                .on_edit(|state: &mut State| &mut state.note),
        )
    }
}

#[cfg(target_os = "linux")]
mod cases {
    pub struct Case {
        pub name: &'static str,
        pub engine: &'static str,
        /// The arguments of `setxkbmap`.
        pub layout: &'static str,
        /// What `xdotool` runs, ten milliseconds or so between keys.
        pub typed: &'static [&'static str],
        pub want: &'static str,
    }

    const US: &str = "xkb:us::eng";

    pub const CASES: &[Case] = &[
        Case {
            name: "plain",
            engine: US,
            layout: "us",
            typed: &["type --delay 15 the early bird catches the worm and THEN it flies home"],
            want: "the early bird catches the worm and THEN it flies home",
        },
        Case {
            name: "shortcuts",
            engine: US,
            layout: "us",
            typed: &["key --delay 20 a b c ctrl+a ctrl+c End ctrl+v x shift+Left BackSpace y"],
            want: "abcabcy",
        },
        Case {
            name: "key repeat",
            engine: US,
            layout: "us",
            typed: &["keydown a", "sleep 1.2", "keyup a", "type --delay 15 bcd efg"],
            want: "a+bcd efg",
        },
        Case {
            name: "dead keys",
            engine: "xkb:us:intl:eng",
            layout: "us -variant intl",
            typed: &["key --delay 20 dead_acute e dead_grave a dead_diaeresis o dead_diaeresis u space o k"],
            want: "éàöü ok",
        },
        Case {
            name: "compose",
            engine: US,
            layout: "us -option compose:ralt",
            typed: &["key --delay 20 Multi_key apostrophe e space o k space Multi_key asciitilde n space d o"],
            want: "é ok ñ do",
        },
        // Each syllable is put in the text by the first key of the next.
        Case {
            name: "Korean",
            engine: "hangul",
            layout: "us",
            typed: &["key --delay 20 d k s s u d g k t p d y space q k s r k q t m q s l e k space"],
            want: "안녕하세요 반갑습니다 ",
        },
        Case {
            name: "Japanese",
            engine: "mozc-jp",
            layout: "us",
            typed: &["key --delay 20 Zenkaku_Hankaku n i h o n g o space Return"],
            want: "日本語",
        },
        Case {
            name: "Chinese",
            engine: "libpinyin",
            layout: "us",
            typed: &["key --delay 20 n i h a o space z h o n g g u o space"],
            want: "你好中国",
        },
    ];

    /// `a+` at the start stands for a key held down: more than a few, however many.
    pub fn matches(got: &str, want: &str) -> bool {
        match want.strip_prefix("a+") {
            Some(rest) => {
                let held = got.trim_start_matches('a');
                held == rest && got.len() - held.len() > 5
            }
            None => got == want,
        }
    }
}

/// Each case on an X server and a session bus of its own.
#[cfg(target_os = "linux")]
mod outside {
    use std::process::{Command, Stdio, exit};
    use std::time::Duration;
    use std::{env, fs, thread};

    use super::cases::CASES;

    pub fn run() {
        // How IBus is started: Ubuntu's way, where it answers keys as they come, then its own.
        let runs = CASES.iter().flat_map(|case| ["0", "1"].map(|sync| (case, sync)));
        let running: Vec<_> = runs
            .enumerate()
            .map(|(i, (case, sync))| {
                thread::spawn(move || {
                    // A few at a time: each is an X server, a bus and an input method.
                    thread::sleep(Duration::from_secs(9 * (i as u64 / 4)));
                    (case, sync, one(i, case.name, sync))
                })
            })
            .collect();
        let mut failed = 0;
        for run in running {
            let (case, sync, said) = run.join().unwrap();
            failed += usize::from(!said.starts_with("ok") && !said.starts_with("skipped"));
            println!("{}, IBUS_ENABLE_SYNC_MODE={sync}: {said}", case.name);
        }
        exit(i32::from(failed > 0));
    }

    fn one(i: usize, case: &str, sync: &str) -> String {
        let home = env::temp_dir().join(format!("ibus-test-{}-{i}", std::process::id()));
        // Apart: `dconf` keeps a different `dconf/user` in each.
        let (settings, running) = (home.join("settings"), home.join("running"));
        fs::create_dir_all(&settings).unwrap();
        fs::create_dir_all(&running).unwrap();
        // An X socket and the bus's folder want to be private.
        fs::set_permissions(&running, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        let display = format!(":{}", 200 + (std::process::id() as usize * 16 + i) % 4000);
        let mut screen = Command::new("Xvfb")
            .args([&display, "-screen", "0", "800x600x24"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("Xvfb");
        thread::sleep(Duration::from_millis(700));
        let out = Command::new("timeout")
            .args(["40", "dbus-run-session", "--"])
            .arg(env::current_exe().unwrap())
            .env("CASE", case)
            .env("DISPLAY", &display)
            .env("XDG_RUNTIME_DIR", &running)
            .env("XDG_CONFIG_HOME", &settings)
            .env("XDG_CACHE_HOME", &settings)
            .env("IBUS_ENABLE_SYNC_MODE", sync)
            .env("XMODIFIERS", "@im=ibus")
            .env("GTK_IM_MODULE", "ibus")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("XAUTHORITY")
            .env_remove("IBUS_ADDRESS")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .stderr(Stdio::null())
            .output()
            .expect("dbus-run-session");
        let _ = screen.kill();
        let _ = screen.wait();
        let _ = fs::remove_dir_all(&home);
        let said = String::from_utf8_lossy(&out.stdout);
        said.lines()
            .find_map(|line| line.strip_prefix("CASE "))
            .unwrap_or("no answer")
            .to_owned()
    }
}

/// One case, with a display and a bus to itself.
#[cfg(target_os = "linux")]
mod inside {
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;
    use std::{env, fs, thread};

    use super::cases::{CASES, matches};

    const HANGUL: &str = "org.freedesktop.ibus.engine.hangul";

    pub fn run() {
        let name = env::var("CASE").unwrap();
        let case = CASES.iter().find(|case| case.name == name).unwrap();
        let mut started = vec![quiet("openbox", &[]).spawn().expect("openbox")];
        did("setxkbmap", &words(case.layout));
        if case.engine == "hangul" {
            did("gsettings", &["set", HANGUL, "initial-input-mode", "hangul"]);
            did("gsettings", &["set", HANGUL, "disable-latin-mode", "true"]);
        }
        // Or the panel goes back to the plain engine as it comes up.
        let engines = format!("['{}']", case.engine);
        let general = "org.freedesktop.ibus.general";
        did("gsettings", &["set", general, "preload-engines", &engines]);
        started.push(quiet("ibus-daemon", &["--xim"]).spawn().expect("ibus-daemon"));
        // It can set the engine and still answer with an error, so ask which one is on.
        let up = until(80, || {
            did("ibus", &["engine", case.engine]);
            let on = Command::new("ibus").arg("engine").output().expect("ibus");
            (String::from_utf8_lossy(&on.stdout).trim() == case.engine).then_some(())
        });
        let said = match up {
            Some(()) => typed(case.typed, case.want),
            None => format!("skipped, no {} here", case.engine),
        };
        println!("CASE {said}");
        for mut child in started {
            stop(&mut child);
        }
    }

    fn typed(typed: &[&str], want: &str) -> String {
        let text = format!("{}/text", env::var("XDG_RUNTIME_DIR").unwrap());
        let mut app = quiet(env::current_exe().unwrap().to_str().unwrap(), &[])
            .env("BOX", &text)
            .spawn()
            .unwrap();
        let window = until(100, || {
            let out = Command::new("xdotool")
                .args(["search", "--name", "^ibus-box$"])
                .output()
                .expect("xdotool");
            let found = String::from_utf8_lossy(&out.stdout).lines().next()?.to_owned();
            Some(found)
        })
        .expect("the window");
        thread::sleep(Duration::from_millis(500));
        did("xdotool", &["windowfocus", "--sync", &window]);
        did(
            "xdotool",
            &["mousemove", "--window", &window, "100", "36", "click", "1"],
        );
        thread::sleep(Duration::from_secs(1));
        for step in typed {
            // `type` takes its text whole.
            let (verb, rest) = step.split_once(' ').unwrap();
            match (verb, rest.splitn(3, ' ').collect::<Vec<_>>()) {
                ("type", rest) => did("xdotool", &["type", rest[0], rest[1], rest[2]]),
                ("sleep", _) => did("sleep", &[rest]),
                _ => did("xdotool", &words(step)),
            };
        }
        let read = || fs::read_to_string(&text).unwrap_or_default();
        until(30, || matches(&read(), want).then_some(()));
        // Nothing more may come after it.
        thread::sleep(Duration::from_millis(300));
        let got = read();
        stop(&mut app);
        if matches(&got, want) {
            "ok".into()
        } else {
            format!("WRONG, {got:?} for {want:?}")
        }
    }

    fn words(line: &str) -> Vec<&str> {
        line.split(' ').collect()
    }

    fn quiet(program: &str, args: &[&str]) -> Command {
        let mut command = Command::new(program);
        command.args(args).stdout(Stdio::null()).stderr(Stdio::null());
        command
    }

    fn did(program: &str, args: &[&str]) -> bool {
        quiet(program, args).status().is_ok_and(|status| status.success())
    }

    fn stop(child: &mut Child) {
        let _ = child.kill();
        let _ = child.wait();
    }

    /// Asks every tenth of a second.
    fn until<T>(tenths: u32, mut ask: impl FnMut() -> Option<T>) -> Option<T> {
        (0..tenths).find_map(|_| {
            ask().or_else(|| {
                thread::sleep(Duration::from_millis(100));
                None
            })
        })
    }
}
