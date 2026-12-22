//! Sheets over a screen: the frame of a modal control ([`ModalFrame`]), a list of values to
//! pick one from ([`Picker`]) and a level set with `−` and `+` ([`Stepper`]). The screen under a
//! sheet stays drawn around it; a tap outside the sheet cancels it.

use paperust_fonts::Style;
use paperust_gfx::{Canvas, View};

use crate::list::{ListState, MARGIN, RowSource};
use crate::{Rect, Theme};

/// Width of the border of a sheet.
const BORDER: i32 = 2;
/// The least size of a touch target of a sheet: a button of the touch design (`docs/ui`).
pub const TARGET: i32 = 80;
/// Room between separate targets.
const GAP: i32 = 12;

/// The frame of a sheet: a bordered box across the screen with a title, its content below.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModalFrame {
    /// The whole sheet.
    pub bounds: Rect,
    /// Below the title, inside the border.
    pub content: Rect,
}

impl ModalFrame {
    /// The height of the title of a sheet: from the top of the sheet to its content.
    fn title_height(view: &View, theme: &Theme) -> i32 {
        MARGIN + view.line_height(theme.metrics.ui_font) + 4 + 8
    }

    /// The sheet of content `height` (at most what the screen leaves), centred on the screen;
    /// `full` takes the whole height of the screen but its margins.
    pub fn new(view: &View, theme: &Theme, height: i32, full: bool) -> Self {
        let (width, screen_height) = (view.screen_width(), view.screen_height());
        let title = Self::title_height(view, theme);
        let room = screen_height - MARGIN;
        let total = if full { room } else { (title + height + MARGIN / 2).min(room) };
        let bounds = Rect { x: MARGIN / 2, y: (screen_height - total) / 2, width: width - MARGIN, height: total };
        let content = Rect {
            x: bounds.x + BORDER,
            y: bounds.y + title,
            width: bounds.width - 2 * BORDER,
            height: total - title - MARGIN / 2,
        };
        Self { bounds, content }
    }

    /// The most content a sheet holds: the screen less the title and the margins.
    pub fn max_content(view: &View, theme: &Theme) -> i32 {
        Self::new(view, theme, 0, true).content.height
    }

    /// Clears the sheet and draws its border, its title and the rule under it.
    pub fn draw(&self, renderer: &mut Canvas, theme: &Theme, title: &str) {
        let Rect { x, y, width, height } = self.bounds;
        let ui = theme.metrics.ui_font;
        renderer.fill_rect(x, y, width, height, theme.paper);
        for inset in 0..BORDER {
            renderer.draw_rect(x + inset, y + inset, width - 2 * inset, height - 2 * inset, theme.ink);
        }
        let title = renderer.truncated_text(ui, title, width - 2 * MARGIN, Style::Bold);
        renderer.draw_text(ui, x + MARGIN, y + MARGIN, title, theme.ink_black(), Style::Bold);
        let rule_y = y + MARGIN + renderer.line_height(ui) + 4;
        renderer.fill_rect(x + MARGIN, rule_y, width - 2 * MARGIN, 1, theme.ink);
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.bounds.contains(x, y)
    }

    /// Draws `hint` in the small font at the bottom of the content.
    fn draw_hint(&self, renderer: &mut Canvas, theme: &Theme, hint: &str) {
        let small = theme.metrics.small_font;
        let y = self.content.y + self.content.height - renderer.line_height(small) - MARGIN / 2;
        let hint = renderer.truncated_text(small, hint, self.content.width - 2 * MARGIN, Style::Regular);
        renderer.draw_text(small, self.content.x + MARGIN, y, hint, theme.ink_black(), Style::Regular);
    }

    /// The height of the hint line at the bottom of the content.
    fn hint_height(view: &View, theme: &Theme) -> i32 {
        view.line_height(theme.metrics.small_font) + MARGIN
    }
}

/// Where a tap fell on a picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerHit {
    /// On the value of this row.
    Row(usize),
    /// On the sheet, not on a value.
    Sheet,
    /// Outside the sheet: it cancels.
    Outside,
}

/// A list of values over the screen, one of them marked as the one in use ([`crate::Mark::Check`]
/// of its row), opened on a value. The rows come from a [`RowSource`], as in a list; below them,
/// the sheet may keep room for the screen to draw in (a sample of the value).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picker {
    list: ListState,
    frame: ModalFrame,
}

impl Picker {
    /// A picker opened on the value `selected`.
    pub fn at(selected: usize) -> Self {
        Self { list: ListState::at(selected), frame: ModalFrame::default() }
    }

    /// The value with the focus.
    pub fn selected(&self) -> usize {
        self.list.selected
    }

    /// Moves the focus one value down or up among `count`, wrapping as a list does.
    pub fn step(&mut self, down: bool, count: usize) -> bool {
        self.list.step(down, count)
    }

    /// Moves the focus a sheet of values down or up among `count`; from the last screenful, to
    /// the last or the first value. False if the focus stayed.
    pub fn big_step(&mut self, down: bool, count: usize) -> bool {
        if self.list.page(down) {
            return true;
        }
        let end = if down { count.saturating_sub(1) } else { 0 };
        let moved = end != self.list.selected;
        self.list.selected = end;
        moved
    }

    /// Whether the sheet of `count` values and `extra` pixels below them takes the whole height
    /// of the screen: a long list, refreshed with more care than a small sheet.
    pub fn is_full(view: &View, theme: &Theme, count: usize, extra: i32) -> bool {
        let needed = count as i32 * ListState::row_height(view, theme) + extra + ModalFrame::hint_height(view, theme);
        needed > ModalFrame::max_content(view, theme) * 3 / 4
    }

    /// The value or the part of the sheet under a point, as drawn last.
    pub fn hit(&self, x: i32, y: i32) -> PickerHit {
        if !self.frame.contains(x, y) {
            return PickerHit::Outside;
        }
        match self.list.row_at(y) {
            Some(row) if x >= self.frame.content.x && x < self.frame.content.x + self.frame.content.width => {
                PickerHit::Row(row)
            }
            _ => PickerHit::Sheet,
        }
    }

    /// Draws the sheet over the screen: `title`, the values of `rows` that fit, `extra` pixels
    /// below them and `hint` at the bottom. Returns the room of `extra` pixels below the rows.
    pub fn draw(
        &mut self,
        renderer: &mut Canvas,
        theme: &Theme,
        title: &str,
        rows: &dyn RowSource,
        extra: i32,
        hint: &str,
    ) -> Rect {
        let count = rows.len();
        let row_height = ListState::row_height(renderer, theme);
        let full = Self::is_full(renderer, theme, count, extra);
        let hint_height = ModalFrame::hint_height(renderer, theme);
        let height = count as i32 * row_height + extra + hint_height;
        self.frame = ModalFrame::new(renderer, theme, height, full);
        self.frame.draw(renderer, theme, title);
        let content = self.frame.content;
        let rows_height = (content.height - extra - hint_height).max(row_height);
        let area = Rect { height: rows_height, ..content };
        self.list.draw_rows(renderer, theme, area, rows, "");
        self.frame.draw_hint(renderer, theme, hint);
        let drawn = self.list.visible().min(count) as i32 * row_height;
        Rect { x: content.x, y: content.y + drawn, width: content.width, height: extra }
    }
}

/// What a stepper shows: a level of `segments` steps, `filled` of them on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepperView<'a> {
    pub title: &'a str,
    /// The level as text, between `−` and `+`.
    pub value: &'a str,
    pub filled: usize,
    pub segments: usize,
    /// The button that closes the sheet with the level set.
    pub done: &'a str,
    pub hint: &'a str,
}

/// Where a tap fell on a stepper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepperHit {
    Minus,
    Plus,
    /// On a segment: the level up to it, from 0.
    Segment(usize),
    Done,
    /// On the sheet, not on a target.
    Sheet,
    /// Outside the sheet: it cancels.
    Outside,
}

/// A level set with `−` and `+` or by a tap on a segment of its bar, and closed with a button:
/// the brightness and the warmth of the front light. Its targets are at least [`TARGET`] high.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stepper {
    frame: ModalFrame,
    minus: Rect,
    plus: Rect,
    /// The bar of segments, `segments` of them across it.
    bar: Rect,
    segments: usize,
    done: Rect,
}

impl Stepper {
    /// Height of the bar of segments.
    const BAR: i32 = 48;

    /// The layout of a stepper of `segments` on the screen.
    pub fn new(view: &View, theme: &Theme, segments: usize) -> Self {
        let hint = ModalFrame::hint_height(view, theme);
        let height = GAP + TARGET + GAP + Self::BAR + GAP + TARGET + GAP + hint;
        let frame = ModalFrame::new(view, theme, height, false);
        let content = frame.content;
        let (left, right) = (content.x + MARGIN, content.x + content.width - MARGIN);
        let button = TARGET + TARGET / 5;
        let y = content.y + GAP;
        let minus = Rect { x: left, y, width: button, height: TARGET };
        let plus = Rect { x: right - button, y, width: button, height: TARGET };
        let bar = Rect { x: left, y: y + TARGET + GAP, width: right - left, height: Self::BAR };
        let done_width = 2 * button;
        let done = Rect {
            x: content.x + (content.width - done_width) / 2,
            y: bar.y + Self::BAR + GAP,
            width: done_width,
            height: TARGET,
        };
        Self { frame, minus, plus, bar, segments: segments.max(1), done }
    }

    /// The part of the stepper under a point.
    pub fn hit(&self, x: i32, y: i32) -> StepperHit {
        if !self.frame.contains(x, y) {
            StepperHit::Outside
        } else if self.minus.contains(x, y) {
            StepperHit::Minus
        } else if self.plus.contains(x, y) {
            StepperHit::Plus
        } else if self.done.contains(x, y) {
            StepperHit::Done
        } else if self.bar.contains(x, y) {
            let segment = ((x - self.bar.x) * self.segments as i32 / self.bar.width) as usize;
            StepperHit::Segment(segment.min(self.segments - 1))
        } else {
            StepperHit::Sheet
        }
    }

    /// The sheet: its frame, within which the rest of the screen does not show.
    pub fn frame(&self) -> &ModalFrame {
        &self.frame
    }

    /// Draws the stepper over the screen.
    pub fn draw(&self, renderer: &mut Canvas, theme: &Theme, view: &StepperView) {
        let ui = theme.metrics.ui_font;
        self.frame.draw(renderer, theme, view.title);
        let button = |renderer: &mut Canvas, rect: Rect, label: &str, style: Style| {
            for inset in 0..BORDER {
                renderer.draw_rect(
                    rect.x + inset,
                    rect.y + inset,
                    rect.width - 2 * inset,
                    rect.height - 2 * inset,
                    theme.ink,
                );
            }
            let x = rect.x + (rect.width - renderer.text_width(ui, label, style)) / 2;
            let y = rect.y + (rect.height - renderer.line_height(ui)) / 2;
            renderer.draw_text(ui, x, y, label, theme.ink_black(), style);
        };
        button(renderer, self.minus, "−", Style::Bold);
        button(renderer, self.plus, "+", Style::Bold);
        button(renderer, self.done, view.done, Style::Regular);
        let value_x =
            self.frame.content.x + (self.frame.content.width - renderer.text_width(ui, view.value, Style::Bold)) / 2;
        let value_y = self.minus.y + (TARGET - renderer.line_height(ui)) / 2;
        renderer.draw_text(ui, value_x, value_y, view.value, theme.ink_black(), Style::Bold);
        // The segments, with a gap between them; those up to the level filled.
        let segments = self.segments as i32;
        for segment in 0..segments {
            let x = self.bar.x + segment * self.bar.width / segments;
            let width = (segment + 1) * self.bar.width / segments - (segment * self.bar.width / segments) - 4;
            if (segment as usize) < view.filled {
                renderer.fill_rect(x, self.bar.y, width, self.bar.height, theme.ink);
            } else {
                renderer.draw_rect(x, self.bar.y, width, self.bar.height, theme.ink);
            }
        }
        self.frame.draw_hint(renderer, theme, view.hint);
    }
}

#[cfg(test)]
mod tests {
    use paperust_builtin_fonts as builtin;
    use paperust_gfx::{Orientation, Renderer};
    use paperust_platform::Framebuffer;

    use super::*;
    use crate::{ListState, Mark, Row};

    /// Values with their texts; the one in use is marked.
    struct Values<'a> {
        texts: &'a [&'a str],
        marked: usize,
        notes: bool,
    }

    impl RowSource for Values<'_> {
        fn len(&self) -> usize {
            self.texts.len()
        }

        fn row(&self, index: usize, row: &mut Row) {
            row.label.push_str(self.texts[index]);
            if self.notes {
                row.note.push_str(if index.is_multiple_of(3) { "UTC+1" } else { "UTC−3:30" });
            }
            if index == self.marked {
                row.mark = Mark::Check;
            }
        }
    }

    /// The settings of a group under a sheet: values, a toggle and rows that open something.
    struct Settings;

    impl RowSource for Settings {
        fn len(&self) -> usize {
            6
        }

        fn row(&self, index: usize, row: &mut Row) {
            let (label, note, mark) = [
                ("‹ Settings", "", Mark::None),
                ("Font size", "Small", Mark::Chevron),
                ("Hyphenation", "On", Mark::None),
                ("Time zone", "Berlin", Mark::Chevron),
                ("Sync time", "", Mark::Chevron),
                ("Wi-Fi networks", "2", Mark::Chevron),
            ][index];
            row.label.push_str(label);
            row.note.push_str(note);
            row.mark = mark;
        }
    }

    const CITIES: [&str; 40] = [
        "Amsterdam",
        "Andorra",
        "Astrakhan",
        "Athens",
        "Belgrade",
        "Berlin",
        "Bratislava",
        "Brussels",
        "Bucharest",
        "Budapest",
        "Busingen",
        "Chisinau",
        "Copenhagen",
        "Dublin",
        "Gibraltar",
        "Guernsey",
        "Helsinki",
        "Isle of Man",
        "Istanbul",
        "Jersey",
        "Kaliningrad",
        "Kirov",
        "Kyiv",
        "Lisbon",
        "Ljubljana",
        "London",
        "Luxembourg",
        "Madrid",
        "Malta",
        "Mariehamn",
        "Minsk",
        "Monaco",
        "Moscow",
        "Oslo",
        "Paris",
        "Podgorica",
        "Prague",
        "Riga",
        "Rome",
        "Samara",
    ];

    type Scene = fn(&mut Canvas, &Theme);

    const SCENES: &[(&str, Scene)] = &[
        ("list", |r, t| {
            let mut list = ListState::at(1);
            list.draw(r, t, "Reading", &Settings, "", "Up/Down: move, Confirm: choose");
        }),
        ("picker", |r, t| {
            ListState::at(1).draw(r, t, "Reading", &Settings, "", "Up/Down: move, Confirm: choose");
            let values = Values { texts: &["Extra small", "Small", "Medium", "Large"], marked: 1, notes: false };
            let mut picker = Picker::at(2);
            let preview = picker.draw(r, t, "Font size", &values, 120, "Confirm: set, Back: cancel");
            r.draw_rect(preview.x + 12, preview.y, preview.width - 24, preview.height, t.ink);
        }),
        ("picker_full", |r, t| {
            ListState::at(3).draw(r, t, "Clock & time", &Settings, "", "");
            let values = Values { texts: &CITIES, marked: 5, notes: true };
            let mut picker = Picker::at(33);
            picker.draw(r, t, "Europe", &values, 0, "Left/Right: page, Confirm: set, Back: cancel");
        }),
        ("stepper", |r, t| {
            ListState::at(1).draw(r, t, "Display", &Settings, "", "");
            let stepper = Stepper::new(r, t, 10);
            let view = StepperView {
                title: "Brightness",
                value: "40 %",
                filled: 4,
                segments: 10,
                done: "Done",
                hint: "Up/Down: change, Power: done",
            };
            stepper.draw(r, t, &view);
        }),
    ];

    fn path(name: &str) -> String {
        format!("{}/testdata/snapshots/{name}.pbm", env!("CARGO_MANIFEST_DIR"))
    }

    /// The screen in its logical orientation as a PBM, black as 1.
    fn pbm(canvas: &Canvas) -> Vec<u8> {
        let (width, height) = (canvas.screen_width(), canvas.screen_height());
        let mut data = format!("P4\n{width} {height}\n").into_bytes();
        for y in 0..height {
            for byte in 0..(width + 7) / 8 {
                let mut bits = 0u8;
                for bit in 0..8 {
                    let x = byte * 8 + bit;
                    if x < width && canvas.pixel(x, y) == Some(paperust_platform::Color::Black) {
                        bits |= 0x80 >> bit;
                    }
                }
                data.push(bits);
            }
        }
        data
    }

    /// The sheets in portrait on the X4 (480 wide) and the X3 (528), light and dark, against
    /// `testdata/snapshots`; `PAPERUST_BLESS=1` (`just bless`) writes them anew.
    #[test]
    fn sheets_match_their_snapshots() {
        let bless = std::env::var_os("PAPERUST_BLESS").is_some_and(|bless| bless == "1");
        let mut differing = Vec::new();
        for (panel_width, panel_height) in [(800, 480), (792, 528)] {
            for dark in [false, true] {
                for (scene, draw) in SCENES {
                    let mut renderer = Renderer::new(Framebuffer::new(panel_width, panel_height));
                    for (id, family) in builtin::families() {
                        renderer.insert_font(*id, family.clone());
                    }
                    let theme = if dark { Theme::dark() } else { Theme::light() };
                    let mut canvas = renderer.canvas(Orientation::Portrait);
                    canvas.clear_screen(theme.paper);
                    draw(&mut canvas, &theme);
                    let name = format!("{scene}-{panel_height}-{}", if dark { "dark" } else { "light" });
                    let actual = pbm(&canvas);
                    if bless {
                        std::fs::write(path(&name), &actual).unwrap();
                    } else if std::fs::read(path(&name)).ok().as_deref() != Some(&actual[..]) {
                        differing.push(name);
                    }
                }
            }
        }
        assert!(differing.is_empty(), "differ from their snapshots (`just bless` rewrites them): {differing:?}");
    }

    #[test]
    fn a_picker_is_hit_and_stepped_as_drawn() {
        let mut renderer = Renderer::new(Framebuffer::new(800, 480));
        for (id, family) in builtin::families() {
            renderer.insert_font(*id, family.clone());
        }
        let theme = Theme::light();
        let mut canvas = renderer.canvas(Orientation::Portrait);
        let values = Values { texts: &CITIES, marked: 5, notes: false };
        assert!(Picker::is_full(&canvas, &theme, CITIES.len(), 0));
        assert!(!Picker::is_full(&canvas, &theme, 4, 0));
        let mut picker = Picker::at(5);
        picker.draw(&mut canvas, &theme, "Europe", &values, 0, "");
        assert_eq!(picker.hit(2, 400), PickerHit::Outside);
        let row_height = ListState::row_height(&canvas, &theme);
        let first = picker.list.row_at(picker.frame.content.y + 1);
        assert_eq!(first, Some(picker.list.top()));
        assert_eq!(picker.hit(240, picker.frame.content.y + row_height + 1), PickerHit::Row(picker.list.top() + 1));
        assert_eq!(picker.hit(240, picker.frame.bounds.y + 2), PickerHit::Sheet, "the title");
        // A sheet of values down, then to the last one, and back to the first.
        let visible = picker.list.visible();
        assert!(picker.big_step(true, CITIES.len()));
        assert_eq!(picker.selected(), 5 + visible);
        while picker.big_step(true, CITIES.len()) {}
        assert_eq!(picker.selected(), CITIES.len() - 1);
        while picker.big_step(false, CITIES.len()) {}
        assert_eq!(picker.selected(), 0);
        // Steps wrap, as in a list.
        assert!(picker.step(false, CITIES.len()));
        assert_eq!(picker.selected(), CITIES.len() - 1);
        // A short list: a big step goes to its end.
        let mut short = Picker::at(1);
        let values = Values { texts: &CITIES[..4], marked: 1, notes: false };
        short.draw(&mut canvas, &theme, "Size", &values, 0, "");
        assert!(short.big_step(true, 4));
        assert_eq!(short.selected(), 3);
        assert!(!short.big_step(true, 4));
    }

    /// A label longer than the sheet ends before its border: the strip beside the sheet and the
    /// border are as with a short label.
    #[test]
    fn a_long_label_stays_on_the_sheet() {
        let edges = |text: &str| {
            let mut renderer = Renderer::new(Framebuffer::new(800, 480));
            for (id, family) in builtin::families() {
                renderer.insert_font(*id, family.clone());
            }
            let theme = Theme::light();
            let mut picker = Picker::at(1);
            let mut canvas = renderer.canvas(Orientation::Portrait);
            let values = Values { texts: &[text, "Short"], marked: 1, notes: false };
            picker.draw(&mut canvas, &theme, "Folder", &values, 0, "");
            let right = picker.frame.bounds.x + picker.frame.bounds.width;
            // Portrait: a column of the screen is a row of the panel, the right edge its last
            // or its first ones.
            let strip = (480 - right + 3) as usize * 100;
            let bytes = renderer.framebuffer().as_bytes();
            (bytes[..strip].to_vec(), bytes[bytes.len() - strip..].to_vec())
        };
        assert_eq!(edges("Short"), edges(&"A very long name of a folder ".repeat(6)));
    }

    #[test]
    fn a_stepper_has_big_targets() {
        let renderer = Renderer::new(Framebuffer::new(800, 480));
        let view = renderer.view(Orientation::Portrait);
        let theme = Theme::light();
        let stepper = Stepper::new(&view, &theme, 10);
        for target in [stepper.minus, stepper.plus, stepper.done] {
            assert!(target.height >= TARGET && target.width >= TARGET, "{target:?}");
        }
        let centre = |rect: Rect| (rect.x + rect.width / 2, rect.y + rect.height / 2);
        assert_eq!(stepper.hit(centre(stepper.minus).0, centre(stepper.minus).1), StepperHit::Minus);
        assert_eq!(stepper.hit(centre(stepper.plus).0, centre(stepper.plus).1), StepperHit::Plus);
        assert_eq!(stepper.hit(centre(stepper.done).0, centre(stepper.done).1), StepperHit::Done);
        assert_eq!(stepper.hit(stepper.bar.x + 1, stepper.bar.y + 1), StepperHit::Segment(0));
        assert_eq!(stepper.hit(stepper.bar.x + stepper.bar.width - 1, stepper.bar.y + 1), StepperHit::Segment(9));
        assert_eq!(stepper.hit(1, 1), StepperHit::Outside);
        assert_eq!(stepper.hit(stepper.frame.bounds.x + 3, stepper.frame.bounds.y + 3), StepperHit::Sheet);
    }
}
