//! 2048 (`Game2048.cpp`, `Game2048Store.cpp`, `Game2048App.cpp`): slide the tiles of a 4 × 4
//! board, equal tiles merge. Tiles are exponents: 1 is 2, 11 is 2048, 17 the largest.
//!
//! The game stays in memory while played and is saved when leaving or going to sleep, to
//! `/.config/paperust/apps/2048.txt` (C++ keeps a binary record in `/.papyrix/apps/2048.bin`).

use std::path::{Path, PathBuf};

use paperust_gfx::{Canvas, View};
use paperust_hal::RefreshMode;
use paperust_hal::storage::{Storage, backup_path};
use paperust_platform::Color;
use paperust_ui::Dialog;

use super::{AppDirection, AppInput, Context, Random};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::strings::{Language, Text};

/// The board and the score (`game2048::Game`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Game {
    pub cells: [u8; 16],
    pub score: u32,
    pub won_acknowledged: bool,
}

fn mergeable(a: u8, b: u8) -> bool {
    a != 0 && a < 17 && a == b
}

/// The cell of `column` in `row`, both counted in the direction of the move.
fn index(direction: AppDirection, row: usize, column: usize) -> usize {
    match direction {
        AppDirection::Left => row * 4 + column,
        AppDirection::Up => column * 4 + row,
        AppDirection::Down => (3 - column) * 4 + row,
        AppDirection::Right => row * 4 + 3 - column,
    }
}

impl Game {
    pub fn is_won(&self) -> bool {
        self.cells.iter().any(|cell| (11..=17).contains(cell))
    }

    pub fn valid(&self) -> bool {
        self.cells.iter().all(|cell| *cell <= 17) && (!self.won_acknowledged || self.is_won())
    }

    /// Slides the tiles; false, changing nothing, when nothing moves or the score would
    /// overflow.
    pub fn slide(&mut self, direction: AppDirection) -> bool {
        if !self.valid() {
            return false;
        }
        let mut next = *self;
        for row in 0..4 {
            let packed: Vec<u8> =
                (0..4).map(|column| self.cells[index(direction, row, column)]).filter(|cell| *cell != 0).collect();
            let mut merged = [0u8; 4];
            let mut output = 0;
            let mut column = 0;
            while column < packed.len() {
                let mut cell = packed[column];
                if column + 1 < packed.len() && mergeable(cell, packed[column + 1]) {
                    cell += 1;
                    column += 1;
                    let Some(score) = next.score.checked_add(1 << cell) else { return false };
                    next.score = score;
                }
                merged[output] = cell;
                output += 1;
                column += 1;
            }
            for (column, cell) in merged.into_iter().enumerate() {
                next.cells[index(direction, row, column)] = cell;
            }
        }
        if next.cells == self.cells {
            return false;
        }
        *self = next;
        true
    }

    /// Puts a 2 (or, one time in ten, a 4) into an empty cell.
    pub fn spawn(&mut self, cell_random: u32, value_random: u32) -> bool {
        let empty = self.cells.iter().filter(|cell| **cell == 0).count() as u32;
        if empty == 0 {
            return false;
        }
        let selected = (cell_random % empty) as usize;
        let Some(cell) = self.cells.iter_mut().filter(|cell| **cell == 0).nth(selected) else { return false };
        *cell = if value_random.is_multiple_of(10) { 2 } else { 1 };
        true
    }

    pub fn is_stuck(&self) -> bool {
        (0..16).all(|i| {
            self.cells[i] != 0
                && !(i % 4 < 3 && mergeable(self.cells[i], self.cells[i + 1]))
                && !(i < 12 && mergeable(self.cells[i], self.cells[i + 4]))
        })
    }

    fn occupied(&self) -> usize {
        self.cells.iter().filter(|cell| **cell != 0).count()
    }
}

/// How loading went (`LoadResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Load {
    Loaded(Game),
    Missing,
    Invalid,
    IoError,
}

const SAVE_LIMIT: u64 = 1024;

pub fn save_path(data_root: &Path) -> PathBuf {
    data_root.join("apps").join("2048.txt")
}

fn parse(data: &[u8]) -> Option<Game> {
    let text = std::str::from_utf8(data).ok()?;
    let (mut cells, mut score, mut won) = (None, None, None);
    for line in text.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once('=') else { continue };
        match key {
            "cells" => {
                let values: Vec<u8> = value.split_whitespace().map(str::parse).collect::<Result<_, _>>().ok()?;
                cells = Some(<[u8; 16]>::try_from(values).ok()?);
            }
            "score" => score = Some(value.parse::<u32>().ok()?),
            "won" => {
                won = Some(match value {
                    "0" => false,
                    "1" => true,
                    _ => return None,
                })
            }
            _ => {}
        }
    }
    let game = Game { cells: cells?, score: score?, won_acknowledged: won? };
    (game.occupied() >= 2 && game.valid()).then_some(game)
}

fn read(storage: &dyn Storage, path: &Path) -> Load {
    match super::read_save(storage, path, SAVE_LIMIT) {
        None => Load::Missing,
        Some(Err(())) => Load::IoError,
        Some(Ok(data)) => parse(&data).map_or(Load::Invalid, Load::Loaded),
    }
}

/// `game2048::load`: the save, else its backup; a finished game is cleared.
pub fn load(storage: &dyn Storage, data_root: &Path) -> Load {
    let path = save_path(data_root);
    let mut result = read(storage, &path);
    if !matches!(result, Load::Loaded(_)) {
        let backup = read(storage, &backup_path(&path));
        if matches!(backup, Load::Loaded(_)) || result == Load::Missing || backup == Load::IoError {
            result = backup;
        }
    }
    match result {
        Load::Loaded(game) if game.is_stuck() => {
            if clear(storage, data_root) {
                Load::Missing
            } else {
                Load::IoError
            }
        }
        other => other,
    }
}

/// `game2048::save`; a finished or broken game is not saved.
pub fn save(storage: &dyn Storage, data_root: &Path, game: &Game) -> bool {
    if game.occupied() < 2 || !game.valid() || game.is_stuck() {
        return false;
    }
    // A broken save with a good backup: the backup comes back first, so that a failed write
    // cannot lose it (`Game2048Store.cpp`).
    let path = save_path(data_root);
    let backup = backup_path(&path);
    if !matches!(read(storage, &path), Load::Loaded(_)) && matches!(read(storage, &backup), Load::Loaded(_)) {
        let _ = storage.remove_file(&path);
        if storage.rename(&backup, &path).is_err() {
            return false;
        }
    }
    let cells: Vec<String> = game.cells.iter().map(u8::to_string).collect();
    let text = format!(
        "# Paperust 2048: tiles as powers of two, 0 empty\ncells={}\nscore={}\nwon={}\n",
        cells.join(" "),
        game.score,
        u8::from(game.won_acknowledged)
    );
    super::publish(storage, &path, text.as_bytes())
}

/// `game2048::clear`.
pub fn clear(storage: &dyn Storage, data_root: &Path) -> bool {
    super::remove_save(storage, &save_path(data_root))
}

/// Questions over the board (`Prompt`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prompt {
    None,
    Restart,
    Win,
    Over,
    LoadError,
    RestartError,
    ClearError,
    ExitError,
}

/// What a choice asks of the application (the `miniapps::Action` of C++ that stay inside it).
enum Step {
    Stay,
    CloseMenu,
    Exit,
    RetryExit,
    CancelExit,
    DiscardExit,
}

/// The game on the screen (`game2048_app::State`).
#[derive(Debug)]
pub struct Game2048App {
    game: Game,
    prompt: Prompt,
    previous_prompt: Prompt,
    selected: usize,
    menu_selected: usize,
    menu_open: bool,
    has_game: bool,
    dirty: bool,
    clear_pending: bool,
    full_refresh: bool,
    /// The failed save was on the way to sleep (`pendingExit_` of the C++ host).
    exit_to_sleep: bool,
    random: Random,
}

const ROWS_TOP: i32 = 60;

/// "Start a new game?", yes first.
fn restart_question(language: Language) -> Dialog<'static> {
    let t = |text: Text| text.get(language);
    Dialog { title: "2048", message: t(Text::GameRestart), yes: t(Text::Yes), no: t(Text::No) }
}

fn row_height(context: &Context) -> i32 {
    context.theme.metrics.item_height.max(if context.has_touch { 46 } else { 30 })
}

impl Game2048App {
    /// `enter`: the saved game, a new one, or the question after a save that cannot be read.
    pub fn enter(context: &Context, seed: u64) -> Self {
        let mut app = Self {
            game: Game::default(),
            prompt: Prompt::None,
            previous_prompt: Prompt::None,
            selected: 0,
            menu_selected: 0,
            menu_open: false,
            has_game: false,
            dirty: false,
            clear_pending: false,
            full_refresh: true,
            exit_to_sleep: false,
            random: Random::new(seed),
        };
        app.load(context);
        app
    }

    fn load(&mut self, context: &Context) {
        match load(context.storage, context.data_root) {
            Load::Missing => self.new_game(),
            Load::Loaded(game) => {
                self.game = game;
                self.has_game = true;
                self.ask(Prompt::None, 0);
                if game.is_won() && !game.won_acknowledged {
                    self.ask(Prompt::Win, 0);
                }
            }
            Load::Invalid | Load::IoError => self.ask(Prompt::LoadError, 0),
        }
    }

    #[cfg(test)]
    pub fn game(&self) -> &Game {
        &self.game
    }

    fn ask(&mut self, prompt: Prompt, selected: usize) {
        self.prompt = prompt;
        self.selected = selected;
    }

    fn spawn(&mut self) {
        let (cell, value) = (self.random.next_u32(), self.random.next_u32());
        self.game.spawn(cell, value);
    }

    fn new_game(&mut self) {
        self.game = Game::default();
        self.spawn();
        self.spawn();
        self.has_game = true;
        self.dirty = true;
        self.clear_pending = false;
        self.menu_selected = 0;
        self.ask(Prompt::None, 0);
    }

    fn restart(&mut self, context: &Context) -> Step {
        if !clear(context.storage, context.data_root) {
            self.ask(Prompt::RestartError, 0);
            return Step::Stay;
        }
        self.new_game();
        Step::CloseMenu
    }

    /// The title and the rows of the list shown for a question or as the menu (`options`);
    /// no title is the name of the game.
    fn options(&self) -> (Option<Text>, &'static [Text]) {
        match self.prompt {
            Prompt::Win => (None, &[Text::GameContinue, Text::NewGame]),
            Prompt::Over => (Some(Text::GameOver), &[Text::NewGame, Text::Back]),
            Prompt::LoadError => (Some(Text::GameLoadError), &[Text::Retry, Text::NewGame, Text::Back]),
            Prompt::RestartError | Prompt::ClearError => (Some(Text::GameClearError), &[Text::Retry, Text::Back]),
            Prompt::ExitError => (
                Some(if self.clear_pending { Text::GameClearError } else { Text::SaveFailed }),
                &[Text::Retry, Text::Cancel, Text::GameDiscard],
            ),
            Prompt::None | Prompt::Restart => (None, &[Text::GameResume, Text::NewGame]),
        }
    }

    fn choose(&mut self, selected: usize, context: &Context) -> Step {
        match self.prompt {
            Prompt::Restart | Prompt::RestartError => {
                if selected == 0 {
                    return self.restart(context);
                }
                self.ask(if self.has_game { Prompt::None } else { Prompt::LoadError }, 0);
                return Step::Stay;
            }
            Prompt::Win if selected == 0 => {
                self.game.won_acknowledged = true;
                self.dirty = true;
                self.ask(Prompt::None, 0);
                return Step::Stay;
            }
            Prompt::Over if selected == 1 => return Step::Exit,
            Prompt::LoadError if selected == 0 => {
                // `enter` again: the screen is drawn anew.
                self.menu_selected = 0;
                self.full_refresh = true;
                self.load(context);
                return Step::Stay;
            }
            Prompt::LoadError if selected == 2 => return Step::Exit,
            Prompt::ClearError => {
                if selected == 0 {
                    if !clear(context.storage, context.data_root) {
                        return Step::Stay;
                    }
                    self.clear_pending = false;
                }
                self.ask(Prompt::Over, 0);
                return Step::Stay;
            }
            Prompt::ExitError => {
                return match selected {
                    0 => Step::RetryExit,
                    1 => Step::CancelExit,
                    _ => Step::DiscardExit,
                };
            }
            Prompt::None if selected == 0 => return Step::CloseMenu,
            _ => {}
        }
        self.ask(Prompt::Restart, 1);
        Step::Stay
    }

    fn back(&mut self, context: &Context) -> Step {
        match self.prompt {
            Prompt::ExitError => Step::CancelExit,
            Prompt::Restart | Prompt::RestartError | Prompt::ClearError => self.choose(1, context),
            Prompt::Win => self.choose(0, context),
            Prompt::Over | Prompt::LoadError => Step::Exit,
            Prompt::None if self.menu_open => Step::CloseMenu,
            Prompt::None => Step::Exit,
        }
    }

    /// `prepareExit`: saves (or clears) what has to be kept; on failure asks what to do.
    fn prepare_exit(&mut self, context: &Context) -> bool {
        let saved = if self.clear_pending {
            clear(context.storage, context.data_root)
        } else {
            !self.has_game || !self.dirty || save(context.storage, context.data_root, &self.game)
        };
        if saved {
            self.dirty = false;
            self.clear_pending = false;
            return true;
        }
        if self.prompt != Prompt::ExitError {
            self.previous_prompt = self.prompt;
        }
        self.ask(Prompt::ExitError, 1);
        false
    }

    /// Carries out a step: the host's part of `handleEvent` in C++.
    fn finish(&mut self, step: Step, context: &Context) -> Transition {
        match step {
            Step::Stay => Transition::Redraw(RefreshMode::Fast),
            Step::CloseMenu => {
                self.menu_open = false;
                Transition::Redraw(RefreshMode::Fast)
            }
            Step::Exit => {
                self.exit_to_sleep = false;
                if self.prepare_exit(context) { Transition::Pop } else { Transition::Redraw(RefreshMode::Fast) }
            }
            Step::RetryExit => {
                if !self.prepare_exit(context) {
                    Transition::Redraw(RefreshMode::Fast)
                } else if self.exit_to_sleep {
                    Transition::Sleep
                } else {
                    Transition::Pop
                }
            }
            Step::CancelExit => {
                self.exit_to_sleep = false;
                self.prompt = self.previous_prompt;
                self.selected = if self.prompt == Prompt::Restart { 1 } else { 0 };
                Transition::Redraw(RefreshMode::Fast)
            }
            Step::DiscardExit => {
                if self.exit_to_sleep {
                    // Asleep the game is gone as when leaving: the next start reads the save.
                    self.dirty = false;
                    self.clear_pending = false;
                    self.ask(self.previous_prompt, 0);
                    Transition::Sleep
                } else {
                    Transition::Pop
                }
            }
        }
    }

    /// A move of the board (`handleGameEvent` without a question).
    fn slide(&mut self, direction: AppDirection, context: &Context) -> Transition {
        if !self.has_game || !self.game.slide(direction) {
            return Transition::Stay;
        }
        self.spawn();
        self.dirty = true;
        if self.game.is_stuck() {
            self.clear_pending = !clear(context.storage, context.data_root);
            self.dirty = false;
            self.ask(if self.clear_pending { Prompt::ClearError } else { Prompt::Over }, 0);
        } else if self.game.is_won() && !self.game.won_acknowledged {
            self.ask(Prompt::Win, 0);
        }
        Transition::Redraw(RefreshMode::Fast)
    }

    /// The row of the question's list under a point.
    fn row_at(&self, view: &View, x: i32, y: i32, context: &Context) -> Option<usize> {
        let height = row_height(context);
        let count = self.options().1.len();
        let bounds = paperust_ui::Rect { x: 0, y: ROWS_TOP, width: view.screen_width(), height: count as i32 * height };
        bounds.contains(x, y).then(|| ((y - ROWS_TOP) / height) as usize).filter(|row| *row < count)
    }

    fn handle_input(&mut self, input: AppInput, view: &View, context: &Context) -> Transition {
        let modal = self.prompt != Prompt::None;
        let (width, height) = (view.screen_width(), view.screen_height());
        let input = match input {
            AppInput::Tap { x, y } => {
                let choice = if self.prompt == Prompt::Restart {
                    let answer = restart_question(context.language).answer_at(view, context.theme, x, y);
                    answer.map(|yes| if yes { 0 } else { 1 })
                } else if modal || self.menu_open {
                    self.row_at(view, x, y, context)
                } else {
                    None
                };
                if let Some(choice) = choice {
                    let step = self.choose(choice, context);
                    return self.finish(step, context);
                }
                let arrow = if !modal && !self.menu_open && context.has_touch {
                    let layout = paperust_ui::game2048_layout(width, height, true);
                    paperust_ui::game2048_arrow_at(&layout, x, y)
                } else {
                    None
                };
                match (arrow, paperust_ui::button_bar_index(x, y, width, height)) {
                    (Some(0), _) => AppInput::Left,
                    (Some(1), _) => AppInput::Up,
                    (Some(2), _) => AppInput::Down,
                    (Some(_), _) => AppInput::Right,
                    (None, Some(0)) => AppInput::Back,
                    (None, Some(1)) => AppInput::Center,
                    _ => return Transition::Stay,
                }
            }
            AppInput::Swipe { direction, x, y } => {
                let layout = paperust_ui::game2048_layout(width, height, context.has_touch);
                if modal || self.menu_open || !layout.board.contains(x, y) {
                    return Transition::Stay;
                }
                match direction {
                    AppDirection::Left => AppInput::Left,
                    AppDirection::Up => AppInput::Up,
                    AppDirection::Down => AppInput::Down,
                    AppDirection::Right => AppInput::Right,
                }
            }
            other => other,
        };
        if input == AppInput::Back {
            let step = self.back(context);
            return self.finish(step, context);
        }
        if modal || self.menu_open {
            let count = if self.prompt == Prompt::Restart { 2 } else { self.options().1.len() };
            let selected = if modal { self.selected } else { self.menu_selected };
            let moved = match input {
                AppInput::Center => {
                    let step = self.choose(selected, context);
                    return self.finish(step, context);
                }
                AppInput::Up | AppInput::Left => (selected + count - 1) % count,
                AppInput::Down | AppInput::Right => (selected + 1) % count,
                _ => return Transition::Stay,
            };
            if modal {
                self.selected = moved;
            } else {
                self.menu_selected = moved;
            }
            return Transition::Redraw(RefreshMode::Fast);
        }
        match input {
            AppInput::Center => {
                self.menu_open = true;
                Transition::Redraw(RefreshMode::Fast)
            }
            AppInput::Left => self.slide(AppDirection::Left, context),
            AppInput::Up => self.slide(AppDirection::Up, context),
            AppInput::Down => self.slide(AppDirection::Down, context),
            AppInput::Right => self.slide(AppDirection::Right, context),
            _ => Transition::Stay,
        }
    }

    fn draw_options(&self, canvas: &mut Canvas, context: &Context) {
        let theme = context.theme;
        let t = |text: Text| text.get(context.language);
        let (title, rows) = self.options();
        let height = row_height(context);
        canvas.clear_screen(theme.paper);
        let title = match title {
            Some(text) => t(text),
            None if self.prompt == Prompt::Win => "2048!",
            None => "2048",
        };
        paperust_ui::draw_title(canvas, theme, theme.metrics.margin_top, title);
        let selected = if self.prompt == Prompt::None { self.menu_selected } else { self.selected };
        for (index, row) in rows.iter().enumerate() {
            let y = ROWS_TOP + index as i32 * height;
            paperust_ui::draw_enum_value(canvas, theme, y, t(*row), "", index == selected, height);
        }
        if self.prompt == Prompt::ExitError {
            let y = ROWS_TOP + rows.len() as i32 * height + 24;
            canvas.draw_centered_text(
                theme.metrics.small_font,
                y,
                t(Text::GameKeepSave),
                theme.ink == Color::Black,
                paperust_fonts::Style::Regular,
            );
        }
        paperust_ui::draw_button_bar(canvas, theme, [t(Text::Back), t(Text::Open), "", ""]);
    }

    fn draw_restart(&self, canvas: &mut Canvas, context: &Context) {
        restart_question(context.language).draw(canvas, context.theme, self.selected == 0);
    }
}

impl Game2048App {
    /// Draws the board or the question on it: a full refresh when the game opens, fast for
    /// moves.
    fn render(&mut self, canvas: &mut Canvas, context: &Context) -> Drawn {
        let restart = self.prompt == Prompt::Restart;
        if self.menu_open || (self.prompt != Prompt::None && !restart) {
            self.draw_options(canvas, context);
        } else {
            let t = |text: Text| text.get(context.language);
            let touch = context.has_touch;
            let hint = if touch { t(Text::GameTouchHint) } else { t(Text::GameButtonHint) };
            let arrows = if touch { ["", ""] } else { ["<", ">"] };
            let buttons = [t(Text::Back), t(Text::Menu), arrows[0], arrows[1]];
            let game = self.game;
            let theme = context.theme;
            paperust_ui::draw_game2048(canvas, theme, &game.cells, game.score, touch, t(Text::Score), hint, buttons);
        }
        if restart {
            self.draw_restart(canvas, context);
        }
        let drawn = if self.full_refresh { Drawn::Full } else { Drawn::Frame };
        self.full_refresh = false;
        drawn
    }

    /// Saves before the device sleeps (`prepareExit` to sleep). False keeps the device awake
    /// with the game asking what to do; its answer then ends in [`Transition::Sleep`].
    fn save_for_sleep(&mut self, context: &Context) -> bool {
        // While the question of a failed save is open, only its answer goes on (`requestSleep`).
        if self.prompt == Prompt::ExitError {
            return false;
        }
        self.exit_to_sleep = true;
        let ready = self.prepare_exit(context);
        if ready {
            self.exit_to_sleep = false;
        }
        ready
    }
}

impl Screen for Game2048App {
    fn kind(&self) -> Kind {
        Kind::App
    }

    fn name(&self) -> &'static str {
        "2048"
    }

    fn event(&mut self, event: Event, view: &View, ctx: &mut Ctx) -> Transition {
        match super::input(&event) {
            Some(input) => self.handle_input(input, view, &ctx.app_context()),
            None => Transition::Stay,
        }
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        Ok(self.render(canvas, &ctx.app_context()))
    }

    fn prepare_sleep(&mut self, ctx: &mut Ctx) -> bool {
        self.save_for_sleep(&ctx.app_context())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strings::Language;
    use paperust_hal::storage::StdStorage;
    use paperust_ui::Theme;

    fn data(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paperust-2048-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    const DIRECTIONS: [AppDirection; 4] =
        [AppDirection::Left, AppDirection::Up, AppDirection::Down, AppDirection::Right];

    /// `Game2048Test.cpp`.
    #[test]
    fn the_board_moves_as_in_cpp() {
        let rows = [[1, 1, 1, 1], [1, 1, 2, 0], [1, 0, 1, 1]];
        let expected = [[2, 2, 0, 0], [2, 2, 0, 0], [2, 1, 0, 0]];
        let scores = [8, 4, 4];
        let positions = [[0, 1, 2, 3], [0, 4, 8, 12], [12, 8, 4, 0], [3, 2, 1, 0]];
        for (direction, positions) in DIRECTIONS.into_iter().zip(positions) {
            for row in 0..3 {
                let mut game = Game::default();
                for i in 0..4 {
                    game.cells[positions[i]] = rows[row][i];
                }
                assert!(game.slide(direction), "merge changes board");
                for i in 0..4 {
                    assert_eq!(game.cells[positions[i]], expected[row][i], "merge once in move order");
                }
                assert_eq!(game.score, scores[row], "score adds merged values");
            }
        }
        let mut cells = [0; 16];
        cells[..4].copy_from_slice(&[1, 2, 3, 4]);
        let mut game = Game { cells, score: 24, won_acknowledged: false };
        let original = game;
        assert!(!game.slide(AppDirection::Left), "packed unequal row does not move");
        assert_eq!(game, original, "unchanged move preserves board and score");
        for random in 0..10 {
            game = Game::default();
            game.cells[0] = 3;
            assert!(game.spawn(1, random), "spawn into empty cell");
            assert_eq!(game.cells[0], 3, "spawn preserves occupied cell");
            assert_eq!(game.cells[2], if random == 0 { 2 } else { 1 }, "spawn value and empty-cell index");
        }
        game = Game { cells: [1, 2, 1, 2, 2, 1, 2, 1, 1, 2, 1, 2, 2, 1, 2, 1], score: 0, won_acknowledged: false };
        assert!(game.is_stuck(), "full checkerboard ends game");
        assert!(!game.spawn(0, 0), "full board cannot spawn");
        game.cells[1] = 1;
        assert!(!game.is_stuck(), "adjacent pair can move");
        game.cells[1] = 0;
        assert!(!game.is_stuck(), "empty cell allows play");
        game.cells[1] = 11;
        assert!(game.is_won(), "2048 wins");
        game.cells[1] = 12;
        game.won_acknowledged = true;
        assert!(game.valid() && game.is_won(), "continued game remains valid");
        let mut pair = [0; 16];
        pair[0] = 1;
        pair[1] = 1;
        game = Game { cells: pair, score: 0, won_acknowledged: true };
        assert!(!game.valid(), "cannot acknowledge nonexistent win");
        game.won_acknowledged = false;
        game.cells[0] = 18;
        assert!(!game.valid(), "reject out-of-range exponent");
        assert!(!game.slide(AppDirection::Left), "invalid exponent never shifts");
        game.cells[0] = 17;
        game.cells[1] = 17;
        assert!(!game.slide(AppDirection::Left), "maximum tiles do not overflow");
        game = Game { cells: pair, score: u32::MAX - 2, won_acknowledged: false };
        assert!(!game.slide(AppDirection::Left), "score overflow rejects entire move");
        assert_eq!((game.cells[0], game.cells[1]), (1, 1), "overflow leaves original tiles");
    }

    #[test]
    fn saves_load_back_and_bad_ones_are_refused() {
        let root = data("store");
        assert_eq!(load(&StdStorage, &root), Load::Missing);
        let mut cells = [0; 16];
        cells[0] = 1;
        cells[5] = 11;
        let game = Game { cells, score: 2052, won_acknowledged: true };
        assert!(save(&StdStorage, &root, &game));
        assert_eq!(load(&StdStorage, &root), Load::Loaded(game));
        assert!(save(&StdStorage, &root, &Game { score: 7, ..game }), "a second save replaces the first");
        assert_eq!(load(&StdStorage, &root), Load::Loaded(Game { score: 7, ..game }));
        let path = save_path(&root);
        assert!(
            !paperust_hal::storage::backup_path(&path).exists()
                && !paperust_hal::storage::temporary_path(&path).exists()
        );

        // A broken save falls back to the backup, or is reported.
        let path = save_path(&root);
        std::fs::copy(&path, paperust_hal::storage::backup_path(&path)).unwrap();
        std::fs::write(&path, "cells=1 1\nscore=0\nwon=0\n").unwrap();
        assert_eq!(load(&StdStorage, &root), Load::Loaded(Game { score: 7, ..game }));
        std::fs::remove_file(paperust_hal::storage::backup_path(&path)).unwrap();
        for broken in [
            "cells=1 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\nscore=0\n",
            "cells=1 18 0 0 0 0 0 0 0 0 0 0 0 0 0 0\nscore=0\nwon=0\n",
            "cells=1 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0\nscore=0\nwon=0\n",
            "cells=1 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\nscore=0\nwon=1\n",
            "cells=1 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\nscore=-1\nwon=0\n",
        ] {
            std::fs::write(&path, broken).unwrap();
            assert_eq!(load(&StdStorage, &root), Load::Invalid, "{broken:?}");
        }
        std::fs::write(&path, vec![b'#'; 2000]).unwrap();
        assert_eq!(load(&StdStorage, &root), Load::IoError, "too long");

        // A finished game is not kept.
        std::fs::write(&path, "cells=1 2 1 2 2 1 2 1 1 2 1 2 2 1 2 1\nscore=0\nwon=0\n").unwrap();
        assert_eq!(load(&StdStorage, &root), Load::Missing);
        assert!(!path.exists());
        assert!(!save(
            &StdStorage,
            &root,
            &Game { cells: [1, 2, 1, 2, 2, 1, 2, 1, 1, 2, 1, 2, 2, 1, 2, 1], ..Game::default() }
        ));
    }

    const THEME: Theme = Theme::light();

    fn context(root: &Path) -> Context<'_> {
        Context { storage: &StdStorage, data_root: root, language: Language::English, has_touch: true, theme: &THEME }
    }

    fn renderer() -> paperust_gfx::Renderer<'static> {
        let mut renderer = paperust_gfx::Renderer::new(paperust_platform::Framebuffer::new(800, 480));
        for (id, family) in paperust_builtin_fonts::families() {
            renderer.insert_font(*id, family.clone());
        }
        renderer
    }

    #[test]
    fn the_game_is_saved_on_leaving_and_restarted_on_request() {
        let root = data("app");
        let context = context(&root);
        let mut renderer = renderer();
        let mut canvas = renderer.canvas(paperust_gfx::Orientation::Portrait);
        let mut app = Game2048App::enter(&context, 7);
        assert_eq!(app.game().occupied(), 2, "a new game has two tiles");
        assert_eq!(app.render(&mut canvas, &context), Drawn::Full);
        assert_eq!(app.render(&mut canvas, &context), Drawn::Frame);
        // Moves stay in memory.
        let moved = DIRECTIONS.into_iter().any(|direction| {
            let swipe = AppInput::Swipe { direction, x: 240, y: 300 };
            matches!(app.handle_input(swipe, &canvas, &context), Transition::Redraw(RefreshMode::Fast))
        });
        assert!(moved);
        assert!(!save_path(&root).exists(), "moves never write saves");
        let game = *app.game();
        assert!(matches!(app.handle_input(AppInput::Back, &canvas, &context), Transition::Pop));
        assert_eq!(load(&StdStorage, &root), Load::Loaded(game), "leaving saves");

        // The menu: Resume closes it, New game asks, Yes clears the save.
        let mut app = Game2048App::enter(&context, 8);
        assert_eq!(*app.game(), game, "the saved game comes back");
        app.handle_input(AppInput::Center, &canvas, &context);
        assert!(app.menu_open);
        app.render(&mut canvas, &context);
        assert!(matches!(app.handle_input(AppInput::Back, &canvas, &context), Transition::Redraw(RefreshMode::Fast)));
        assert!(!app.menu_open, "Back closes the menu");
        app.handle_input(AppInput::Center, &canvas, &context);
        app.handle_input(AppInput::Down, &canvas, &context);
        app.handle_input(AppInput::Center, &canvas, &context);
        assert_eq!(app.prompt, Prompt::Restart);
        assert_eq!(app.selected, 1, "No is marked");
        app.render(&mut canvas, &context);
        let [yes, _] = restart_question(Language::English).buttons(&canvas, &Theme::light());
        app.handle_input(AppInput::Tap { x: yes.x + 1, y: yes.y + 1 }, &canvas, &context);
        assert_eq!(app.prompt, Prompt::None);
        assert!(!app.menu_open);
        assert_ne!(*app.game(), game);
        assert_eq!(load(&StdStorage, &root), Load::Missing, "the old save is gone");

        // A broken save asks; Back leaves without touching it.
        std::fs::create_dir_all(root.join("apps")).unwrap();
        std::fs::write(save_path(&root), "junk").unwrap();
        let mut app = Game2048App::enter(&context, 9);
        assert_eq!(app.prompt, Prompt::LoadError);
        app.render(&mut canvas, &context);
        assert!(matches!(app.handle_input(AppInput::Back, &canvas, &context), Transition::Pop));
        assert_eq!(std::fs::read(save_path(&root)).unwrap(), b"junk");
    }

    #[test]
    fn a_save_that_fails_asks_before_leaving() {
        let root = data("blocked");
        let context = context(&root);
        let renderer = renderer();
        let canvas = renderer.view(paperust_gfx::Orientation::Portrait);
        let mut app = Game2048App::enter(&context, 1);
        // A file where the folder of saves goes: nothing can be written.
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("apps"), "").unwrap();
        assert!(!app.save_for_sleep(&context), "save failure blocks sleep");
        assert_eq!(app.prompt, Prompt::ExitError);
        assert!(
            matches!(app.handle_input(AppInput::Back, &canvas, &context), Transition::Redraw(RefreshMode::Fast)),
            "Cancel"
        );
        assert_eq!(app.prompt, Prompt::None);
        assert!(
            matches!(app.handle_input(AppInput::Back, &canvas, &context), Transition::Redraw(RefreshMode::Fast)),
            "leaving fails"
        );
        assert_eq!(app.prompt, Prompt::ExitError);
        app.handle_input(AppInput::Down, &canvas, &context);
        assert!(matches!(app.handle_input(AppInput::Center, &canvas, &context), Transition::Pop), "Discard leaves");

        // Refused on the way to sleep: holding Power again waits for the answer, which sleeps.
        let mut app =
            Game2048App::enter(&Context { storage: &StdStorage, data_root: &root.join("other"), ..context }, 2);
        std::fs::create_dir_all(root.join("other")).unwrap();
        std::fs::write(root.join("other/apps"), "").unwrap();
        let other = Context { storage: &StdStorage, data_root: &root.join("other"), ..context };
        assert!(!app.save_for_sleep(&other));
        assert!(!app.save_for_sleep(&other), "the question stays");
        std::fs::remove_file(root.join("other/apps")).unwrap();
        app.handle_input(AppInput::Up, &canvas, &other);
        assert!(
            matches!(app.handle_input(AppInput::Center, &canvas, &other), Transition::Sleep),
            "Retry saves and sleeps"
        );
        assert!(save_path(&root.join("other")).exists());
    }

    #[test]
    fn retry_after_a_broken_save_plays_it() {
        let root = data("retry");
        let context = context(&root);
        let renderer = renderer();
        let canvas = renderer.view(paperust_gfx::Orientation::Portrait);
        std::fs::create_dir_all(root.join("apps")).unwrap();
        std::fs::write(save_path(&root), "junk").unwrap();
        let mut app = Game2048App::enter(&context, 3);
        assert_eq!(app.prompt, Prompt::LoadError);
        let mut cells = [0; 16];
        cells[0] = 1;
        cells[1] = 2;
        let game = Game { cells, score: 4, won_acknowledged: false };
        std::fs::write(save_path(&root), "cells=1 2 0 0 0 0 0 0 0 0 0 0 0 0 0 0\nscore=4\nwon=0\n").unwrap();
        app.handle_input(AppInput::Center, &canvas, &context);
        assert_eq!(app.prompt, Prompt::None);
        assert_eq!(*app.game(), game);
        // A good backup under a broken save survives a save.
        std::fs::rename(save_path(&root), paperust_hal::storage::backup_path(&save_path(&root))).unwrap();
        std::fs::write(save_path(&root), "junk").unwrap();
        assert!(save(&StdStorage, &root, &Game { score: 8, ..game }));
        assert_eq!(load(&StdStorage, &root), Load::Loaded(Game { score: 8, ..game }));
    }
}
