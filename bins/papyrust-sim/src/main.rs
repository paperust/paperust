//! PC simulator. Phase 0: headless only, renders a test card for a board and writes it as PGM.

use std::path::PathBuf;
use std::process::ExitCode;

use papyrust_platform::{Board, Color, Display, Framebuffer, RefreshMode};

/// Display that keeps the last refreshed frame in memory.
struct HeadlessDisplay {
    framebuffer: Framebuffer,
    shown: Option<Framebuffer>,
    refreshes: u32,
}

impl HeadlessDisplay {
    fn new(board: Board) -> Self {
        let (width, height) = board.panel_size();
        Self { framebuffer: Framebuffer::new(width, height), shown: None, refreshes: 0 }
    }
}

impl Display for HeadlessDisplay {
    type Error = std::convert::Infallible;

    fn framebuffer(&mut self) -> &mut Framebuffer {
        &mut self.framebuffer
    }

    fn refresh(&mut self, _mode: RefreshMode) -> Result<(), Self::Error> {
        self.shown = Some(self.framebuffer.clone());
        self.refreshes += 1;
        Ok(())
    }
}

/// Border, diagonals and a checkerboard block: enough to see orientation and bit order.
fn draw_test_card(fb: &mut Framebuffer) {
    let (w, h) = (i32::from(fb.width()), i32::from(fb.height()));
    fb.clear(Color::White);
    for x in 0..w {
        fb.set(x, 0, Color::Black);
        fb.set(x, h - 1, Color::Black);
        fb.set(x, x * h / w, Color::Black);
        fb.set(x, h - 1 - x * h / w, Color::Black);
    }
    for y in 0..h {
        fb.set(0, y, Color::Black);
        fb.set(w - 1, y, Color::Black);
    }
    for y in 16..80 {
        for x in 16..80 {
            if (x / 8 + y / 8) % 2 == 0 {
                fb.set(x, y, Color::Black);
            }
        }
    }
}

struct Args {
    board: Board,
    out: PathBuf,
}

fn parse_args() -> Result<Args, String> {
    let mut board = Board::X4Pro;
    let mut out = PathBuf::from("out/sim");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--board" => {
                let name = args.next().ok_or("--board needs a value")?;
                board = Board::from_name(&name).ok_or(format!("unknown board: {name}"))?;
            }
            "--out" => out = PathBuf::from(args.next().ok_or("--out needs a value")?),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(Args { board, out })
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}\nusage: papyrust-sim [--board x4pro|x4|x3] [--out DIR]");
            return ExitCode::from(2);
        }
    };

    let mut display = HeadlessDisplay::new(args.board);
    draw_test_card(display.framebuffer());
    let Ok(()) = display.refresh(RefreshMode::Full);

    let frame = display.shown.as_ref().expect("refresh stores a frame");
    let path = args.out.join(format!("{}-test-card.pgm", args.board.name()));
    let written = std::fs::create_dir_all(&args.out).and_then(|()| std::fs::write(&path, frame.to_pgm()));
    if let Err(error) = written {
        eprintln!("cannot write {}: {error}", path.display());
        return ExitCode::FAILURE;
    }
    println!(
        "{}: {}x{}, {} refresh(es) -> {}",
        args.board.name(),
        frame.width(),
        frame.height(),
        display.refreshes,
        path.display()
    );
    ExitCode::SUCCESS
}
