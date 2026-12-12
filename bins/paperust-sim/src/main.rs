//! PC simulator: runs the application of the firmware against a directory that stands in for
//! the SD card.
//!
//! Headless by default: applies a script of button events and writes every shown frame as PGM.
//! With the `window` feature and `--window` it opens a window and maps keys to buttons.

mod device;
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
    /// Give the application idle time until it has no background work left.
    Idle,
    /// Restart the device, as a wake from deep sleep does.
    Restart,
}

struct Args {
    board: Board,
    out: PathBuf,
    sd: PathBuf,
    script: Vec<Step>,
    window: bool,
}

const USAGE: &str = "usage: paperust-sim [--board x4pro|x4|x3] [--sd DIR] [--out DIR] [--script EVENTS] [--window]
  --sd DIR         directory used as the SD card (default: out/sdcard)
  --script STEPS   comma-separated steps: up, down, power (short presses), up-hold, down-hold,
                   power-hold (long presses),
                   idle (run background work to the end), restart (as after deep sleep)
  --window         interactive window (needs the `window` feature): arrows = Up/Down, P = Power, Esc = quit;
                   in a book hold an arrow to jump a chapter";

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
            "up" => (Button::Up, false),
            "down" => (Button::Down, false),
            "up-hold" => (Button::Up, true),
            "down-hold" => (Button::Down, true),
            "power" => (Button::Power, false),
            "power-hold" => (Button::Power, true),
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
            "--window" => parsed.window = true,
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(parsed)
}

fn run_headless(args: &Args) -> Result<(), String> {
    let mut device = Device::new(args.board, &args.sd);
    std::fs::create_dir_all(&args.out).map_err(|error| format!("cannot create {}: {error}", args.out.display()))?;
    let save = |device: &Device, index: usize| -> Result<(), String> {
        let path = args.out.join(format!("{}-{index:02}.pgm", args.board.name()));
        std::fs::write(&path, device.shown_pgm())
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        println!("frame {index}: {} -> {}", device.status(), path.display());
        Ok(())
    };

    let mut frames = 0;
    save(&device, frames)?;
    for step in &args.script {
        let changed = match *step {
            Step::Input(event) => device.handle(event),
            Step::Idle => {
                while device.idle() {}
                false
            }
            Step::Restart => {
                device = Device::new(args.board, &args.sd);
                true
            }
        };
        if changed {
            frames += 1;
            save(&device, frames)?;
        }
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

    let result = if args.window {
        #[cfg(feature = "window")]
        {
            window::run(Device::new(args.board, &args.sd))
        }
        #[cfg(not(feature = "window"))]
        {
            Err("this build has no window support; rebuild with `--features window`".to_string())
        }
    } else {
        run_headless(&args)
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
    }
}
