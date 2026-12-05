//! Background text extraction, so OCR (about 0.3 s per page) never blocks the
//! window. The worker gets decrypted bytes in memory and returns text; it
//! never touches the disk. Results are applied with `DocSpace::apply_text`.

use crate::error::DocsError;
use crate::text::{extract, Extracted};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

struct Job {
    id: String,
    bytes: Vec<u8>,
    mime: String,
}

pub struct TextResult {
    pub id: String,
    pub result: Result<Extracted, DocsError>,
}

pub struct TextWorker {
    jobs: Option<Sender<Job>>,
    results: Receiver<TextResult>,
    handle: Option<JoinHandle<()>>,
}

impl Default for TextWorker {
    fn default() -> Self {
        Self::start()
    }
}

impl TextWorker {
    pub fn start() -> Self {
        let (job_tx, job_rx) = channel::<Job>();
        let (res_tx, res_rx) = channel::<TextResult>();
        let handle = std::thread::Builder::new()
            .name("wikicraft-docs-text".into())
            .spawn(move || {
                for job in job_rx {
                    let result = extract(&job.bytes, &job.mime);
                    if res_tx.send(TextResult { id: job.id, result }).is_err() {
                        break;
                    }
                }
            })
            .ok();
        Self {
            jobs: Some(job_tx),
            results: res_rx,
            handle,
        }
    }

    /// Queue a document. Returns false if the worker is gone.
    pub fn submit(&self, id: &str, bytes: Vec<u8>, mime: &str) -> bool {
        self.jobs.as_ref().is_some_and(|tx| {
            tx.send(Job {
                id: id.to_string(),
                bytes,
                mime: mime.to_string(),
            })
            .is_ok()
        })
    }

    /// Finished results so far, without waiting.
    pub fn try_results(&self) -> Vec<TextResult> {
        self.results.try_iter().collect()
    }

    /// Wait up to `timeout` for the next result.
    pub fn wait(&self, timeout: Duration) -> Option<TextResult> {
        self.results.recv_timeout(timeout).ok()
    }
}

impl Drop for TextWorker {
    fn drop(&mut self) {
        self.jobs.take();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
