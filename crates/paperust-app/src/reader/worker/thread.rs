use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread::JoinHandle;
use std::time::Duration;

use paperust_layout::ContentParser;

use super::super::SizedFonts;
use super::{Batch, Gone, LayoutFonts, LayoutThread};
use crate::book::Book;

struct Job {
    parser: Box<Book>,
    fonts: LayoutFonts,
    pages: u32,
}

/// The thread of one open book. Dropped, it stops the batch it works on and waits for it: the
/// files of the book are closed then.
pub struct Worker {
    /// `None` only while the worker is dropped.
    jobs: Option<SyncSender<Job>>,
    batches: Receiver<Batch>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// How far the parser was when its batch began ([`ContentParser::progress`]); `None` while
    /// no batch is out.
    out: Option<(u64, u64)>,
}

impl Worker {
    /// Starts the thread; an error when there is no memory for its stack.
    pub fn start(options: LayoutThread) -> std::io::Result<Self> {
        let (jobs, jobs_in) = mpsc::sync_channel::<Job>(1);
        let (batches_out, batches) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread =
            std::thread::Builder::new().name("layout".into()).stack_size(options.stack_size).spawn(move || {
                for job in jobs_in {
                    if batches_out.send(run(job, &stopped)).is_err() {
                        break;
                    }
                }
                if let Some(at_end) = options.at_end {
                    at_end();
                }
            })?;
        Ok(Self { jobs: Some(jobs), batches, stop, thread: Some(thread), out: None })
    }

    /// How far the parser was when the batch that is out began, if one is.
    pub fn progress(&self) -> Option<(u64, u64)> {
        self.out
    }

    /// Gives the thread a batch of up to `pages` pages; none may be out. The parser comes back
    /// if the thread is gone.
    pub fn begin(&mut self, parser: Box<Book>, fonts: LayoutFonts, pages: u32) -> Result<(), Box<Book>> {
        debug_assert!(self.out.is_none());
        let progress = parser.progress();
        let job = Job { parser, fonts, pages };
        match &self.jobs {
            Some(jobs) => jobs.send(job).map_err(|unsent| unsent.0.parser)?,
            None => return Err(job.parser),
        }
        self.out = Some(progress);
        Ok(())
    }

    /// The batch that is out, waiting for it at most `wait`, or to its end without one. `None`:
    /// it still works. An error: the thread is gone, and the parser with it.
    pub fn take(&mut self, wait: Option<Duration>) -> Result<Option<Batch>, Gone> {
        let batch = match wait {
            Some(wait) => self.batches.recv_timeout(wait),
            None => self.batches.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match batch {
            Ok(batch) => {
                self.out = None;
                Ok(Some(batch))
            }
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => {
                self.out = None;
                Err(Gone)
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Ends the loop of the thread; a batch done meanwhile has its place in the queue.
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(job: Job, stop: &AtomicBool) -> Batch {
    let Job { mut parser, fonts, pages } = job;
    let family = &fonts.family;
    let sized = SizedFonts::new(family, fonts.id, fonts.sizes, fonts.base);
    let mut laid_out = Vec::new();
    let parsed = parser.parse_pages(
        &sized.measure(fonts.shaper),
        &mut |page| {
            // Measured without the glyphs the font file no longer gives: not kept.
            if !family.read_failed() {
                laid_out.push(page);
            }
        },
        pages,
        &mut || stop.load(Ordering::Relaxed),
    );
    Batch { parser, pages: laid_out, parsed }
}
