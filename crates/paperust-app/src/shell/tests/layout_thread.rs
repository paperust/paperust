//! The layout on a thread of its own (G10): the same files on the card as the layout in the idle
//! time of the shell's thread, whatever the reader does while a batch is out.

use super::*;

const THREAD: crate::LayoutThread = crate::LayoutThread { stack_size: 2 << 20, at_end: None };

const BOOKS: [&str; 5] = ["reference.txt", "features.md", "reference.fb2", "images.epub", "images.fb2.zip"];

fn shell_on(root: &std::path::Path, thread: bool, renderer: &mut Renderer) -> Shell {
    let mut shell = Shell::new(Arc::new(StdStorage), root, "test");
    if thread {
        shell.set_layout_thread(THREAD);
    }
    start(&mut shell, renderer);
    shell
}

fn lays_out(shell: &Shell) -> bool {
    shell.ctx.book.as_ref().is_some_and(|reader| reader.lays_out_on_thread())
}

/// The files of the book of the card `root`, with their bytes.
fn cache(root: &std::path::Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut found = std::collections::BTreeMap::new();
    let mut dirs = vec![root.join(crate::DATA_DIR).join("cache")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            if entry.path().is_dir() {
                dirs.push(entry.path());
            } else {
                found.insert(entry.path(), std::fs::read(entry.path()).unwrap());
            }
        }
    }
    found
}

#[test]
fn the_thread_leaves_the_files_the_loop_does() {
    let mut renderer = renderer();
    for book in BOOKS {
        let [on_loop, on_thread] = [false, true].map(|thread| {
            // The same folder for both: the pages name their pictures by path.
            let root = card_with(&format!("thread-files-{book}"), book);
            // And the same time of the book, which `cache.txt` keeps.
            let copy = std::fs::File::options().write(true).open(root.join(book)).unwrap();
            copy.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)).unwrap();
            drop(copy);
            let mut shell = shell_on(&root, thread, &mut renderer);
            press(&mut shell, &mut renderer, POWER);
            let mut seen = shell.book_is_complete();
            while shell.idle() {
                seen |= lays_out(&shell);
            }
            assert!(seen || !thread, "{book} is laid out on the thread");
            assert!(shell.book_is_complete() && !lays_out(&shell), "{book}: the thread ended with the layout");
            let known = shell.reading_position().unwrap().1;
            drop(shell);
            let files = cache(&root);
            std::fs::remove_dir_all(&root).unwrap();
            (known, files)
        });
        assert!(on_loop.0 > 0 && on_loop.1.len() > 1, "{book}: {on_loop:?}");
        assert_eq!(on_loop.0, on_thread.0, "{book}");
        assert_eq!(on_loop.1.keys().collect::<Vec<_>>(), on_thread.1.keys().collect::<Vec<_>>(), "{book}");
        for (path, bytes) in &on_loop.1 {
            assert!(on_thread.1[path] == *bytes, "{} differs", path.display());
        }
    }
}

#[test]
fn a_turn_past_the_pages_laid_out_waits_for_the_batch_that_is_out() {
    let mut renderer = renderer();
    let root = card("thread-turn");
    let mut shell = shell_on(&root, true, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    for page in 1..=40 {
        // A batch is given out before every turn, and is still out at most of them.
        shell.idle();
        press(&mut shell, &mut renderer, DOWN);
        let (current, known) = shell.reading_position().unwrap();
        assert_eq!(current, page);
        assert!(known > page + 2 || shell.book_is_complete());
    }
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn sleep_and_closing_stop_the_batch_and_the_layout_goes_on_where_it_was() {
    let mut renderer = renderer();
    let whole = card_with("thread-whole", "reference.epub");
    write_epub(&whole.join("reference.epub"), 30);
    let mut shell = shell_on(&whole, false, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    let expected = all_pages(&mut shell, &mut renderer);
    drop(shell);
    std::fs::remove_dir_all(&whole).unwrap();

    let root = card_with("thread-stops", "reference.epub");
    write_epub(&root.join("reference.epub"), 30);
    let mut shell = shell_on(&root, true, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    for round in 0..6 {
        for _ in 0..3 {
            shell.idle();
        }
        assert!(lays_out(&shell), "round {round}");
        match round % 3 {
            // Holding Power: the card may go down after this.
            0 => {
                assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Sleep);
                assert!(!lays_out(&shell));
                shell.start(&mut renderer, clock());
            }
            // The power goes.
            1 => {
                drop(shell);
                shell = shell_on(&root, true, &mut renderer);
            }
            // The layout stops and goes on in the same reader.
            _ => shell.ctx.book.as_mut().unwrap().stop_layout(),
        }
        assert!(shell.reading_position().is_some(), "round {round}: the book is open");
    }
    assert_eq!(all_pages(&mut shell, &mut renderer), expected);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_note_opens_while_a_batch_is_out() {
    let mut renderer = renderer();
    let root = notes_card("thread-note");
    let mut shell = shell_on(&root, true, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    shell.idle();
    let reader = shell.ctx.book.as_mut().unwrap();
    let notes = reader.page_notes().unwrap();
    let note = notes.first().expect("a note on the first page").note;
    assert!(!reader.note_pages(note).unwrap().pages.is_empty());
    while shell.idle() {}
    assert!(shell.book_is_complete());
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_layout_that_keeps_failing_lets_the_device_sleep() {
    let mut renderer = renderer();
    for thread in [false, true] {
        let root = card_with("thread-fails", "reference.epub");
        let book = root.join("reference.epub");
        write_epub(&book, 30);
        let mut shell = shell_on(&root, thread, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        assert!(shell.idle());
        // The file is cut under the open book, by another process: the card emulation of the
        // tests (tools/fatlock) keeps this one from writing an open file.
        assert!(std::process::Command::new("cp").arg("/dev/null").arg(&book).status().unwrap().success());
        while shell.idle() {}
        assert!(!shell.book_is_complete(), "the layout stops where the book does not read");
        let mut slept = false;
        for _ in 0..60 {
            wait(60_000);
            slept |= shell.idle_sleep(&mut renderer, clock()) == Action::Sleep;
            shell.idle();
        }
        assert!(slept, "thread: {thread}");
        assert!(!lays_out(&shell), "asleep, the thread does not start again");
        drop(shell);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
