//! The test image of the simulator over its standard streams: what `tools/cable` relies on. The
//! requests themselves are tested in `paperust-remote`.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use paperust_remote::cable::{PROTOCOL, framed, unframed};

struct Sim {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Sim {
    fn start(sd: &std::path::Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_paperust-sim"))
            .args(["--sd", sd.to_str().unwrap(), "--cable"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (input, output) = (child.stdin.take(), BufReader::new(child.stdout.take().unwrap()));
        Self { child, input, output }
    }

    fn send(&mut self, text: &str) {
        writeln!(self.input.as_mut().unwrap(), "{}", framed(text)).unwrap();
    }

    /// The next line of the protocol.
    fn next(&mut self) -> String {
        loop {
            let mut line = String::new();
            assert_ne!(self.output.read_line(&mut line).unwrap(), 0, "the simulator ended");
            if let Some(text) = unframed(&line) {
                return text.to_string();
            }
        }
    }

    fn ask(&mut self, text: &str) -> String {
        self.send(text);
        self.next()
    }
}

impl Drop for Sim {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn a_restart_and_a_sleep_start_the_image_anew_and_the_end_of_the_input_ends_it() {
    let sd = std::env::temp_dir().join(format!("paperust-sim-cable-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&sd);
    let mut sim = Sim::start(&sd);
    let hello = format!("ok {PROTOCOL}");
    assert_eq!(sim.ask("a1 hello"), format!("a1 {hello}"));
    assert_eq!(sim.ask("a2 idle 20000"), "a2 ok 1 home");
    assert_eq!(sim.ask("a3 input down"), "a3 ok 2");
    assert_eq!(sim.ask("a4 idle 20000"), "a4 ok 2 library");
    assert_eq!(sim.ask("a5 restart"), "a5 ok");
    assert_eq!(sim.ask("a6 hello"), format!("a6 {hello}"));
    assert_eq!(sim.ask("a7 idle 20000"), "a7 ok 1 home");
    assert_eq!(sim.ask("a8 wake 1"), "a8 ok");
    assert_eq!(sim.ask("a9 input power-hold"), "a9 ok 3");
    assert_eq!(sim.next(), "- sleep 1 0");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert_eq!(sim.ask("a10 hello"), format!("a10 {hello}"));
    assert_eq!(sim.ask("a11 idle 20000"), "a11 ok 1 home");
    drop(sim.input.take());
    assert!(sim.child.wait().unwrap().success());
    std::fs::remove_dir_all(&sd).unwrap();
}
