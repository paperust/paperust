//! The test image on the PC (`--cable`, docs/CABLE.md): the simulated board wrapped as on the
//! device, on real time, its USB port the standard streams. The same client drives both, so the
//! frames of a device can be compared with those of the simulator.

use std::io::{BufRead, Write};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use paperust_platform::Profile;
use paperust_remote::cable::{Lines, prepare};
use paperust_remote::{Cable, Facts, Heap, State};
use paperust_runtime::Runtime;

use crate::Args;
use crate::device::parts;

/// How long the loop waits when it rested: one sample of the buttons of the device.
const REST: Duration = Duration::from_millis(10);
/// The version of the test image, as in the firmware.
const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "+cable");

/// Runs the test image until the standard input ends.
pub fn run(args: &Args) -> Result<(), String> {
    let (lines_out, mut lines) = channel();
    std::thread::spawn(move || {
        let (mut input, mut together, mut open) = (std::io::stdin().lock(), Lines::default(), true);
        while open {
            let Ok(bytes) = input.fill_buf() else { return };
            let len = bytes.len();
            if len == 0 {
                return;
            }
            together.take(bytes, |line| open &= lines_out.send(line).is_ok());
            input.consume(len);
        }
    });
    let board = args.board;
    let started = Instant::now();
    let now = || started.elapsed().as_millis() as u64;
    loop {
        prepare(&args.sd).map_err(|error| format!("cannot prepare {}: {error}", args.sd.display()))?;
        let version = args.image_version.as_deref().unwrap_or(VERSION);
        let facts = Facts {
            board,
            image: "paperust-sim".into(),
            version: version.into(),
            heap: Heap::default,
            remote_mode: true,
            address: || None,
        };
        let footer = format!("Paperust {version} {}", board.name());
        let (mut host, app, renderer) = parts(board, &args.sd, now(), board.profile() == Profile::Full, footer);
        host.set_now(now());
        host.set_sources(args.ntp.clone(), args.updates.clone(), args.plugged);
        let state = State::new(facts, board.profile());
        let cable = Cable::new(host, state, &args.sd, lines, |line| {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(line.as_bytes()).and_then(|()| out.flush());
        });
        let mut runtime = Runtime::new(cable, app, renderer);
        runtime.start();
        while !runtime.host().ended() && !runtime.host().gone() {
            runtime.host_mut().inner_mut().set_now(now());
            runtime.pass();
            if runtime.host_mut().take_rested() {
                std::thread::sleep(REST);
            }
        }
        let (cable, app, _) = runtime.into_parts();
        // The files of the old start close before the new one opens them.
        drop(app);
        let (gone, asleep, wake_after) = (cable.gone(), cable.asleep(), cable.wake_after());
        lines = cable.into_lines();
        if gone {
            return Ok(());
        }
        if asleep {
            let Some(seconds) = wake_after else {
                return Err("asleep until Power, which the simulator has not here".into());
            };
            std::thread::sleep(Duration::from_secs(seconds.into()));
            // A sleeping device hears nothing.
            while lines.try_recv().is_ok() {}
        }
    }
}
