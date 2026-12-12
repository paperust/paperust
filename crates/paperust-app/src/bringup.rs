//! Bring-up screen: shows a text file from the SD card, or the card's root listing.
//!
//! It exercises the whole path on both targets: `std::fs` on the card, fonts, text drawing and
//! the panel refresh.

use std::path::{Path, PathBuf};

use paperust_fonts::{Style, builtin};
use paperust_gfx::Renderer;
use paperust_platform::{Button, Color, InputEvent, RefreshMode};

/// File shown instead of the listing when it exists in the card root.
pub const TEXT_FILE: &str = "paperust.txt";

const MARGIN: i32 = 12;

/// Splits text into lines that fit `max_width`, breaking at spaces. A word wider than the line
/// stays on its own line and is clipped by the screen.
pub fn wrap(renderer: &Renderer, font: i32, text: &str, max_width: i32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && renderer.text_width(font, &candidate, Style::Regular) > max_width {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = candidate;
            }
        }
        lines.push(line);
    }
    lines
}

/// Text for the screen: the contents of [`TEXT_FILE`], or the sorted root listing.
fn content(sd_root: &Path) -> (String, String) {
    if let Ok(bytes) = std::fs::read(sd_root.join(TEXT_FILE)) {
        return (TEXT_FILE.to_string(), String::from_utf8_lossy(&bytes).into_owned());
    }
    let title = "SD card".to_string();
    let Ok(entries) = std::fs::read_dir(sd_root) else {
        return (title, "The SD card is not available.".to_string());
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.metadata().is_ok_and(|meta| meta.is_dir()) { format!("{name}/") } else { name }
        })
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort();
    (title, names.join("\n"))
}

/// Draws the bring-up screen into the renderer's framebuffer.
pub fn draw(renderer: &mut Renderer, sd_root: &Path, footer: &str) {
    let (title, text) = content(sd_root);
    renderer.clear_screen(Color::White);

    let mut y = MARGIN;
    renderer.draw_text(builtin::UI, MARGIN, y, format!("Paperust: {title}"), true, Style::Bold);
    y += renderer.line_height(builtin::UI) + 4;
    for x in MARGIN..renderer.screen_width() - MARGIN {
        renderer.draw_pixel(x, y, Color::Black);
    }
    y += 8;

    let font = builtin::READER_SMALL;
    let footer_height = renderer.line_height(builtin::SMALL) + MARGIN;
    let width = renderer.screen_width() - 2 * MARGIN;
    for line in wrap(renderer, font, &text, width) {
        if y + renderer.line_height(font) > renderer.screen_height() - footer_height {
            break;
        }
        renderer.draw_text(font, MARGIN, y, &line, true, Style::Regular);
        y += renderer.line_height(font);
    }

    let footer_y = renderer.screen_height() - footer_height;
    renderer.draw_text(builtin::SMALL, MARGIN, footer_y, footer, true, Style::Regular);
}

/// Draws a short centred message, for example before the device goes to sleep.
pub fn draw_message(renderer: &mut Renderer, title: &str, hint: &str) {
    renderer.clear_screen(Color::White);
    let center = |renderer: &Renderer, font: i32, text: &str, style: Style| {
        (renderer.screen_width() - renderer.text_width(font, text, style)) / 2
    };
    let y = renderer.screen_height() / 2 - renderer.line_height(builtin::READER_LARGE);
    let x = center(renderer, builtin::READER_LARGE, title, Style::Bold);
    renderer.draw_text(builtin::READER_LARGE, x, y, title, true, Style::Bold);
    let x = center(renderer, builtin::UI, hint, Style::Regular);
    renderer.draw_text(builtin::UI, x, y + renderer.line_height(builtin::READER_LARGE) + 8, hint, true, Style::Regular);
}

/// What the platform must do after the app handled an event. The frame to show is in the
/// renderer's framebuffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    /// Send the framebuffer to the panel.
    Refresh(RefreshMode),
    /// Show the framebuffer (the sleep screen), then power down until the power button wakes
    /// the device.
    Sleep,
}

/// The bring-up application: one screen and three buttons. The simulator and the firmware run
/// it with the same events.
///
/// Up inverts the screen with a fast refresh, Down repeats the frame with a half refresh, a
/// short Power press redraws the screen with a full refresh, a long Power press goes to sleep.
pub struct BringupApp {
    sd_root: PathBuf,
    footer: String,
}

impl BringupApp {
    pub fn new(sd_root: impl Into<PathBuf>, footer: impl Into<String>) -> Self {
        Self { sd_root: sd_root.into(), footer: footer.into() }
    }

    /// Draws the first screen.
    pub fn start(&mut self, renderer: &mut Renderer) -> Action {
        draw(renderer, &self.sd_root, &self.footer);
        Action::Refresh(RefreshMode::Full)
    }

    pub fn handle(&mut self, renderer: &mut Renderer, event: InputEvent) -> Action {
        match event {
            InputEvent::Press(Button::Up) => {
                renderer.framebuffer_mut().invert();
                Action::Refresh(RefreshMode::Fast)
            }
            InputEvent::Press(Button::Down) => Action::Refresh(RefreshMode::Half),
            InputEvent::Release { button: Button::Power, long: false } => self.start(renderer),
            InputEvent::LongPress(Button::Power) => {
                draw_message(renderer, "Sleeping", "Hold Power to wake");
                Action::Sleep
            }
            _ => Action::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paperust_platform::Framebuffer;

    fn renderer() -> Renderer<'static> {
        let mut renderer = Renderer::new(Framebuffer::new(800, 480));
        for (id, family) in builtin::families() {
            renderer.insert_font(*id, *family);
        }
        renderer
    }

    #[test]
    fn wrapped_lines_fit_the_width() {
        let renderer = renderer();
        let text = "Съешь же ещё этих мягких французских булок, да выпей чаю. ".repeat(6);
        let lines = wrap(&renderer, builtin::READER_SMALL, &text, 456);
        assert!(lines.len() > 3);
        for line in &lines {
            assert!(renderer.text_width(builtin::READER_SMALL, line, Style::Regular) <= 456, "too wide: {line}");
        }
        assert_eq!(lines.join(" ").split_whitespace().count(), text.split_whitespace().count());
    }

    #[test]
    fn buttons_map_to_actions() {
        let root = std::env::temp_dir().join(format!("paperust-app-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut renderer = renderer();
        let mut app = BringupApp::new(&root, "test");
        assert_eq!(app.start(&mut renderer), Action::Refresh(RefreshMode::Full));
        let first = renderer.framebuffer().clone();

        assert_eq!(app.handle(&mut renderer, InputEvent::Press(Button::Up)), Action::Refresh(RefreshMode::Fast));
        assert_ne!(renderer.framebuffer(), &first, "Up inverts the frame");
        assert_eq!(app.handle(&mut renderer, InputEvent::Press(Button::Down)), Action::Refresh(RefreshMode::Half));
        // Power acts on release, so that a long press does not also redraw.
        assert_eq!(app.handle(&mut renderer, InputEvent::Press(Button::Power)), Action::None);
        let release = InputEvent::Release { button: Button::Power, long: false };
        assert_eq!(app.handle(&mut renderer, release), Action::Refresh(RefreshMode::Full));
        assert_eq!(renderer.framebuffer(), &first, "a short Power press redraws the first screen");

        assert_eq!(app.handle(&mut renderer, InputEvent::LongPress(Button::Power)), Action::Sleep);
        let release = InputEvent::Release { button: Button::Power, long: true };
        assert_eq!(app.handle(&mut renderer, release), Action::None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn empty_lines_are_kept() {
        let renderer = renderer();
        assert_eq!(wrap(&renderer, builtin::UI, "a\n\nb", 400), ["a", "", "b"]);
    }

    #[test]
    fn draws_the_listing_when_there_is_no_text_file() {
        let root = std::env::temp_dir().join(format!("paperust-bringup-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Книги")).unwrap();
        std::fs::write(root.join("book.epub"), b"x").unwrap();
        let (title, text) = content(&root);
        assert_eq!(title, "SD card");
        assert_eq!(text, "book.epub\nКниги/");

        let mut renderer = renderer();
        draw(&mut renderer, &root, "test");
        let ink = renderer.framebuffer().as_bytes().iter().filter(|byte| **byte != 0xFF).count();
        assert!(ink > 200, "the screen is almost empty: {ink} bytes with ink");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
