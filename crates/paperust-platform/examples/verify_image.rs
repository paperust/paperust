//! Checks an application image as the updater of a board does:
//! `cargo run -p paperust-platform --features dev-key --example verify_image -- x4pro out/fw/paperust-x4pro-remote.bin`.
//! The rules are those of any image for the board, normal or remote, so a pass means that both
//! install it (docs/REMOTE.md, 5.1). The keys are those of the build: the release keys, and the
//! development key with `--features dev-key`. `--card` takes the rules of the update from the
//! card, which let an unsigned PapyriX image in.

use std::fs::File;
use std::process::ExitCode;

use paperust_platform::Board;
use paperust_platform::firmware::{ImageRules, verify_image};

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let card = args.first().is_some_and(|arg| arg == "--card");
    if card {
        args.remove(0);
    }
    let [board, path] = args.as_slice() else {
        eprintln!("usage: verify_image [--card] BOARD IMAGE (BOARD: x4pro, x4 or x3)");
        return ExitCode::from(2);
    };
    let Some(board) = Board::from_name(board) else {
        eprintln!("unknown board {board}");
        return ExitCode::from(2);
    };
    let tag = format!("PAPYRIX-BOARD-V1:{};", board.firmware_tag());
    let Some(mut rules) = ImageRules::for_board(board, tag.as_bytes()) else {
        eprintln!("no rules for {}", board.name());
        return ExitCode::from(2);
    };
    if card {
        rules = rules.allowing_unsigned_foreign();
    }
    let checked = File::open(path)
        .and_then(|file| Ok((file.metadata()?.len(), file)))
        .map(|(len, file)| verify_image(std::io::BufReader::new(file), len, &rules));
    match checked {
        Ok(Ok(info)) => {
            let signed = info.signed_by.map_or("unsigned".to_string(), |key| format!("signed by {key}"));
            println!("{path}: accepted for {}: {:?}, {signed}", board.name(), info.firmware);
            ExitCode::SUCCESS
        }
        Ok(Err(error)) => {
            println!("{path}: refused for {}: {error:?}", board.name());
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("{path}: {error}");
            ExitCode::from(2)
        }
    }
}
