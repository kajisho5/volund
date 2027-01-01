//! A program that runs a product without a DAW (docs/spec.md, chapter 25), started the way its users start it

use crate::bench::Bench;
use crate::scene::Scene;
use crate::{Said, finish, text};
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A new product, built as a program and as a CLAP
struct Program {
    product: ManuallyDrop<Scene>,
    path: PathBuf,
    _bench: Bench,
}

impl Program {
    fn new(kind: &str) -> Program {
        let _bench = Bench::borrow();
        let product = _bench.new_product(&["worn-blade", "--template", kind]);
        product.put("volund.toml", product.text("volund.toml") + "\n[formats]\nbuild = [\"clap\", \"app\"]\n");
        let made = product.json(&["forge"], 0);
        let path = product.path(text(made.at("files"), "app"));
        Program { path: if cfg!(target_os = "macos") { path.join("Contents/MacOS/Worn Blade") } else { path }, product, _bench }
    }
    /// With settings of its own, and without a window
    fn command(&self, words: &[&str]) -> Command {
        let mut command = self.product.command(&self.path);
        let home = self.product.path("家");
        std::fs::create_dir_all(&home).unwrap();
        for name in ["HOME", "APPDATA", "XDG_CONFIG_HOME", "XDG_DATA_HOME"] {
            command.env(name, &home);
        }
        command.env_remove("DISPLAY").args(words);
        command
    }
    /// What was chosen, as it is written down for the next time
    #[cfg(target_os = "linux")]
    fn settings(&self) -> String {
        let all = self.product.files("家").into_iter().filter(|file| file.ends_with("settings"));
        all.map(|file| std::fs::read_to_string(self.product.path("家").join(file)).unwrap()).collect()
    }
    fn run(&self, words: &[&str]) -> Said {
        finish(&mut self.command(words))
    }
}

/// Ended at the latest when the test is over
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn wait(what: &str, mut is_done: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !is_done() {
        assert!(begun.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_command_line() {
    let program = Program::new("synth");
    let help = program.run(&["--help"]);
    assert_eq!((help.code, &*help.err), (Some(0), ""));
    for word in ["Worn Blade", "--output", "--input", "--midi", "--rate", "--frames", "--list", "--version"] {
        assert!(help.out.contains(word), "{word}: {}", help.out);
    }
    let version = program.run(&["--version"]);
    assert_eq!((version.code, &*version.out), (Some(0), "Worn Blade 0.1.0\n"));
    for (words, why) in [
        (&["--loud"][..], "--loud is not an option"),
        (&["--rate", "12"], "--rate takes a number from 8000 to 768000, or auto"),
        (&["--frames"], "--frames needs a value"),
        (&["--output", "nothing like it"], ""), // what it says depends on whether this computer has any sound device
    ] {
        let said = program.run(words);
        assert_eq!((said.code, &*said.out), (Some(2), ""), "{words:?}: {}", said.err);
        assert!(said.err.starts_with("Worn Blade: ") && said.err.contains(why) && said.err.lines().count() == 1, "{words:?}: {}", said.err);
    }
    assert_eq!(program.run(&["--list"]).code, Some(0));
    assert_eq!(program.product.files("家"), [""; 0], "it wrote something although it did not run");
}

/// The window opens, and when a person closes it, the program puts everything away and ends. It does so on a computer without any sound device too
/// Whether the keys of a program go to the window inside its frame, without a click. If they stay in the frame, nobody uses them
#[cfg(windows)]
fn keys_arrive(title: &str) -> bool {
    use std::ffi::c_void;
    type Handle = *mut c_void;
    /// GUITHREADINFO
    #[repr(C)]
    struct Info {
        size: u32,
        flags: u32,
        windows: [Handle; 6], // the second one has the keys
        caret: [i32; 4],
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> Handle;
        fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
        fn GetGUIThreadInfo(thread: u32, info: *mut Info) -> i32;
        fn GetParent(window: Handle) -> Handle;
    }
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let mut info = Info { size: size_of::<Info>() as u32, flags: 0, windows: [std::ptr::null_mut(); 6], caret: [0; 4] };
    // SAFETY: title ends with 0, and info can be written and says how large it is. A window that is gone is just refused
    unsafe {
        let frame = FindWindowW(std::ptr::null(), title.as_ptr());
        let thread = GetWindowThreadProcessId(frame, std::ptr::null_mut());
        !frame.is_null() && GetGUIThreadInfo(thread, &raw mut info) != 0 && GetParent(info.windows[1]) == frame
    }
}

#[test]
fn the_window() {
    #[cfg(target_os = "linux")]
    let (_screen, display) = {
        // Without -noreset, the server starts over once its last client has gone, and whoever connects at that moment is thrown out
        let mut screen = Command::new("Xvfb").args(["-displayfd", "1", "-screen", "0", "1000x700x24", "-noreset"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("needs Xvfb");
        let mut number = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(screen.stdout.take().unwrap()), &mut number).unwrap();
        (Running(screen), format!(":{}", number.trim()))
    };
    let program = Program::new("synth");
    let mut command = program.command(&[]);
    #[cfg(target_os = "linux")]
    command.env("DISPLAY", &display);
    let place = program.product.root.join("said.txt");
    let mut running = Running(command.stdout(Stdio::null()).stderr(std::fs::File::create(&place).unwrap()).spawn().unwrap());
    // Without a window it goes on, and nothing here could close it
    let has_window = || {
        let said = String::from_utf8(std::fs::read(&place).unwrap()).unwrap();
        assert!(!said.contains("no window"), "{said}");
        said
    };
    let is_saved = || program.product.files("家").iter().any(|file| file.ends_with("state"));
    wait("the window did not begin to move", || {
        has_window();
        is_saved() || running.0.try_wait().unwrap().is_some()
    });
    // With the keys alone, typed on the keyboard (window 0): from the last column of the row below the window to the one before it, and there the second choice
    #[cfg(target_os = "linux")]
    {
        let is_chosen = || program.settings().contains("\nmidi=\n");
        assert!(!is_chosen());
        let keys = ["search", "--sync", "--onlyvisible", "--name", "^Worn Blade$", "windowfocus", "key", "--window", "0", "--delay", "150", "shift+Tab", "shift+Tab", "Return", "Down", "Return"];
        let mut hand = Running(Command::new("xdotool").args(keys).env("DISPLAY", &display).spawn().expect("needs xdotool"));
        wait("the keys did not choose anything", || {
            has_window();
            hand.0.try_wait().unwrap().is_some() && is_chosen()
        });
    }
    #[cfg(windows)]
    wait("the keys do not go to the window", || {
        has_window();
        keys_arrive("Worn Blade")
    });

    let number = running.0.id().to_string();
    let mut close = if cfg!(windows) {
        let mut tool = Command::new("taskkill");
        tool.args(["/PID", &number]); // without /F it asks the window, like the button at its top
        tool
    } else if cfg!(target_os = "macos") {
        let quit = format!("ObjC.import('AppKit'); $.NSRunningApplication.runningApplicationWithProcessIdentifier({number}).terminate");
        let mut tool = Command::new("osascript");
        tool.args(["-l", "JavaScript", "-e", &quit]);
        tool
    } else {
        let mut tool = Command::new("xdotool");
        #[cfg(target_os = "linux")]
        tool.env("DISPLAY", &display);
        tool.args(["search", "--sync", "--name", "^Worn Blade$", "windowclose"]);
        tool
    };
    let mut close = Running(close.spawn().unwrap());
    for (it, what) in [(&mut close, "nobody could close the window"), (&mut running, "it did not end")] {
        let mut end = None;
        wait(what, || {
            has_window();
            end = it.0.try_wait().unwrap();
            end.is_some()
        });
        assert_eq!(end.unwrap().code(), Some(0), "{what}: {}", has_window());
    }
}

#[cfg(target_os = "linux")]
mod sound {
    use super::*;
    use crate::wav;
    use std::fs;

    /// Two devices of ALSA that are files: what `in.raw` holds comes in, and the first bytes that go out are kept in `out.raw`
    fn tape(at: &Scene, kept: usize) -> &'static str {
        let place = at.root.to_str().unwrap();
        let name = "alsa.conf"; // seen from the folder of the product. ALSA takes a path with a space for two
        at.put(
            name,
            format!(
                "pcm.!default {{ type null }}\npcm.null {{ type null }}\nctl.null {{ type null }}\n\
                 pcm.play {{ type file slave.pcm null format raw file \"| head -c {kept} > '{place}/out.raw'\" }}\n\
                 pcm.record {{ type file slave.pcm null format raw file \"/dev/null\" infile \"{place}/in.raw\" }}\n\
                 pcm.tape {{ type asym playback.pcm play capture.pcm record hint {{ show on description \"Tape\" }} }}\n\
                 pcm.other {{ type asym playback.pcm play capture.pcm record hint {{ show on description \"Second tape\" }} }}\n"
            ),
        );
        name
    }
    fn numbers(bytes: &[u8]) -> Vec<f32> {
        bytes.as_chunks::<4>().0.iter().map(|x| f32::from_le_bytes(*x)).collect()
    }

    /// Not one bit of the sound is different from the plug-in, from the input of a real driver to its output. What was chosen is still chosen the next time
    #[test]
    fn the_same_as_the_plugin() {
        let program = Program::new("drive");
        let it = &program.product;
        let mut dice = 1_u32;
        let mut noise = || {
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (f64::from(dice) / f64::from(u32::MAX) - 0.5) as f32
        };
        let count = 48_000;
        let input: Vec<Vec<f32>> = (0..2).map(|_| (0..count).map(|_| noise()).collect()).collect();
        it.put("in.wav", wav::bytes(48_000, &input, 32));
        it.put("in.raw", (0..count).flat_map(|i| [input[0][i], input[1][i]]).flat_map(f32::to_le_bytes).collect::<Vec<u8>>());
        it.json(&["listen", "--input", "in.wav", "--out", "plugin"], 0);
        let plugin = fs::read(it.path("plugin/in.wav")).unwrap();
        let data = plugin.windows(4).position(|name| name == b"data").unwrap() + 8;
        let plugin = numbers(&plugin[data..]);

        let late = 2 * 256; // the silence with which the device begins
        let bytes = (late + count) * 8;
        let settings = tape(it, bytes);
        let list = finish(program.command(&["--list"]).env("ALSA_CONFIG_PATH", settings));
        assert!(list.out.contains("Output:\n  Tape\n      tape\n") && list.out.contains("Input:\n  Tape\n"), "{}", list.out);
        // Two devices. This input always has more, like the null device of ALSA, and the sound goes on all the same
        {
            let words = ["--output", "Tape", "--input", "Second tape"];
            let _running = Running(program.command(&words).env("ALSA_CONFIG_PATH", settings).stderr(Stdio::null()).spawn().unwrap());
            wait("no sound came out of two devices", || fs::metadata(it.path("out.raw")).is_ok_and(|file| file.len() == bytes as u64));
        }
        for words in [&["--output", "Tape", "--input", "tape", "--frames", "256"][..], &[]] {
            let _ = fs::remove_file(it.path("out.raw"));
            let child = program.command(words).env("ALSA_CONFIG_PATH", settings).stderr(Stdio::null()).spawn().unwrap();
            let _running = Running(child);
            let size = || fs::metadata(it.path("out.raw")).map_or(0, |file| file.len());
            // What was chosen is written down right after the sound begins. Ended before that, the next one would begin with the devices from before
            wait("no sound came out", || size() == bytes as u64 && program.settings().contains("\ninput=tape\n"));
            let program = numbers(&fs::read(it.path("out.raw")).unwrap());
            assert!(program[..2 * late].iter().all(|x| *x == 0.0));
            let differs = program[2 * late..].iter().zip(&plugin).position(|(a, b)| a.to_bits() != b.to_bits());
            assert_eq!(differs, None, "{words:?}");
        }

        // The chosen device is not plugged in. It plays through the usual one, and goes to the chosen one as soon as that is there
        let conf = it.text(settings);
        it.put(settings, conf.lines().filter(|line| !line.starts_with("pcm.tape")).map(|line| format!("{line}\n")).collect::<String>());
        fs::remove_file(it.path("out.raw")).unwrap();
        let said = fs::File::create(it.path("said.txt")).unwrap();
        let _running = Running(program.command(&[]).env("ALSA_CONFIG_PATH", settings).stderr(said).spawn().unwrap());
        wait("it did not go on with the usual device", || it.text("said.txt").contains("Ctrl+C ends it"));
        let first = it.text("said.txt");
        assert!(first.starts_with("Tape is not plugged in\nTape is not plugged in\noutput default, ") && !it.path("out.raw").exists(), "{first}");
        std::thread::sleep(Duration::from_millis(1100)); // ALSA reads the file again only if it is newer by a second
        it.put(settings, &conf);
        wait("it did not come back to the device", || it.path("out.raw").exists());
        wait("it does not say so", || it.text("said.txt").contains("\noutput Tape, input Tape, ") || it.text("said.txt").contains("\noutput tape, input tape, "));
    }
}
