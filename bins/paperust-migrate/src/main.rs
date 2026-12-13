//! `paperust-migrate --sd DIR [--dry-run]`: moves the data of the C++ firmware on a card
//! (`/.papyrix`) to Paperust (`/.config/paperust`). The C++ files are only read; Paperust files
//! that already exist are kept.

use std::path::PathBuf;
use std::process::ExitCode;

use paperust_app::migrate::{self, Outcome};

const USAGE: &str = "usage: paperust-migrate --sd DIR [--dry-run]
  --sd DIR     the SD card (its root folder, e.g. /Volumes/SDCARD)
  --dry-run    only tell what would be moved";

fn main() -> ExitCode {
    let mut sd = None;
    let mut dry_run = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--sd" => sd = args.next().map(PathBuf::from),
            "--dry-run" => dry_run = true,
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(sd) = sd else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if !sd.join(migrate::CPP_DIR).is_dir() {
        eprintln!("{}: no {} folder, nothing to move", sd.display(), migrate::CPP_DIR);
        return ExitCode::from(1);
    }
    let mut failed = false;
    for step in migrate::migrate(&sd, dry_run) {
        let what = match step.outcome {
            Outcome::Absent => "not on the card".to_string(),
            Outcome::Moved(count) if dry_run => format!("would move {count} entries to {}", step.target),
            Outcome::Moved(count) => format!("moved {count} entries to {}", step.target),
            Outcome::Kept => format!("{} exists, kept", step.target),
            Outcome::Unreadable => {
                failed = true;
                "damaged, not moved".to_string()
            }
            Outcome::WriteFailed => {
                failed = true;
                format!("cannot write {}", step.target)
            }
        };
        println!("{}: {what}", step.source);
    }
    if failed { ExitCode::from(1) } else { ExitCode::SUCCESS }
}
