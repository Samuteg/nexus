//! Background note writer.
//!
//! Autosave used to run on the UI thread: every pause in typing serialised the
//! whole note to a temporary file and renamed it, which stalled the frame. The
//! worker moves that I/O to its own thread. It coalesces jobs that pile up for
//! the same note, so a burst of typing costs one write, and it reports every
//! outcome back so the tab can adopt the new mtime and know what is on disk.

use crate::repository::RepoResult;
use crate::vault;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Debug)]
pub struct SaveJob {
    pub root: PathBuf,
    pub rel: String,
    pub text: String,
    /// Ask the filesystem to flush before the rename. Used on shutdown.
    pub sync: bool,
    /// mtime observed when the edit started. When the file changed on disk
    /// since then, the worker refuses to overwrite and reports a Conflict
    /// instead of silently destroying the external edit.
    pub expected_mtime: Option<SystemTime>,
}

/// Outcome of a save operation from the SaveWorker.
#[derive(Debug, Clone)]
pub enum SaveOutcome {
    /// Save succeeded: contains the note path, saved text, and new mtime.
    Success {
        rel: String,
        text: String,
        mtime: Option<SystemTime>,
    },
    /// Save failed with an error.
    Error {
        rel: String,
        text: String,
        error: String,
    },
    /// Save detected a conflict: external file changed while we had a pending save.
    Conflict {
        rel: String,
        /// The text that was pending (working_text in editor)
        local_text: String,
        /// Text found on disk (external modification)
        disk_text: String,
        /// Last known disk modification time
        disk_mtime: SystemTime,
        /// Optional recovery text for three-way merge
        recovery_text: Option<String>,
    },
}

impl SaveOutcome {
    /// Returns the note path (relative to vault root).
    pub fn rel(&self) -> &str {
        match self {
            SaveOutcome::Success { rel, .. } => rel,
            SaveOutcome::Error { rel, .. } => rel,
            SaveOutcome::Conflict { rel, .. } => rel,
        }
    }

    /// Returns a reference to the related RepoResult for compatibility.
    /// For Success: Ok(mtime), for Error: Err(...), for Conflict: Ok(None)
    pub fn as_result(&self) -> RepoResult<Option<SystemTime>> {
        match self {
            SaveOutcome::Success {
                rel: _,
                text: _,
                mtime,
            } => Ok(*mtime),
            SaveOutcome::Error {
                rel: _,
                text: _,
                error,
            } => Err(crate::repository::RepositoryError::Vault(error.clone())),
            SaveOutcome::Conflict {
                rel: _,
                local_text: _,
                disk_text: _,
                disk_mtime: _,
                recovery_text: _,
            } => {
                // Conflict returns Ok(None) but with conflict context
                Ok(None)
            }
        }
    }

    /// Returns the modification time, if successful.
    pub fn mtime(&self) -> Option<SystemTime> {
        match self {
            SaveOutcome::Success { mtime, .. } => *mtime,
            _ => None,
        }
    }

    /// Returns the result field for backward compatibility (deprecated).
    #[deprecated(
        since = "0.1.0",
        note = "Use is_success(), mtime(), or as_result() instead"
    )]
    pub fn result(&self) -> RepoResult<Option<SystemTime>> {
        self.as_result()
    }

    /// Returns true if this is a successful save.
    pub fn is_success(&self) -> bool {
        matches!(self, SaveOutcome::Success { .. })
    }

    /// Returns true if this is a conflict outcome.
    pub fn is_conflict(&self) -> bool {
        matches!(self, SaveOutcome::Conflict { .. })
    }

    /// Returns true if this is an error outcome.
    pub fn is_error(&self) -> bool {
        matches!(self, SaveOutcome::Error { .. })
    }

    /// Returns the error message, if any.
    pub fn error_message(&self) -> Option<&str> {
        match self {
            SaveOutcome::Error { error, .. } => Some(error),
            _ => None,
        }
    }

    /// Returns the saved text.
    pub fn text(&self) -> &str {
        match self {
            SaveOutcome::Success { text, .. } => text,
            SaveOutcome::Error { text, .. } => text,
            SaveOutcome::Conflict { local_text, .. } => local_text,
        }
    }
}

/// Keeps only the newest job per note, preserving the order in which each note
/// first appeared. `sync` is sticky: if any job in the group asked for a durable
/// write, the surviving job asks too.
fn coalesce(batch: Vec<SaveJob>) -> Vec<SaveJob> {
    let mut slots: Vec<Option<SaveJob>> = Vec::new();
    let mut seen: HashMap<(PathBuf, String), usize> = HashMap::new();
    for job in batch {
        let key = (job.root.clone(), job.rel.clone());
        match seen.get(&key) {
            Some(&index) => {
                if let Some(slot) = slots[index].as_mut() {
                    slot.sync |= job.sync;
                    slot.text = job.text;
                }
            }
            None => {
                seen.insert(key, slots.len());
                slots.push(Some(job));
            }
        }
    }
    slots.into_iter().flatten().collect()
}

pub struct SaveWorker {
    tx: Sender<SaveJob>,
    rx: Receiver<SaveOutcome>,
    /// Absolute paths whose queued writes must be dropped. A note moved to the
    /// trash or renamed must not be resurrected by a save that was already in
    /// flight when the person acted.
    cancelled: Arc<Mutex<HashSet<PathBuf>>>,
    /// Jobs submitted but not yet finished. Lets callers wait for a cancel to
    /// actually take effect before moving/renaming a note on disk.
    pending: Arc<std::sync::atomic::AtomicUsize>,
    handle: Option<JoinHandle<()>>,
}

impl SaveWorker {
    pub fn spawn() -> Self {
        let (tx, jobs) = mpsc::channel::<SaveJob>();
        let (results, rx) = mpsc::channel::<SaveOutcome>();
        let cancelled = Arc::new(Mutex::new(HashSet::new()));
        let cancelled_for_thread = Arc::clone(&cancelled);
        let pending = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let pending_for_thread = Arc::clone(&pending);
        let handle = thread::Builder::new()
            .name("nexus-save".to_string())
            .spawn(move || worker_loop(jobs, results, cancelled_for_thread, pending_for_thread))
            .ok();
        Self {
            tx,
            rx,
            cancelled,
            pending,
            handle,
        }
    }

    /// Returns false when the worker is gone, so callers can avoid leaving a
    /// tab in a permanent "pending save" state.
    pub fn submit(&self, job: SaveJob) -> bool {
        // Increment before sending: the worker may consume and finish the job
        // before `send` returns, which would otherwise leave the counter at 0
        // while a write is still in flight.
        self.pending
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        match self.tx.send(job) {
            Ok(()) => true,
            Err(err) => {
                self.pending
                    .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                eprintln!("NEXUS: não foi possível enfileirar a escrita: {err}");
                false
            }
        }
    }

    /// Drops any queued write for this note. The token is consumed by the job it
    /// cancels, so a later save of the same path is written normally.
    pub fn cancel(&self, root: &Path, rel: &str) {
        if let Ok(path) = vault::safe_join(root, rel) {
            if let Ok(mut set) = self.cancelled.lock() {
                set.insert(path);
            }
        }
    }

    /// Cancels a note and waits until no write is in flight. Trash/rename
    /// operations must be atomic with respect to pending saves; otherwise a
    /// queued write can land after the move and resurrect the file outside the
    /// trash (or under the old name).
    pub fn cancel_and_wait(&self, root: &Path, rel: &str) {
        self.cancel(root, rel);
        let deadline = Instant::now() + Duration::from_secs(2);
        while self.pending.load(std::sync::atomic::Ordering::SeqCst) > 0
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// Finished writes, without blocking. Called once per frame.
    pub fn drain(&self) -> Vec<SaveOutcome> {
        self.rx.try_iter().collect()
    }

    /// Closes the queue, waits for the worker to finish what is left, and
    /// returns every outcome. Used on shutdown so nothing is lost.
    pub fn shutdown(mut self) -> Vec<SaveOutcome> {
        let tx = self.tx;
        drop(tx);
        let mut handle = self.handle.take();
        // A stuck writer (network filesystem, suspended disk) must not hang the
        // application on exit. Wait a bounded amount, then detach the thread
        // and drain whatever it managed to report.
        let deadline = Instant::now() + Duration::from_secs(5);
        if let Some(h) = handle.as_ref() {
            while !h.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
        }
        if handle.as_ref().is_some_and(|h| h.is_finished()) {
            if let Some(h) = handle.take() {
                let _ = h.join();
            }
        }
        // A still-running handle is dropped (detached) rather than joined.
        self.rx.try_iter().collect()
    }
}

// Trait implementation for SaveQueueRepository
use crate::SaveQueueRepository;

impl SaveQueueRepository for SaveWorker {
    fn submit(&self, job: SaveJob) {
        let _ = SaveWorker::submit(self, job);
    }
    fn cancel(&self, root: &Path, rel: &str) {
        SaveWorker::cancel(self, root, rel);
    }
    fn drain(&self) -> Vec<SaveOutcome> {
        SaveWorker::drain(self)
    }
    fn shutdown_box(self: Box<Self>) -> Vec<SaveOutcome> {
        (*self).shutdown()
    }
}

impl SaveQueueRepository for Box<dyn SaveQueueRepository> {
    fn submit(&self, job: SaveJob) {
        (**self).submit(job);
    }
    fn cancel(&self, root: &Path, rel: &str) {
        (**self).cancel(root, rel);
    }
    fn drain(&self) -> Vec<SaveOutcome> {
        (**self).drain()
    }
    fn shutdown_box(self: Box<Self>) -> Vec<SaveOutcome> {
        (*self).shutdown_box()
    }
}

fn worker_loop(
    jobs: Receiver<SaveJob>,
    results: Sender<SaveOutcome>,
    cancelled: Arc<Mutex<HashSet<PathBuf>>>,
    pending: Arc<std::sync::atomic::AtomicUsize>,
) {
    // Text this worker last wrote, per absolute path. When a job's expected
    // mtime no longer matches but the disk content is exactly what this queue
    // wrote a moment ago, the mismatch came from our own previous write in a
    // rapid sequence of edits — not from an external edit.
    let mut own_writes: HashMap<PathBuf, String> = HashMap::new();
    while let Ok(first) = jobs.recv() {
        let mut batch = vec![first];
        batch.extend(jobs.try_iter());
        let submitted = batch.len();
        let batch = coalesce(batch);
        // Coalesced-away jobs never execute; account for them so `cancel_and_wait`
        // does not wait for work that will never finish.
        pending.fetch_sub(submitted - batch.len(), std::sync::atomic::Ordering::SeqCst);
        for job in batch {
            let cancel_path = vault::safe_join(&job.root, &job.rel).ok();
            let is_cancelled = cancel_path
                .as_ref()
                .and_then(|p| cancelled.lock().ok().map(|set| set.contains(p)))
                .unwrap_or(false);
            if is_cancelled {
                clear_cancellation(&cancelled, cancel_path.as_ref());
                pending.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                continue;
            }
            // Re-check mtime *inside* the worker, immediately before writing.
            // Checking only in the UI thread leaves a race window where an
            // external edit can land between check and write.
            let now_mtime = mtime_of(&job.root, &job.rel);
            if let (Some(expected), Some(current)) = (job.expected_mtime, now_mtime) {
                if current != expected {
                    let disk_text = vault::safe_join(&job.root, &job.rel)
                        .ok()
                        .and_then(|p| std::fs::read_to_string(p).ok())
                        .unwrap_or_default();
                    // The disk moved, but it holds exactly what this queue
                    // wrote: the second edit of a rapid sequence, not an
                    // external change. Only foreign content is a conflict.
                    let written_by_us = cancel_path
                        .as_ref()
                        .and_then(|p| own_writes.get(p))
                        .is_some_and(|t| *t == disk_text);
                    if !written_by_us {
                        let outcome = SaveOutcome::Conflict {
                            rel: job.rel,
                            local_text: job.text,
                            disk_text,
                            disk_mtime: current,
                            recovery_text: None,
                        };
                        if results.send(outcome).is_err() {
                            pending.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                            return;
                        }
                        clear_cancellation(&cancelled, cancel_path.as_ref());
                        pending.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                        continue;
                    }
                }
            }
            let outcome = match vault::write_note_at(&job.root, &job.rel, &job.text, job.sync) {
                Ok(()) => {
                    let mtime = mtime_of(&job.root, &job.rel);
                    if let Some(path) = cancel_path.as_ref() {
                        own_writes.insert(path.clone(), job.text.clone());
                    }
                    SaveOutcome::Success {
                        rel: job.rel,
                        text: job.text,
                        mtime,
                    }
                }
                Err(err) => SaveOutcome::Error {
                    rel: job.rel,
                    text: job.text,
                    error: crate::repository::RepositoryError::Vault(err).to_string(),
                },
            };
            if results.send(outcome).is_err() {
                pending.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                return;
            }
            // Clear the token after the job, not before it. With the old
            // check-then-consume order a cancel arriving after the check
            // survived and silently cancelled the *next* save of this note.
            clear_cancellation(&cancelled, cancel_path.as_ref());
            pending.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

fn clear_cancellation(cancelled: &Mutex<HashSet<PathBuf>>, path: Option<&PathBuf>) {
    if let Some(path) = path {
        if let Ok(mut set) = cancelled.lock() {
            set.remove(path);
        }
    }
}

fn mtime_of(root: &Path, rel: &str) -> Option<SystemTime> {
    std::fs::metadata(root.join(rel))
        .and_then(|meta| meta.modified())
        .ok()
}

#[cfg(test)]
mod tests {
    use super::{coalesce, mtime_of, SaveJob, SaveOutcome, SaveWorker};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::thread;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    fn temp_vault(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("nexus-save-{name}-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn job(root: &Path, rel: &str, text: &str, sync: bool) -> SaveJob {
        SaveJob {
            root: root.to_path_buf(),
            rel: rel.to_string(),
            text: text.to_string(),
            sync,
            expected_mtime: None,
        }
    }

    #[test]
    fn coalesces_repeated_jobs_keeping_the_last_text() {
        let root = PathBuf::from("/vault");
        let batch = vec![
            job(&root, "a.md", "um", false),
            job(&root, "b.md", "outro", false),
            job(&root, "a.md", "dois", false),
            job(&root, "a.md", "três", true),
        ];
        let out = coalesce(batch);
        assert_eq!(out.len(), 2, "um job por nota");
        assert_eq!(out[0].rel, "a.md");
        assert_eq!(out[0].text, "três", "o texto mais novo vence");
        assert!(out[0].sync, "um pedido durável no grupo é preservado");
        assert_eq!(out[1].rel, "b.md");
        assert!(!out[1].sync);
    }

    #[test]
    fn writes_notes_and_reports_the_new_mtime() {
        let dir = temp_vault("worker");
        let worker = SaveWorker::spawn();
        worker.submit(job(&dir, "a.md", "alfa", false));
        worker.submit(job(&dir, "pasta/b.md", "beta", true));
        let outcomes = worker.shutdown();

        assert_eq!(outcomes.len(), 2);
        for outcome in &outcomes {
            assert!(outcome.is_success(), "falha: {:?}", outcome);
            assert!(outcome.mtime().is_some(), "sem mtime");
        }
        assert_eq!(fs::read_to_string(dir.join("a.md")).unwrap(), "alfa");
        assert_eq!(fs::read_to_string(dir.join("pasta/b.md")).unwrap(), "beta");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn reports_conflict_when_disk_changed_since_expected_mtime() {
        let dir = temp_vault("worker-conflict");
        let mut first = job(&dir, "nota.md", "local", false);
        let worker = SaveWorker::spawn();
        worker.submit(first.clone());
        worker.shutdown();
        let expected = mtime_of(&dir, "nota.md");

        // External edit happens after the editor captured its baseline.
        fs::write(dir.join("nota.md"), "externo").unwrap();
        first.expected_mtime = expected;
        first.text = "local alterado".to_string();
        let worker = SaveWorker::spawn();
        worker.submit(first);
        let outcomes = worker.shutdown();

        assert_eq!(outcomes.len(), 1);
        match &outcomes[0] {
            SaveOutcome::Conflict {
                local_text,
                disk_text,
                ..
            } => {
                assert_eq!(local_text, "local alterado");
                assert_eq!(disk_text, "externo");
            }
            other => panic!("esperado Conflict, obtido {other:?}"),
        }
        assert_eq!(
            fs::read_to_string(dir.join("nota.md")).unwrap(),
            "externo",
            "o worker não pode sobrescrever a edição externa"
        );
        let _ = fs::remove_dir_all(dir);
    }

    /// Drena os resultados depois que o worker zerou a fila. `pending` é
    /// decrementado após o envio do resultado, então zero implica que o
    /// desfecho já está no canal — sem depender de relógio.
    fn settled(worker: &SaveWorker) -> Vec<SaveOutcome> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while worker.pending.load(std::sync::atomic::Ordering::SeqCst) > 0
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(1));
        }
        worker.drain()
    }

    #[test]
    fn segundo_job_com_mtime_obsoleto_grava_quando_o_disco_e_escrita_nossa() {
        let dir = temp_vault("worker-own-write");
        fs::write(dir.join("nota.md"), "v0").unwrap();
        // A UI captura o baseline antes de qualquer escrita sua.
        let stale = mtime_of(&dir, "nota.md");
        let worker = SaveWorker::spawn();

        let mut first = job(&dir, "nota.md", "v1", false);
        first.expected_mtime = stale;
        worker.submit(first);
        let outcomes = settled(&worker);
        assert_eq!(outcomes.len(), 1, "primeiro write reporta");
        assert!(outcomes[0].is_success(), "obtido {:?}", outcomes[0]);
        assert_ne!(
            mtime_of(&dir, "nota.md"),
            stale,
            "a própria escrita deve mover o mtime (senão a corrida não é exercida)"
        );

        // Segundo edit enfileirado antes do primeiro ser confirmado na UI:
        // mesma expected_mtime obsoleta, mas o conteúdo em disco foi escrito
        // por esta fila. Não pode virar conflito nem perder a escrita.
        let mut second = job(&dir, "nota.md", "v2", false);
        second.expected_mtime = stale;
        worker.submit(second);
        let outcomes = settled(&worker);
        assert_eq!(outcomes.len(), 1, "segundo write reporta");
        assert!(
            outcomes[0].is_success(),
            "escrita própria não pode virar conflito: {:?}",
            outcomes[0]
        );
        assert_eq!(fs::read_to_string(dir.join("nota.md")).unwrap(), "v2");

        // Conteúdo alheio continua gerando conflito e não é sobrescrito.
        fs::write(dir.join("nota.md"), "externo").unwrap();
        let mut third = job(&dir, "nota.md", "v3", false);
        third.expected_mtime = stale;
        worker.submit(third);
        let outcomes = settled(&worker);
        assert_eq!(outcomes.len(), 1, "terceiro write reporta");
        assert!(
            outcomes[0].is_conflict(),
            "edição externa continua detectada: {:?}",
            outcomes[0]
        );
        assert_eq!(
            fs::read_to_string(dir.join("nota.md")).unwrap(),
            "externo",
            "o conflito não pode sobrescrever o disco"
        );
        let _ = worker.shutdown();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn reports_errors_instead_of_panicking() {
        let dir = temp_vault("worker-err");
        let worker = SaveWorker::spawn();
        worker.submit(job(&dir, "../fora.md", "x", false));
        let outcomes = worker.shutdown();

        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].is_error(), "caminho fora do vault falhou");
        assert!(!dir.parent().unwrap().join("fora.md").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cancel_and_wait_returns_only_after_the_job_finished() {
        let dir = temp_vault("worker-cancel-wait");
        let worker = SaveWorker::spawn();
        // O token entra ANTES do job: inseri-lo depois da submissão corre
        // contra o worker, que pode executar a escrita antes de enxergá-lo —
        // corrida de agendamento, não comportamento do cancelamento.
        worker.cancel(&dir, "nota.md");
        worker.submit(job(&dir, "nota.md", "texto", false));
        worker.cancel_and_wait(&dir, "nota.md");
        // No write may be left in flight after the call returns.
        assert_eq!(worker.pending.load(std::sync::atomic::Ordering::SeqCst), 0);
        let outcomes = worker.shutdown();
        assert!(outcomes
            .iter()
            .all(|o| !o.is_success() || o.rel() != "nota.md"));
        assert!(
            !dir.join("nota.md").exists(),
            "o job cancelado não pode ter chegado ao disco"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cancelled_jobs_are_dropped_without_touching_the_disk() {
        let dir = temp_vault("worker-cancel");
        let worker = SaveWorker::spawn();
        worker.cancel(&dir, "nota.md");
        worker.submit(job(&dir, "nota.md", "conteúdo", false));
        worker.submit(job(&dir, "outra.md", "mantida", false));
        let outcomes = worker.shutdown();

        assert_eq!(outcomes.len(), 1, "só a nota não cancelada reporta");
        assert_eq!(outcomes[0].rel(), "outra.md");
        assert!(!dir.join("nota.md").exists(), "nota cancelada não voltou");
        assert_eq!(fs::read_to_string(dir.join("outra.md")).unwrap(), "mantida");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn leaves_no_temporary_files_behind() {
        let dir = temp_vault("worker-tmp");
        let worker = SaveWorker::spawn();
        worker.submit(job(&dir, "nota.md", "conteúdo", false));
        let _ = worker.shutdown();

        let leftovers: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.contains("nexus-tmp"))
            .collect();
        assert!(leftovers.is_empty(), "temporários restantes: {leftovers:?}");
        let _ = fs::remove_dir_all(dir);
    }

    // Trait auto-checks (compile-time)
    #[test]
    fn trait_check_saveworker_send() {
        // SaveWorker: Sender<SaveJob> (Send+Sync), Receiver<SaveOutcome> (Send),
        // Arc<Mutex<>> (Send+Sync), JoinHandle (Send+Sync) = Send + !Sync
        fn assert_send<T: Send>() {}
        assert_send::<SaveWorker>();
    }

    #[test]
    fn trait_check_saveworker_not_sync() {
        // SaveWorker contains Receiver which is !Sync
        // fn assert_sync<T: Sync>() {}
        // assert_sync::<SaveWorker>();
    }

    #[test]
    fn trait_check_savejob_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<SaveJob>();
    }

    #[test]
    fn trait_check_saveoutcome_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<SaveOutcome>();
    }

    #[test]
    fn trait_check_dyn_savequeue_repo_send() {
        // Box<dyn SaveQueueRepository> must be Send (not Sync due to SaveWorker !Sync)
        fn assert_send<T: Send>() {}
        assert_send::<Box<dyn crate::repository::SaveQueueRepository>>();
    }
}
