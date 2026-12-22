//! The user's own terminal (`07` task 07.4), on a real pseudo-terminal.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use yai_tools::{MAX_TERMINALS, Shell, Terminal, TerminalError, Terminals};

/// A shell without the profile of whoever runs the tests.
fn shell() -> Shell {
    if cfg!(windows) {
        let mut shell = Shell::user();
        shell.args.push("-NoProfile".into());
        shell
    } else {
        Shell {
            program: "/bin/sh".into(),
            args: Vec::new(),
        }
    }
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("yai-term-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("dir");
    folder
}

struct Screen {
    terminal: Terminal,
    input: Box<dyn Write + Send>,
    output: Receiver<Vec<u8>>,
    seen: String,
}

impl Screen {
    fn open(all: &Arc<Terminals>, name: &str) -> Self {
        let (terminal, mut reader, input) =
            all.open(&folder(name), &shell(), (200, 50)).expect("open");
        let (sender, output) = channel();
        std::thread::spawn(move || {
            let mut chunk = [0; 4096];
            while let Ok(read @ 1..) = reader.read(&mut chunk) {
                let _ = sender.send(chunk[..read].to_vec());
            }
        });
        Self {
            terminal,
            input,
            output,
            seen: String::new(),
        }
    }

    fn types(&mut self, text: &str) {
        self.input.write_all(text.as_bytes()).expect("type");
        self.input.flush().expect("flush");
    }

    fn line(&mut self, text: &str) {
        self.types(&format!("{text}\r"));
    }

    /// Takes what was printed. Every wait goes through here: ConPTY asks where
    /// the cursor is and prints nothing more until told, as xterm.js does.
    fn receive(&mut self) {
        if let Ok(chunk) = self.output.recv_timeout(Duration::from_millis(50)) {
            if cfg!(windows) && chunk.windows(4).any(|w| w == b"\x1b[6n") {
                self.types("\x1b[1;1R");
            }
            self.seen.push_str(&String::from_utf8_lossy(&chunk));
        }
    }

    fn wait_until<T>(&mut self, wanted: &str, found: impl Fn(&str) -> Option<T>) -> T {
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(found) = found(&self.seen) {
                return found;
            }
            assert!(Instant::now() < until, "no {wanted:?} in {:?}", self.seen);
            self.receive();
        }
    }

    fn wait_for(&mut self, wanted: &str) {
        self.wait_until(wanted, |seen| seen.contains(wanted).then_some(()));
    }
}

fn alive(pid: u32) -> bool {
    let mut system = sysinfo::System::new().expect("system");
    let pid = sysinfo::Pid::from_u32(pid);
    system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
    system
        .process(pid)
        .is_some_and(|p| p.status() != sysinfo::ProcessStatus::Zombie)
}

fn dies(pid: u32) -> bool {
    let until = Instant::now() + Duration::from_secs(10);
    while alive(pid) {
        if Instant::now() > until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

/// `marker<number>` as printed, not as echoed.
fn number_after(screen: &mut Screen, marker: &str) -> u32 {
    screen.wait_until(marker, |seen| {
        seen.match_indices(marker).find_map(|(at, _)| {
            let rest = &seen[at + marker.len()..];
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            // Complete only once something follows the digits.
            (rest.len() > digits.len())
                .then(|| digits.parse().ok())
                .flatten()
        })
    })
}

#[test]
fn a_shell_starts_in_the_folder_and_says_how_it_ended() {
    let all = Arc::new(Terminals::default());
    let mut screen = Screen::open(&all, "start");
    screen.line(if cfg!(windows) {
        "(Get-Location).Path"
    } else {
        "pwd"
    });
    screen.wait_for("yai-term-start-");
    assert_eq!(screen.terminal.exit_code(), None);
    screen.line("exit 7");
    let until = Instant::now() + Duration::from_secs(30);
    let code = loop {
        if let Some(code) = screen.terminal.exit_code() {
            break code;
        }
        assert!(Instant::now() < until, "still running: {:?}", screen.seen);
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(code, 7);
}

#[test]
fn a_long_command_is_cancelled_and_the_shell_stays() {
    let all = Arc::new(Terminals::default());
    let mut screen = Screen::open(&all, "cancel");
    screen.line(if cfg!(windows) {
        "echo ('go' + 'ing'); Start-Sleep 600"
    } else {
        "echo go'i'ng; sleep 600"
    });
    screen.wait_for("going");
    std::thread::sleep(Duration::from_millis(500));
    screen.types("\x03");
    // Windows throws away what is typed while it is still cancelling: type at
    // the next prompt, as a person would.
    if cfg!(windows) {
        screen.wait_until("a new prompt", |seen| {
            let (_, after) = seen.rsplit_once("going")?;
            after.contains("PS ").then_some(())
        });
    }
    screen.line("echo ba'c'k");
    screen.wait_for("back");
    assert_eq!(screen.terminal.exit_code(), None);
}

#[test]
fn the_size_can_change() {
    let all = Arc::new(Terminals::default());
    let mut screen = Screen::open(&all, "size");
    screen.terminal.resize(91, 31).expect("resize");
    if cfg!(unix) {
        screen.line("stty size");
        screen.wait_for("31 91");
    }
}

#[cfg(unix)]
#[test]
fn closing_leaves_no_process_behind() {
    let all = Arc::new(Terminals::default());
    let mut screen = Screen::open(&all, "tree");
    // In the background, and one whose parent is already gone.
    screen.line("sleep 600 & echo one=$!");
    screen.line("sh -c 'sleep 600 & echo two=$!'");
    let one = number_after(&mut screen, "one=");
    let two = number_after(&mut screen, "two=");
    let shell = screen.terminal.pid().expect("pid");
    assert!(alive(one) && alive(two));
    screen.terminal.close();
    for pid in [shell, one, two] {
        assert!(dies(pid), "{pid} is still running");
    }
}

#[cfg(windows)]
#[test]
fn closing_leaves_no_process_behind() {
    let all = Arc::new(Terminals::default());
    let mut screen = Screen::open(&all, "tree");
    screen.line("echo ('one=' + (Start-Process ping -ArgumentList '-n 600 127.0.0.1' -PassThru -WindowStyle Hidden).Id)");
    let one = number_after(&mut screen, "one=");
    let shell = screen.terminal.pid().expect("pid");
    screen.terminal.close();
    for pid in [shell, one] {
        assert!(dies(pid), "{pid} is still running");
    }
}

#[cfg(unix)]
#[test]
fn what_a_shell_leaves_when_it_exits_goes_too() {
    let all = Arc::new(Terminals::default());
    let mut screen = Screen::open(&all, "leftover");
    screen.line("trap '' HUP; sleep 600 & echo one=$!");
    let one = number_after(&mut screen, "one=");
    screen.line("exit");
    let until = Instant::now() + Duration::from_secs(30);
    while screen.terminal.exit_code().is_none() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(dies(one));
}

#[test]
fn there_is_a_limit_and_closing_gives_the_place_back() {
    let all = Arc::new(Terminals::default());
    let mut open: Vec<Screen> = (0..MAX_TERMINALS)
        .map(|at| Screen::open(&all, &format!("many{at}")))
        .collect();
    let folder = folder("many");
    let refused = all.open(&folder, &shell(), (80, 24));
    assert!(matches!(refused, Err(TerminalError::TooMany)));
    open.pop();
    all.open(&folder, &shell(), (80, 24)).expect("a place");
}

#[test]
fn closing_everything_ends_what_is_open_and_refuses_more() {
    let all = Arc::new(Terminals::default());
    let screen = Screen::open(&all, "shutdown");
    let shell_pid = screen.terminal.pid().expect("pid");
    all.close_all();
    assert!(dies(shell_pid));
    let refused = all.open(&folder("shutdown"), &shell(), (80, 24));
    assert!(matches!(refused, Err(TerminalError::Closed)));
}

/// Dropping what types into a pseudo-terminal sends a line break (portable-pty):
/// the shell has to be gone by then, or what was left unsent would run.
#[cfg(unix)]
#[test]
fn an_unsent_line_never_runs() {
    let all = Arc::new(Terminals::default());
    let mut screen = Screen::open(&all, "unsent");
    let mark = folder("unsent").join("mark");
    let _ = std::fs::remove_file(&mark);
    screen.line("echo rea'd'y");
    screen.wait_for("ready");
    screen.types("touch mark");
    screen.wait_for("touch mark");
    let pid = screen.terminal.pid().expect("pid");
    let Screen {
        terminal, input, ..
    } = screen;
    drop(input);
    std::thread::sleep(Duration::from_millis(500));
    assert!(!mark.exists(), "the unsent line ran");
    assert!(dies(pid));
    drop(terminal);
}

/// Opens a shell that floods a terminal nobody reads, then calls `close`.
#[cfg(unix)]
fn closes_while_flooding(
    name: &str,
    close: impl FnOnce(&Arc<Terminals>, Terminal) + Send + 'static,
) {
    let all = Arc::new(Terminals::default());
    let (terminal, unread, mut input) = all.open(&folder(name), &shell(), (80, 24)).expect("open");
    input.write_all(b"yes\r").expect("type");
    std::thread::sleep(Duration::from_millis(700));
    let pid = terminal.pid().expect("pid");
    let (done, closed) = channel();
    std::thread::spawn(move || {
        close(&all, terminal);
        let _ = done.send(());
    });
    closed
        .recv_timeout(Duration::from_secs(10))
        .expect("closing hung");
    assert!(dies(pid));
    drop((unread, input));
}

#[cfg(unix)]
#[test]
fn closing_a_flooded_terminal_nobody_reads_does_not_hang() {
    closes_while_flooding("flood", |_, terminal| terminal.close());
}

#[cfg(unix)]
#[test]
fn closing_everything_does_not_wait_for_a_reader() {
    closes_while_flooding("flood-all", |all, _terminal| all.close_all());
}
