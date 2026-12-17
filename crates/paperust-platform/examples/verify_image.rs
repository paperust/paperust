//! Checks an application image as the updater of a board does:
//! `cargo run -p paperust-platform --example verify_image -- x4pro out/fw/paperust-x4pro-remote.bin`.
//! The rules are those of any image for the board, normal or remote, so a pass means that both
//! install it (docs/REMOTE.md, 5.1).

use std::fs::File;
use std::process::ExitCode;

use paperust_platform::Board;
use paperust_platform::firmware::{ImageRules, verify_image};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [board, path] = args.as_slice() else {
        eprintln!("usage: verify_image BOARD IMAGE (BOARD: x4pro, x4 or x3)");
        return ExitCode::from(2);
    };
    let Some(board) = Board::from_name(board) else {
        eprintln!("unknown board {board}");
        return ExitCode::from(2);
    };
    let tag = format!("PAPYRIX-BOARD-V1:{};", board.firmware_tag());
    let Some(rules) = ImageRules::for_board(board, tag.as_bytes()) else {
        eprintln!("no rules for {}", board.name());
        return ExitCode::from(2);
    };
    let checked = File::open(path)
        .and_then(|file| Ok((file.metadata()?.len(), file)))
        .map(|(len, file)| verify_image(std::io::BufReader::new(file), len, &rules));
    match checked {
        Ok(Ok(info)) => {
            println!("{path}: accepted for {}: {:?}", board.name(), info.firmware);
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
