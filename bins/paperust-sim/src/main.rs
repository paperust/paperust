//! PC simulator: runs the application of the firmware against a directory that stands in for
//! the SD card.
//!
//! Headless by default: applies a script of button and touch events and writes every shown
//! frame as PGM. With the `window` feature and `--window` it opens a window, maps keys to
//! buttons and the mouse to the touch screen.

mod device;
mod web;
#[cfg(feature = "window")]
mod window;

use std::path::PathBuf;
use std::process::ExitCode;

use paperust_platform::{Board, Button, InputEvent};

use crate::device::Device;

/// One step of a headless script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Input(InputEvent),
    /// A tap at a point of the screen, in screen coordinates.
    Tap(i32, i32),
    /// A swipe across the middle of the screen in a direction: (1, 0) is to the right.
    Swipe(i32, i32),
    /// Give the application idle time until it has no background work left.
    Idle,
    /// Restart the device, as a wake from deep sleep does.
    Restart,
    /// Let this many seconds pass.
    Wait(u64),
    /// Disconnect external power.
    Unplug,
}

/// Simulated time between two steps of a script, so that reading takes time.
const STEP_MS: u64 = 1000;

struct Args {
    board: Board,
    out: PathBuf,
    sd: PathBuf,
    script: Vec<Step>,
    window: bool,
    web: Option<u16>,
    /// The access code of the web server; a random one when not given.
    web_code: Option<String>,
    /// UTC seconds at the start, with external power connected.
    plugged: Option<i64>,
    /// The NTP servers of a time sync.
    ntp: Vec<String>,
}

const USAGE: &str =
    "usage: paperust-sim [--board x4pro|x4|x3] [--sd DIR] [--out DIR] [--script EVENTS] [--plugged UTC] [--ntp SERVER] [--window] [--web PORT] [--web-code CODE]
  --sd DIR         directory used as the SD card (default: out/sdcard)
  --script STEPS   comma-separated steps: up, down, power (short presses), up-hold, down-hold,
                   power-hold (long presses), up-repeat:N, down-repeat:N (held for N repeats),
                   tap:X:Y (a tap at a point of the screen),
                   swipe-left, swipe-right, swipe-up, swipe-down,
                   idle (run background work to the end), restart (as after deep sleep),
                   wait:S (S seconds pass, with the auto-sleep; every other step takes one second),
                   unplug (external power goes away)
  --plugged UTC    external power connected, the time of day UTC seconds at the start:
                   sleep shows the clock
  --ntp SERVER     an NTP server a time sync asks for real (repeatable); without one it fails
  --window         interactive window (needs the `window` feature): arrows = Up/Down, P = Power, Esc = quit;
                   in a book hold an arrow to jump a chapter; the mouse is the finger on the touch screen
  --web PORT       after the script, serve the card over HTTP on 127.0.0.1:PORT until stopped;
                   it asks for the access code it prints, as the reader does
  --web-code CODE  the access code of --web instead of a random one (for scripts)";

fn parse_script(script: &str) -> Result<Vec<Step>, String> {
    let mut events = Vec::new();
    for step in script.split(',').map(str::trim).filter(|step| !step.is_empty()) {
        let (button, long) = match step {
            "idle" => {
                events.push(Step::Idle);
                continue;
            }
            "restart" => {
                events.push(Step::Restart);
                continue;
            }
            "swipe-left" => {
                events.push(Step::Swipe(-1, 0));
                continue;
            }
            "swipe-right" => {
                events.push(Step::Swipe(1, 0));
                continue;
            }
            "swipe-up" => {
                events.push(Step::Swipe(0, -1));
                continue;
            }
            "swipe-down" => {
                events.push(Step::Swipe(0, 1));
                continue;
            }
            wait if wait.starts_with("wait:") => {
                let seconds =
                    wait["wait:".len()..].parse().map_err(|_| format!("a wait is written wait:S, not {wait}"))?;
                events.push(Step::Wait(seconds));
                continue;
            }
            repeat if repeat.starts_with("up-repeat:") || repeat.starts_with("down-repeat:") => {
                let (name, count) = repeat.split_once(':').unwrap_or_default();
                let button = if name == "up-repeat" { Button::Up } else { Button::Down };
                let Ok(count) = count.parse::<u32>() else {
                    return Err(format!("a repeat is written {name}:N, not {repeat}"));
                };
                events.push(Step::Input(InputEvent::Press(button)));
                events.push(Step::Input(InputEvent::LongPress(button)));
                events.extend((0..count).map(|_| Step::Input(InputEvent::Repeat(button))));
                events.push(Step::Input(InputEvent::Release { button, long: true }));
                continue;
            }
            tap if tap.starts_with("tap:") => {
                let mut numbers = tap[4..].split(':').map(str::parse::<i32>);
                match (numbers.next(), numbers.next(), numbers.next()) {
                    (Some(Ok(x)), Some(Ok(y)), None) => events.push(Step::Tap(x, y)),
                    _ => return Err(format!("a tap is written tap:X:Y, not {tap}")),
                }
                continue;
            }
            "up" => (Button::Up, false),
            "down" => (Button::Down, false),
            "up-hold" => (Button::Up, true),
            "down-hold" => (Button::Down, true),
            "power" => (Button::Power, false),
            "power-hold" => (Button::Power, true),
            "unplug" => {
                events.push(Step::Unplug);
                continue;
            }
            other => return Err(format!("unknown script step: {other}")),
        };
        events.push(Step::Input(InputEvent::Press(button)));
        if long {
            events.push(Step::Input(InputEvent::LongPress(button)));
        }
        events.push(Step::Input(InputEvent::Release { button, long }));
    }
    Ok(events)
}

fn parse_args() -> Result<Args, String> {
    let mut parsed = Args {
        board: Board::X4Pro,
        out: PathBuf::from("out/sim"),
        sd: PathBuf::from("out/sdcard"),
        script: Vec::new(),
        window: false,
        web: None,
        web_code: None,
        plugged: None,
        ntp: Vec::new(),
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
            "--script" => parsed.script = parse_script(&value("--script")?)?,
            "--plugged" => {
                let utc = value("--plugged")?;
                parsed.plugged = Some(utc.parse().map_err(|_| format!("--plugged needs UTC seconds, not {utc}"))?);
            }
            "--window" => parsed.window = true,
            "--ntp" => parsed.ntp.push(value("--ntp")?),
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
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(parsed)
}

fn run_headless(args: &Args) -> Result<(), String> {
    let mut device = Device::new(args.board, &args.sd);
    device.set_ntp_servers(args.ntp.clone());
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
                    device = Device::new_at(args.board, &args.sd, clock);
                    device.set_ntp_servers(args.ntp.clone());
                    if let Some(utc) = args.plugged {
                        device.set_wall_clock(utc, true);
                    }
                    true
                }
            };
        save(&mut device, changed)?;
    }
    Ok(())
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
    let result = if args.window {
        #[cfg(feature = "window")]
        {
            let mut device = Device::new(args.board, &args.sd);
            device.set_ntp_servers(args.ntp.clone());
            window::run(device)
        }
        #[cfg(not(feature = "window"))]
        {
            Err("this build has no window support; rebuild with `--features window`".to_string())
        }
    } else {
        run_headless(&args).and_then(|()| match args.web {
            Some(port) => web::run(&args.sd, port, args.web_code.as_deref()),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_expands_to_button_events() {
        let events = parse_script("up, power-hold, idle, restart").unwrap();
        assert_eq!(
            events,
            [
                Step::Input(InputEvent::Press(Button::Up)),
                Step::Input(InputEvent::Release { button: Button::Up, long: false }),
                Step::Input(InputEvent::Press(Button::Power)),
                Step::Input(InputEvent::LongPress(Button::Power)),
                Step::Input(InputEvent::Release { button: Button::Power, long: true }),
                Step::Idle,
                Step::Restart,
            ]
        );
        assert!(parse_script("jump").is_err());
        assert_eq!(
            parse_script("tap:10:700, swipe-left, swipe-down").unwrap(),
            [Step::Tap(10, 700), Step::Swipe(-1, 0), Step::Swipe(0, 1)]
        );
        let down = |event| Step::Input(event);
        assert_eq!(
            parse_script("down-repeat:2").unwrap(),
            [
                down(InputEvent::Press(Button::Down)),
                down(InputEvent::LongPress(Button::Down)),
                down(InputEvent::Repeat(Button::Down)),
                down(InputEvent::Repeat(Button::Down)),
                down(InputEvent::Release { button: Button::Down, long: true }),
            ]
        );
        assert!(parse_script("up-repeat:x").is_err());
        assert!(parse_script("tap:10").is_err());
        assert!(parse_script("tap:10:x").is_err());
        assert!(parse_script("tap:1:2:3").is_err());
    }
}
