//! What can go wrong with a book, a page or a font, and how the message screen says it.

use std::io;
use std::path::PathBuf;

use crate::strings::{Language, Text};

/// An error the reader shows on the message screen, under "Cannot read".
#[derive(Debug)]
pub enum AppError {
    /// The book file does not open: gone from the card, or not of its format.
    BookGone(io::Error),
    /// The archive chosen in the library does not open.
    Archive(io::Error),
    /// The parser gave up on the content of the book.
    Unreadable,
    /// The book has no page of text.
    EmptyBook,
    /// Laying out stopped making pages.
    Layout,
    /// A page of the page cache does not read back. The cache is rebuilt when the book opens
    /// again; while it is open, the error is shown.
    CacheCorrupt(io::Error),
    /// A working file of the book could not be written.
    Io(WorkFile, io::Error),
    /// A font from the card does not load; the built-in font is used instead, so this is never
    /// shown.
    Font(PathBuf, FontFault),
    /// The file of the family from the card the book is laid out and drawn with stopped reading
    /// (the card was removed): the book opens again with the built-in font, so this is shown
    /// only when that fails too.
    FontLost,
    /// A screen of the open book without one; never shown.
    NoBook,
}

/// A working file of a book on the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkFile {
    /// The page cache, the chapters found and the state of the cache.
    Cache,
    Bookmarks,
}

/// Why a font from the card does not load.
#[derive(Debug)]
pub enum FontFault {
    /// Not a name of a family.
    Name,
    Io(io::Error),
    TooLarge,
    /// No block of the font's size is left.
    NoMemory(std::collections::TryReserveError),
    Format(paperust_fonts::FontError),
}

impl std::fmt::Display for FontFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FontFault::Name => write!(f, "not a font name"),
            FontFault::Io(error) => write!(f, "{error}"),
            FontFault::TooLarge => write!(f, "too large"),
            FontFault::NoMemory(error) => write!(f, "{error}"),
            FontFault::Format(error) => write!(f, "{error}"),
        }
    }
}

impl AppError {
    /// The message under the title of the message screen.
    pub fn message(&self, language: Language) -> String {
        match self {
            AppError::BookGone(error) => format!("cannot open: {error}"),
            AppError::Archive(error) => format!("cannot open the archive: {error}"),
            AppError::Unreadable => Text::CannotReadBook.get(language).to_string(),
            AppError::EmptyBook => Text::EmptyBook.get(language).to_string(),
            AppError::Layout => "pagination made no progress".to_string(),
            AppError::CacheCorrupt(error) | AppError::Io(WorkFile::Cache, error) => format!("cache: {error}"),
            AppError::Io(WorkFile::Bookmarks, error) => format!("bookmarks: {error}"),
            AppError::Font(path, FontFault::Name) => format!("not a font name: {}", path.display()),
            AppError::Font(path, fault) => format!("{}: {fault}", path.display()),
            AppError::FontLost => "the font cannot be read".to_string(),
            AppError::NoBook => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_messages_name_the_fault() {
        let gone = || io::Error::new(io::ErrorKind::NotFound, "gone");
        assert_eq!(AppError::BookGone(gone()).message(Language::English), "cannot open: gone");
        assert_eq!(AppError::Io(WorkFile::Cache, gone()).message(Language::Russian), "cache: gone");
        assert_eq!(AppError::CacheCorrupt(gone()).message(Language::English), "cache: gone");
        assert_eq!(AppError::Io(WorkFile::Bookmarks, gone()).message(Language::English), "bookmarks: gone");
        // What the reader can act on is in the language of the interface.
        assert_eq!(AppError::EmptyBook.message(Language::Russian), "в книге нет текста");
        assert_eq!(AppError::Unreadable.message(Language::English), "cannot read the book");
        assert_eq!(
            AppError::Font("Serif".into(), FontFault::Name).message(Language::English),
            "not a font name: Serif"
        );
    }
}
