//! PC simulator. Headless for now: draws the bring-up screen for a board and writes it as PGM.

use std::path::PathBuf;
use std::process::ExitCode;

use papyrust_app::bringup;
use papyrust_fonts::builtin;
use papyrust_gfx::Renderer;
use papyrust_platform::{Board, Framebuffer, testcard};

struct Args {
    board: Board,
    out: PathBuf,
    sd: Option<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let mut parsed = Args { board: Board::X4Pro, out: PathBuf::from("out/sim"), sd: None };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--board" => {
                let name = args.next().ok_or("--board needs a value")?;
                parsed.board = Board::from_name(&name).ok_or(format!("unknown board: {name}"))?;
            }
            "--out" => parsed.out = PathBuf::from(args.next().ok_or("--out needs a value")?),
            "--sd" => parsed.sd = Some(PathBuf::from(args.next().ok_or("--sd needs a value")?)),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(parsed)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}\nusage: papyrust-sim [--board x4pro|x4|x3] [--sd DIR] [--out DIR]");
            return ExitCode::from(2);
        }
    };

    let (width, height) = args.board.panel_size();
    let mut renderer = Renderer::new(Framebuffer::new(width, height));
    for (id, family) in builtin::families() {
        renderer.insert_font(*id, *family);
    }

    // With an SD card directory: the bring-up screen of the firmware. Without: the test card.
    let name = match &args.sd {
        Some(sd) => {
            bringup::draw(&mut renderer, sd, &format!("simulator, {}", args.board.name()));
            "bringup"
        }
        None => {
            testcard::draw(renderer.framebuffer_mut());
            "test-card"
        }
    };

    let path = args.out.join(format!("{}-{name}.pgm", args.board.name()));
    let written = std::fs::create_dir_all(&args.out).and_then(|()| std::fs::write(&path, renderer.to_pgm()));
    if let Err(error) = written {
        eprintln!("cannot write {}: {error}", path.display());
        return ExitCode::FAILURE;
    }
    println!(
        "{}: {}x{} logical -> {}",
        args.board.name(),
        renderer.screen_width(),
        renderer.screen_height(),
        path.display()
    );
    ExitCode::SUCCESS
}
