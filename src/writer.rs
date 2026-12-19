use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
};

#[cfg(any(debug_assertions, test))]
use std::time::{Duration, Instant};

use crate::storage::History;

type Job = Box<dyn FnOnce(&mut History) + Send + 'static>;

pub(crate) struct Writer {
    sender: Option<SyncSender<Job>>,
    pending: Arc<AtomicUsize>,
    thread: Option<JoinHandle<()>>,
}

impl Writer {
    pub(crate) fn spawn(history: History, capacity: usize) -> Result<Self, String> {
        let (sender, receiver) = mpsc::sync_channel::<Job>(capacity.max(1));
        let pending = Arc::new(AtomicUsize::new(0));
        let worker_pending = Arc::clone(&pending);
        let thread = thread::Builder::new()
            .name("shortcutbuddy-db-writer".into())
            .spawn(move || {
                let mut history = history;
                while let Ok(job) = receiver.recv() {
                    job(&mut history);
                    worker_pending.fetch_sub(1, Ordering::SeqCst);
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            sender: Some(sender),
            pending,
            thread: Some(thread),
        })
    }

    pub(crate) fn try_enqueue(&self, job: impl FnOnce(&mut History) + Send + 'static) -> bool {
        let Some(sender) = &self.sender else {
            return false;
        };
        self.pending.fetch_add(1, Ordering::SeqCst);
        match sender.try_send(Box::new(job)) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                self.pending.fetch_sub(1, Ordering::SeqCst);
                false
            }
        }
    }

    pub(crate) fn enqueue(&self, job: impl FnOnce(&mut History) + Send + 'static) -> bool {
        let Some(sender) = &self.sender else {
            return false;
        };
        self.pending.fetch_add(1, Ordering::SeqCst);
        match sender.send(Box::new(job)) {
            Ok(()) => true,
            Err(_) => {
                self.pending.fetch_sub(1, Ordering::SeqCst);
                false
            }
        }
    }

    pub(crate) fn pending(&self) -> usize {
        self.pending.load(Ordering::SeqCst)
    }

    #[cfg(any(debug_assertions, test))]
    pub(crate) fn flush(&self) -> bool {
        let (sender, receiver) = mpsc::sync_channel(1);
        if !self.enqueue(move |_| {
            let _ = sender.send(());
        }) {
            return false;
        }
        if receiver.recv_timeout(Duration::from_secs(5)).is_err() {
            return false;
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.pending() != 0 {
            if Instant::now() >= deadline {
                return false;
            }
            thread::yield_now();
        }
        true
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::ContentKind;
    use crate::crypto::{self, Cipher};
    use std::{
        path::PathBuf,
        sync::atomic::AtomicBool,
        time::{SystemTime, UNIX_EPOCH},
    };

    struct TempDb(PathBuf);

    impl TempDb {
        fn new() -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            Self(std::env::temp_dir().join(format!(
                "shortcutbuddy-writer-test-{}-{unique}.sqlite",
                std::process::id()
            )))
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
            let _ = std::fs::remove_file(self.0.with_extension("sqlite-wal"));
            let _ = std::fs::remove_file(self.0.with_extension("sqlite-shm"));
        }
    }

    fn cipher() -> Cipher {
        Cipher::from_key(&[7; crypto::KEY_BYTES])
    }

    fn open_pair(db: &TempDb) -> (History, Writer) {
        let reader = History::open(&db.0, cipher()).unwrap();
        let writer_history = History::open_writer(&db.0, cipher()).unwrap();
        (reader, Writer::spawn(writer_history, 4).unwrap())
    }

    #[test]
    fn jobs_run_fifo_and_shutdown_drains_before_closing() {
        let db = TempDb::new();
        let (reader, writer) = open_pair(&db);
        let completed = Arc::new(AtomicUsize::new(0));
        for text in ["first", "second", "third"] {
            let completed = Arc::clone(&completed);
            assert!(writer.enqueue(move |history| {
                history.capture_text(text).unwrap();
                completed.fetch_add(1, Ordering::SeqCst);
            }));
        }
        drop(writer);
        assert_eq!(completed.load(Ordering::SeqCst), 3);

        let entries = reader.entries().unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.text.as_str())
                .collect::<Vec<_>>(),
            ["third", "second", "first"]
        );
        assert!(
            entries
                .iter()
                .all(|entry| entry.kind == ContentKind::PlainText)
        );
    }

    #[test]
    fn try_enqueue_reports_a_full_queue_without_blocking_and_recovers() {
        let db = TempDb::new();
        let (_, writer) = open_pair(&db);
        let (started_sender, started_receiver) = mpsc::channel();
        let (release_sender, release_receiver) = mpsc::channel::<()>();
        assert!(writer.enqueue(move |_| {
            let _ = started_sender.send(());
            let _ = release_receiver.recv();
        }));
        started_receiver.recv().unwrap();

        // Capacity is four: fill the remaining slots and verify the next try fails.
        for _ in 0..4 {
            assert!(writer.try_enqueue(|_| {}));
        }
        let rejected = Arc::new(AtomicBool::new(false));
        let rejected_flag = Arc::clone(&rejected);
        let accepted = writer.try_enqueue(move |_| {
            rejected_flag.store(true, Ordering::SeqCst);
        });
        assert!(!accepted);
        assert!(!rejected.load(Ordering::SeqCst));

        release_sender.send(()).unwrap();
        assert!(writer.flush());
        assert!(!rejected.load(Ordering::SeqCst));
        assert_eq!(writer.pending(), 0);
    }

    #[test]
    fn a_failing_job_does_not_stop_later_writes() {
        let db = TempDb::new();
        let (reader, writer) = open_pair(&db);
        let (result_sender, result_receiver) = mpsc::channel();
        assert!(writer.enqueue(move |history| {
            let result = history
                .update_snippet(999, &crate::snippets::draft("x", "y", "").unwrap())
                .map(|saved| saved.is_some())
                .map_err(|_| ());
            let _ = result_sender.send(result);
        }));
        assert!(writer.enqueue(|history| {
            history.capture_text("after failure").unwrap();
        }));
        assert!(writer.flush());
        assert_eq!(result_receiver.recv().unwrap(), Ok(false));
        assert_eq!(reader.entries().unwrap()[0].text, "after failure");
    }
}
