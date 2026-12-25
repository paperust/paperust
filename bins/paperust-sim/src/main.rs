//! PC simulator: runs the application of the firmware against a directory that stands in for
//! the SD card.
//!
//! Headless by default: applies a script of button and touch events and writes every shown
//! frame as PGM. With the `window` feature and `--window` it opens a window, maps keys to
//! buttons and the mouse to the touch screen. With `--remote` it runs the remote image, driven
//! over HTTP.

mod cable;
mod device;
mod remote;
mod web;
#[cfg(feature = "window")]
mod window;

use std::path::PathBuf;
use std::process::ExitCode;

use paperust_platform::Board;
use paperust_remote::Mode;
use paperust_remote::script::{self, Step};

use crate::device::Device;

/// Simulated time between two steps of a script, so that reading takes time.
const STEP_MS: u64 = 1000;

struct Args {
    board: Board,
    out: PathBuf,
    sd: PathBuf,
    script: Vec<Step>,
    window: bool,
    layout_thread: bool,
    web: Option<u16>,
    /// The access code of the web server; a random one when not given.
    web_code: Option<String>,
    /// The mDNS responder of the web server on 127.0.0.1 and this port.
    mdns: Option<u16>,
    /// UTC seconds at the start, with external power connected.
    plugged: Option<i64>,
    /// The NTP servers of a time sync.
    ntp: Vec<String>,
    /// The folders an update over Wi-Fi is looked for in.
    updates: Vec<String>,
    /// The remote image on this port instead of a script.
    remote: Option<u16>,
    remote_mode: Option<Mode>,
    remote_code: Option<String>,
    /// The test image on the standard streams instead of a script.
    cable: bool,
    /// The version the test image shows instead of its own.
    image_version: Option<String>,
}

const USAGE: &str =
    "usage: paperust-sim [--board x4pro|x4|x3] [--sd DIR] [--out DIR] [--script EVENTS] [--plugged UTC] [--ntp SERVER] [--updates URL] [--layout-thread] [--window] [--web PORT] [--web-code CODE] [--mdns PORT]
       paperust-sim [--board x4pro|x4|x3] [--sd DIR] --remote PORT [--remote-mode remote|display] [--remote-code CODE]
       paperust-sim [--board x4pro|x4|x3] [--sd DIR] --cable [--image-version VERSION]
  --sd DIR         directory used as the SD card (default: out/sdcard)
  --script STEPS   comma-separated steps: up, down, power, back, confirm, left, right (short
                   presses), up-hold, power-hold... (long presses), up-repeat:N, down-repeat:N
                   (held for N repeats),
                   tap:X:Y (a tap at a point of the screen),
                   swipe-left, swipe-right, swipe-up, swipe-down,
                   idle (run background work to the end), restart (as after deep sleep),
                   wait:S (S seconds pass, with the auto-sleep; every other step takes one second),
                   unplug (external power goes away)
  --plugged UTC    external power connected, the time of day UTC seconds at the start:
                   sleep shows the clock
  --ntp SERVER     an NTP server a time sync asks for real (repeatable); without one it fails
  --updates URL    a folder with a release, for the update over Wi-Fi (repeatable; `http`, ends in `/`)
  --layout-thread  lay out books on a thread in idle time, as the X4 Pro does; always with
                   --window and --remote on that board. Without it a script lays out on the
                   thread of the loop, so that its frames are the same in every run
  --window         interactive window (needs the `window` feature): arrows = Up/Down, P = Power, Esc = quit;
                   in a book hold an arrow to jump a chapter; the mouse is the finger on the touch screen
  --web PORT       after the script, serve the card over HTTP on 127.0.0.1:PORT until stopped,
                   the reader kept as the script left it (its memory with the server's, as on
                   the device); it asks for the access code it prints, as the reader does
  --web-code CODE  the access code of --web instead of a random one (for scripts)
  --mdns PORT      with --web, the reader's mDNS responder on 127.0.0.1:PORT advertising
                   paperust.local and the web server; loopback has no group, so it answers
                   unicast (legacy) queries such as `dig @127.0.0.1 -p PORT paperust.local`
  --remote PORT    run the remote image instead of a script: the remote API and its page on
                   http://127.0.0.1:PORT/ (0: any free port), on real time, until stopped
                   (docs/REMOTE.md); the access code is in remote.txt on the card
  --remote-mode M  remote (the reader) or display (frames sent by a client), instead of the
                   mode in remote.txt
  --remote-code C  the access code of --remote instead of the one in remote.txt
  --cable          run the test image instead of a script: requests on the standard input, answers
                   on the standard output, as over the USB cable of a device (docs/CABLE.md)
  --image-version V  the version --cable shows, to compare its frames with a device's";

fn parse_args() -> Result<Args, String> {
    let mut parsed = Args {
        board: Board::X4Pro,
        out: PathBuf::from("out/sim"),
        sd: PathBuf::from("out/sdcard"),
        script: Vec::new(),
        window: false,
        layout_thread: false,
        web: None,
        web_code: None,
        mdns: None,
        plugged: None,
        ntp: Vec::new(),
        updates: Vec::new(),
        remote: None,
        remote_mode: None,
        remote_code: None,
        cable: false,
        image_version: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--board" => {
                let name = value("--board")?;
                parsed.board = Board::from_name(&name).ok_or(format!("unknown board: {name}"))?;
            }
            "--out" => parsed.out = PathBuf::from(value("--out")?),
            "--sd" => parsed.sd = PathBuf::from(value("--sd")?),
            "--script" => parsed.script = script::parse(&value("--script")?)?,
            "--plugged" => {
                let utc = value("--plugged")?;
                parsed.plugged = Some(utc.parse().map_err(|_| format!("--plugged needs UTC seconds, not {utc}"))?);
            }
            "--window" => parsed.window = true,
            "--cable" => parsed.cable = true,
            "--image-version" => parsed.image_version = Some(value("--image-version")?),
            "--layout-thread" => parsed.layout_thread = true,
            "--ntp" => parsed.ntp.push(value("--ntp")?),
            "--updates" => parsed.updates.push(value("--updates")?),
            "--web" => {
                let port = value("--web")?;
                parsed.web = Some(port.parse().map_err(|_| format!("not a port: {port}"))?);
            }
            "--web-code" => {
                let code = value("--web-code")?;
                if code.is_empty() || !code.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                    return Err(format!("--web-code needs letters and digits, not {code:?}"));
                }
                parsed.web_code = Some(code);
            }
            "--mdns" => {
                let port = value("--mdns")?;
                parsed.mdns = Some(port.parse().map_err(|_| format!("not a port: {port}"))?);
            }
            "--remote" => {
                let port = value("--remote")?;
                parsed.remote = Some(port.parse().map_err(|_| format!("not a port: {port}"))?);
            }
            "--remote-mode" => {
                let mode = value("--remote-mode")?;
                parsed.remote_mode = Some(
                    Mode::parse(mode.as_bytes()).ok_or(format!("--remote-mode is remote or display, not {mode}"))?,
                );
            }
            "--remote-code" => {
                let code = value("--remote-code")?;
                if !(4..=32).contains(&code.len()) || !code.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                    return Err(format!("--remote-code needs 4 to 32 letters and digits, not {code:?}"));
                }
                parsed.remote_code = Some(code.to_ascii_uppercase());
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if parsed.mdns.is_some() && parsed.web.is_none() {
        return Err("--mdns advertises the web server: it needs --web".into());
    }
    if parsed.remote.is_some() && (parsed.window || parsed.web.is_some() || !parsed.script.is_empty()) {
        return Err("--remote runs alone: without --script, --web and --window".into());
    }
    if parsed.cable && (parsed.window || parsed.web.is_some() || parsed.remote.is_some() || !parsed.script.is_empty()) {
        return Err("--cable runs alone: without --script, --web, --remote and --window".into());
    }
    Ok(parsed)
}

/// Runs the script; returns the device as it left it.
fn run_headless(args: &Args) -> Result<Device, String> {
    let mut device = Device::new_at(args.board, &args.sd, 0, args.layout_thread);
    device.set_ntp_servers(args.ntp.clone());
    device.set_update_sources(args.updates.clone());
    if let Some(utc) = args.plugged {
        device.set_wall_clock(utc, true);
    }
    std::fs::create_dir_all(&args.out).map_err(|error| format!("cannot create {}: {error}", args.out.display()))?;
    let write = |status: &str, pgm: &[u8], index: usize| -> Result<(), String> {
        let path = args.out.join(format!("{}-{index:02}.pgm", args.board.name()));
        std::fs::write(&path, pgm).map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        println!("frame {index}: {status} -> {}", path.display());
        Ok(())
    };
    // The frames an event showed on the way, such as the progress of long work, then the last.
    let mut frames = 0;
    let mut save = |device: &mut Device, last: bool| -> Result<(), String> {
        for (status, pgm) in device.take_passed() {
            write(&status, &pgm, frames)?;
            frames += 1;
        }
        if last {
            write(&device.status(), &device.shown_pgm(), frames)?;
            frames += 1;
        }
        Ok(())
    };

    save(&mut device, true)?;
    let mut clock = 0;
    for step in &args.script {
        if let Step::Wait(seconds) = *step {
            clock += seconds * 1000;
            // The time passed may put the device to sleep.
            let changed = device.set_clock(clock);
            save(&mut device, changed)?;
            continue;
        }
        clock += STEP_MS;
        let ticked = device.set_clock(clock);
        let changed = ticked
            | match *step {
                Step::Wait(_) => false,
                Step::Unplug => {
                    device.unplug();
                    device.set_clock(clock)
                }
                Step::Input(event) => device.handle(event),
                Step::Tap(x, y) => match device.touch_event((x, y), None) {
                    Some(event) => device.handle(event),
                    None => return Err(format!("tap:{x}:{y} is off the screen")),
                },
                Step::Swipe(dx, dy) => device.swipe_event(dx, dy).is_some_and(|event| device.handle(event)),
                Step::Idle => {
                    while device.idle() {}
                    // The firmware looks at the auto-sleep in the next pass, as the layout ends.
                    device.set_clock(clock)
                }
                Step::Restart => {
                    // The old device goes first, as on a reboot: its open files close (FAT
                    // refuses to open the page file for writing while it is open).
                    drop(device);
                    device = Device::new_at(args.board, &args.sd, clock, args.layout_thread);
                    device.set_ntp_servers(args.ntp.clone());
                    device.set_update_sources(args.updates.clone());
                    if let Some(utc) = args.plugged {
                        device.set_wall_clock(utc, true);
                    }
                    true
                }
            };
        save(&mut device, changed)?;
    }
    Ok(device)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };

    // What interrupted receives left on the card goes before anything receives again.
    paperust_net::card::sweep(&args.sd);
    let result = if args.cable {
        cable::run(&args)
    } else if let Some(port) = args.remote {
        let options = remote::Options {
            board: args.board,
            sd: &args.sd,
            port,
            mode: args.remote_mode,
            code: args.remote_code.clone(),
        };
        remote::run(&options)
    } else if args.window {
        #[cfg(feature = "window")]
        {
            let layout_thread = args.layout_thread || args.board.profile() == paperust_platform::Profile::Full;
            let mut device = Device::new_at(args.board, &args.sd, 0, layout_thread);
            device.set_ntp_servers(args.ntp.clone());
            device.set_update_sources(args.updates.clone());
            window::run(device)
        }
        #[cfg(not(feature = "window"))]
        {
            Err("this build has no window support; rebuild with `--features window`".to_string())
        }
    } else {
        // The device stays while the card is served: the heap of `just heap` holds both.
        run_headless(&args).and_then(|device| match args.web {
            Some(port) => {
                web::run(args.board, &args.sd, port, args.web_code.as_deref(), device.open_book_path(), args.mdns)
            }
            None => Ok(()),
        })
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
