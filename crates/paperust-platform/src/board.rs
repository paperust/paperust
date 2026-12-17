//! Supported boards and their panel geometry.

use crate::Profile;

/// Boards Paperust runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Board {
    /// Xteink X4 Pro: ESP32-S3, 800x480, touch, front light.
    X4Pro,
    /// Xteink X4: ESP32-C3, 800x480.
    X4,
    /// Xteink X3: ESP32-C3, 792x528.
    X3,
}

impl Board {
    pub const ALL: [Board; 3] = [Board::X4Pro, Board::X4, Board::X3];

    /// The board has a touch screen.
    pub const fn has_touch(self) -> bool {
        matches!(self, Board::X4Pro)
    }

    /// The board has a front light (`hasFrontLight` of the C++ profile).
    pub const fn has_front_light(self) -> bool {
        matches!(self, Board::X4Pro)
    }

    /// The memory profile of the board: [`Profile::Lite`] on the ESP32-C3 boards, without
    /// PSRAM.
    pub const fn profile(self) -> Profile {
        match self {
            Board::X4Pro => Profile::Full,
            Board::X4 | Board::X3 => Profile::Lite,
        }
    }

    /// Name used on the command line and in the firmware board tag.
    pub const fn name(self) -> &'static str {
        match self {
            Board::X4Pro => "x4pro",
            Board::X4 => "x4",
            Board::X3 => "x3",
        }
    }

    pub fn from_name(name: &str) -> Option<Board> {
        Board::ALL.into_iter().find(|b| b.name() == name)
    }

    /// Panel size in its native landscape orientation, in pixels.
    pub const fn panel_size(self) -> (u16, u16) {
        match self {
            Board::X4Pro | Board::X4 => (800, 480),
            Board::X3 => (792, 528),
        }
    }

    /// Compatibility class of the application image: Paperust names it in its descriptor as
    /// `paperust-<tag>`, and PapyriX in the tag `PAPYRIX-BOARD-V1:<tag>;`, which Paperust images
    /// carry too so that the PapyriX updater installs them.
    pub const fn firmware_tag(self) -> &'static str {
        match self {
            Board::X4Pro => "x4pro",
            Board::X4 | Board::X3 => "xteink_c3",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for board in Board::ALL {
            assert_eq!(Board::from_name(board.name()), Some(board));
        }
        assert_eq!(Board::from_name("sticky"), None);
    }

    #[test]
    fn c3_boards_share_one_image() {
        assert_eq!(Board::X3.firmware_tag(), Board::X4.firmware_tag());
        assert_ne!(Board::X4Pro.firmware_tag(), Board::X4.firmware_tag());
    }
}
