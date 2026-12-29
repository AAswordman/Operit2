use super::*;
use operit_host_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Barrier, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Maps the fixture's VFS paths onto its in-memory backend.
fn filesystem(host: Arc<TestFileSystemHost>) -> Arc<VisualFileSystem> {
    Arc::new(VisualFileSystem::builtinOnly(host, "/app/data".into(), "/app/workspaces".into()))
}

/// Serializes tests that bind the process-global AppLogger state.
static GLOBAL_LOG_TEST_LOCK: Mutex<()> = Mutex::new(());

/// Locks the shared logger fixture for one test.
fn global_log_guard() -> std::sync::MutexGuard<'static, ()> {
    GLOBAL_LOG_TEST_LOCK
        .lock()
        .expect("AppLogger test mutex poisoned")
}

/// Gates appends so a test can park one writer inside the host file write.
struct WriteGate {
    state: Mutex<(bool, bool)>, // (entered, proceed)
    cv: Condvar,
}

impl WriteGate {
    /// Creates a closed writer gate.
    fn new() -> Self {
        Self {
            state: Mutex::new((false, false)),
            cv: Condvar::new(),
        }
    }

    /// Called by the gated writer: announce entry, then wait for release.
    fn wait_until_released(&self) {
        let mut state = self.state.lock().unwrap();
        state.0 = true;
        self.cv.notify_all();
        while !state.1 {
            state = self.cv.wait(state).unwrap();
        }
    }

    /// Waits until a writer enters the gate; false if none arrives in time.
    fn wait_entered(&self, timeout: Duration) -> bool {
        let mut state = self.state.lock().unwrap();
        let deadline = Instant::now() + timeout;
        while !state.0 {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (guard, _timed_out) = self.cv.wait_timeout(state, deadline - now).unwrap();
            state = guard;
        }
        true
    }

    /// Releases the parked writer.
    fn release(&self) {
        let mut state = self.state.lock().unwrap();
        state.1 = true;
        self.cv.notify_all();
    }
}

#[derive(Default)]
struct TestFiles {
    files: HashMap<String, String>,
    directories: HashSet<String>,
    append_handles: HashMap<String, usize>,
}

#[derive(Default)]
struct TestFileSystemHost {
    storage: Arc<Mutex<TestFiles>>,
    fail_inspect: bool,
    fail_directory: bool,
    fail_write: Option<String>,
    append_count: Arc<std::sync::atomic::AtomicUsize>,
    open_count: std::sync::atomic::AtomicUsize,
    inspect_count: std::sync::atomic::AtomicUsize,
    fail_append: Arc<std::sync::atomic::AtomicBool>,
    fail_move: Option<String>,
    write_gate: Option<Arc<WriteGate>>,
    move_gate: Option<Arc<WriteGate>>,
}

/// Models an open descriptor with its own length and the shared file contents.
struct TestAppendHandle {
    storage: Arc<Mutex<TestFiles>>,
    path: String,
    length: u64,
    append_count: Arc<std::sync::atomic::AtomicUsize>,
    fail_append: Arc<std::sync::atomic::AtomicBool>,
    write_gate: Option<Arc<WriteGate>>,
}

impl Drop for TestAppendHandle {
    /// Releases the descriptor so lifecycle operations can safely replace the file.
    fn drop(&mut self) {
        *self
            .storage
            .lock()
            .unwrap()
            .append_handles
            .get_mut(&self.path)
            .unwrap() -= 1;
    }
}

impl FileAppendHandle for TestAppendHandle {
    /// Returns the byte count cached by the append descriptor.
    fn byteLength(&self) -> u64 {
        self.length
    }

    /// Writes through the descriptor, including a partial-write failure injection.
    fn append(&mut self, content: &[u8]) -> HostResult<()> {
        if let Some(gate) = &self.write_gate {
            gate.wait_until_released();
        }
        self.append_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut storage = self.storage.lock().unwrap();
        let file = storage.files.get_mut(&self.path).unwrap();
        if self
            .fail_append
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            file.push_str(std::str::from_utf8(&content[..1]).unwrap());
            return Err(HostError::new("Partial append failure"));
        }
        file.push_str(std::str::from_utf8(content).unwrap());
        self.length += content.len() as u64;
        Ok(())
    }
}

#[operit_host_api::async_trait]
impl FileSystemHost for TestFileSystemHost {
    /// Opens a descriptor once and shares the test storage with it.
    fn openAppendFile(&self, path: &str) -> HostResult<Box<dyn FileAppendHandle>> {
        if self.fail_write.as_deref() == Some(path) {
            return Err(HostError::new("Permission denied writing file"));
        }
        self.open_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut storage = self.storage.lock().unwrap();
        let length = storage.files.entry(path.into()).or_default().len() as u64;
        *storage.append_handles.entry(path.into()).or_default() += 1;
        Ok(Box::new(TestAppendHandle {
            storage: self.storage.clone(),
            path: path.into(),
            length,
            append_count: self.append_count.clone(),
            fail_append: self.fail_append.clone(),
            write_gate: self.write_gate.clone(),
        }))
    }
    /// Returns the test host label.
    fn envLabel(&self) -> &str {
        "test"
    }

    /// Describes the in-memory test host.
    fn environmentDescriptor(&self) -> HostEnvironmentDescriptor {
        HostEnvironmentDescriptor::linux()
    }

    /// Inspects the in-memory files and directories.
    fn fileExists(&self, path: &str) -> HostResult<FileExistence> {
        self.inspect_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if self.fail_inspect {
            return Err(HostError::new("Permission denied inspecting file"));
        }
        let storage = self.storage.lock().unwrap();
        let is_directory = storage.directories.contains(path);
        let file = storage.files.get(path);
        Ok(FileExistence {
            exists: is_directory || file.is_some(),
            isDirectory: is_directory,
            size: file.map_or(0, |content| content.len() as i64),
        })
    }

    /// Creates the test log directory or reports the injected failure.
    fn makeDirectory(&self, path: &str, createParents: bool) -> HostResult<()> {
        assert!(
            createParents,
            "first-launch logs require recursive creation"
        );
        if self.fail_directory {
            return Err(HostError::new("Permission denied creating directory"));
        }
        self.storage.lock().unwrap().directories.insert(path.into());
        Ok(())
    }

    /// Writes test records and applies configured writer gates.
    fn writeFile(&self, path: &str, content: &str, append: bool) -> HostResult<()> {
        if self.fail_write.as_deref() == Some(path) {
            return Err(HostError::new("Permission denied writing file"));
        }
        if append {
            if let Some(gate) = &self.write_gate {
                gate.wait_until_released();
            }
        }
        let parent = std::path::Path::new(path).parent().unwrap();
        let mut storage = self.storage.lock().unwrap();
        if !append && storage.append_handles.get(path).copied().unwrap_or(0) != 0 {
            return Err(HostError::new("File still has an open append descriptor"));
        }
        if !storage.directories.contains(parent.to_str().unwrap()) {
            return Err(HostError::new("Parent directory does not exist"));
        }
        if append {
            self.append_count
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            storage
                .files
                .entry(path.into())
                .or_default()
                .push_str(content);
        } else {
            storage.files.insert(path.into(), content.into());
        }
        Ok(())
    }

    /// Implements the validatePath operation for the logger.
    fn validatePath(&self, _path: &str, _paramName: &str) -> HostResult<()> {
        unreachable!("unrelated file-system operation")
    }

    /// Implements the listFiles operation for the logger.
    fn listFiles(&self, _path: &str) -> HostResult<Vec<FileEntry>> {
        unreachable!("unrelated file-system operation")
    }

    /// Returns the requested in-memory log contents.
    fn readFile(&self, path: &str) -> HostResult<String> {
        self.storage
            .lock()
            .unwrap()
            .files
            .get(path)
            .cloned()
            .ok_or_else(|| HostError::new("File does not exist"))
    }

    /// Implements the readFileWithLimit operation for the logger.
    fn readFileWithLimit(&self, _path: &str, _maxBytes: usize) -> HostResult<String> {
        unreachable!("unrelated file-system operation")
    }

    /// Implements the readFileBytes operation for the logger.
    fn readFileBytes(&self, _path: &str) -> HostResult<Vec<u8>> {
        unreachable!("unrelated file-system operation")
    }

    /// Implements the writeFileBytes operation for the logger.
    fn writeFileBytes(&self, _path: &str, _content: &[u8]) -> HostResult<()> {
        unreachable!("unrelated file-system operation")
    }

    /// Removes one in-memory archive.
    fn deleteFile(&self, path: &str, _recursive: bool) -> HostResult<()> {
        let mut storage = self.storage.lock().unwrap();
        if storage.files.remove(path).is_some() {
            Ok(())
        } else {
            Err(HostError::new(format!("No such file: {path}")))
        }
    }

    /// Moves a log into its archive while applying the rotation gate.
    fn moveFile(&self, source: &str, destination: &str) -> HostResult<()> {
        if self
            .storage
            .lock()
            .unwrap()
            .append_handles
            .get(source)
            .copied()
            .unwrap_or(0)
            != 0
        {
            return Err(HostError::new("File still has an open append descriptor"));
        }
        if self.fail_move.as_deref() == Some(source) {
            return Err(HostError::new("Permission denied moving file"));
        }
        let content = self
            .storage
            .lock()
            .unwrap()
            .files
            .remove(source)
            .ok_or_else(|| HostError::new(format!("No such file: {source}")))?;
        if let Some(gate) = &self.move_gate {
            gate.wait_until_released();
        }
        self.storage
            .lock()
            .unwrap()
            .files
            .insert(destination.into(), content);
        Ok(())
    }

    /// Implements the copyFile operation for the logger.
    fn copyFile(&self, _source: &str, _destination: &str, _recursive: bool) -> HostResult<()> {
        unreachable!("unrelated file-system operation")
    }

    /// Implements the findFiles operation for the logger.
    fn findFiles(&self, _request: FindFilesRequest) -> HostResult<Vec<String>> {
        unreachable!("unrelated file-system operation")
    }

    /// Returns the in-memory log metadata.
    fn fileInfo(&self, path: &str) -> HostResult<FileInfo> {
        self.inspect_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let storage = self.storage.lock().unwrap();
        let size = storage.files.get(path).map(|content| content.len() as i64);
        Ok(FileInfo {
            path: path.into(),
            exists: size.is_some(),
            fileType: "file".into(),
            size: size.unwrap_or(0),
            permissions: "rw".into(),
            owner: String::new(),
            group: String::new(),
            lastModified: String::new(),
            rawStatOutput: String::new(),
        })
    }

    /// Implements the grepCode operation for the logger.
    fn grepCode(&self, _request: GrepCodeRequest) -> HostResult<GrepCodeResult> {
        unreachable!("unrelated file-system operation")
    }

    /// Implements the zipFiles operation for the logger.
    fn zipFiles(&self, _source: &str, _destination: &str) -> HostResult<()> {
        unreachable!("unrelated file-system operation")
    }

    /// Implements the unzipFiles operation for the logger.
    fn unzipFiles(&self, _source: &str, _destination: &str) -> HostResult<()> {
        unreachable!("unrelated file-system operation")
    }

    /// Implements the openFile operation for the logger.
    async fn openFile(&self, _path: &str) -> HostResult<()> {
        unreachable!("unrelated file-system operation")
    }

    /// Implements the shareFile operation for the logger.
    async fn shareFile(&self, _path: &str, _title: &str) -> HostResult<()> {
        unreachable!("unrelated file-system operation")
    }
}

/// Verifies first launch creates log directory before file.
#[test]
fn first_launch_creates_log_directory_before_file() {
    let host = Arc::new(TestFileSystemHost::default());
    let files = filesystem(host.clone());
    ensure_log_file(&files, "/app/data/logs/operit.log").unwrap();
    let storage = host.storage.lock().unwrap();
    assert!(storage.directories.contains("/app/data/logs"));
    assert_eq!(storage.files.get("/app/data/logs/operit.log").unwrap(), "");
}

/// Verifies existing log contents are preserved.
#[test]
fn existing_log_contents_are_preserved() {
    let host = Arc::new(TestFileSystemHost::default());
    host.storage.lock().unwrap().files.insert(
        "/app/data/logs/operit.log".into(),
        "previous session logs".into(),
    );
    let files = filesystem(host.clone());
    ensure_log_file(&files, "/app/data/logs/operit.log").unwrap();
    assert_eq!(
        host.storage.lock().unwrap().files["/app/data/logs/operit.log"],
        "previous session logs"
    );
}

/// Verifies directory at log path is reported.
#[test]
fn directory_at_log_path_is_reported() {
    let host = Arc::new(TestFileSystemHost::default());
    host.storage
        .lock()
        .unwrap()
        .directories
        .insert("/app/data/logs/operit.log".into());
    let files = filesystem(host);
    let error = ensure_log_file(&files, "/app/data/logs/operit.log").unwrap_err();
    assert_eq!(
        error,
        "Log file path is a directory: '/app/data/logs/operit.log'"
    );
}

/// Verifies host failures include operation path and cause.
#[test]
fn host_failures_include_operation_path_and_cause() {
    let cases = [
        (
            TestFileSystemHost {
                fail_inspect: true,
                ..Default::default()
            },
            "Cannot inspect log file '/app/data/logs/operit.log': Permission denied inspecting file",
        ),
        (
            TestFileSystemHost {
                fail_directory: true,
                ..Default::default()
            },
            "Cannot create log directory '/app/data/logs': Permission denied creating directory",
        ),
        (
            TestFileSystemHost {
                fail_write: Some("/app/data/logs/operit.log".into()),
                ..Default::default()
            },
            "Cannot create log file '/app/data/logs/operit.log': Permission denied writing file",
        ),
    ];
    for (host, expected) in cases {
        let files = filesystem(Arc::new(host));
        assert_eq!(
            ensure_log_file(&files, "/app/data/logs/operit.log").unwrap_err(),
            expected
        );
    }
}

/// Verifies failed configuration keeps memory logs and can recover.
#[tokio::test]
async fn failed_configuration_keeps_memory_logs_and_can_recover() {
    let _global = global_log_guard();
    const LOG: &str = "/app/data/logs/operit.log";
    const PACKAGE_LOG: &str = "/app/data/logs/toolpkg.log";
    let first = Arc::new(TestFileSystemHost::default());
    AppLogger::configure_log_files(filesystem(first.clone()), LOG.into(), PACKAGE_LOG.into()).await.unwrap();
    AppLogger::println_checked(INFO, "BootstrapTest", "before failure").await.unwrap();
    let previous_log = first.storage.lock().unwrap().files[LOG].clone();

    // Fail on the second file: a partially prepared pair must not stay bound.
    let failing = Arc::new(TestFileSystemHost {
        fail_write: Some(PACKAGE_LOG.into()),
        ..Default::default()
    });
    let error =
        AppLogger::configure_log_files(filesystem(failing), LOG.into(), PACKAGE_LOG.into()).await.unwrap_err();
    assert!(error.contains(PACKAGE_LOG));
    assert!(!AppLogger::enable_file_logging());
    assert!(AppLogger::get_log_file().is_none());
    assert!(AppLogger::get_package_log_file().is_none());
    AppLogger::w("BootstrapTest", "continuing without file logs");
    assert!(AppLogger::entries()
        .iter()
        .any(|entry| entry.message == "continuing without file logs"));
    assert_eq!(first.storage.lock().unwrap().files[LOG], previous_log);

    let recovered = Arc::new(TestFileSystemHost::default());
    AppLogger::configure_log_files(filesystem(recovered.clone()), LOG.into(), PACKAGE_LOG.into()).await.unwrap();
    assert!(AppLogger::enable_file_logging());
    AppLogger::println_checked(INFO, "ToolPkg", "file logging recovered").await.unwrap();
    let storage = recovered.storage.lock().unwrap();
    assert!(storage.files[LOG].contains("file logging recovered"));
    assert!(storage.files[PACKAGE_LOG].contains("file logging recovered"));
}

/// Coalesces nested synchronous scopes while preserving formatted records and explicit host ownership.
#[tokio::test]
async fn file_write_batches_preserve_records_and_flush_once_per_host() {
    let first = Arc::new(TestFileSystemHost::default());
    let second = Arc::new(TestFileSystemHost::default());
    let first_host = filesystem(first.clone());
    let second_host = filesystem(second.clone());
    let path = "/app/data/logs/operit.log";
    ensure_log_file(&first_host, path).unwrap();
    ensure_log_file(&second_host, path).unwrap();
    {
        let _outer = AppLogger::batch_file_writes();
        append_line(
            &LogFile::new(first_host.clone(), path),
            "12:00:00.001 first\n",
        );
        {
            let _inner = AppLogger::batch_file_writes();
            append_line(
                &LogFile::new(first_host.clone(), path),
                "12:00:00.002 second\n",
            );
            append_line(
                &LogFile::new(second_host.clone(), path),
                "12:00:00.003 other-host\n",
            );
        }
        assert_eq!(first.storage.lock().unwrap().files[path], "");
    }
    complete_file_task(|| {}).await;
    assert_eq!(
        first.storage.lock().unwrap().files[path],
        "12:00:00.001 first\n12:00:00.002 second\n"
    );
    assert_eq!(
        second.storage.lock().unwrap().files[path],
        "12:00:00.003 other-host\n"
    );
    assert_eq!(
        first
            .append_count
            .load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    assert_eq!(
        second
            .append_count
            .load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    append_line(
        &LogFile::new(first_host.clone(), path),
        "12:00:00.004 outside\n",
    );
    complete_file_task(|| {}).await;
    assert_eq!(
        first
            .append_count
            .load(std::sync::atomic::Ordering::Relaxed),
        2
    );
}

/// Flushes records before a failed synchronous execution leaves its thread.
#[tokio::test]
async fn file_write_batches_flush_when_execution_unwinds() {
    let host = Arc::new(TestFileSystemHost::default());
    let files = filesystem(host.clone());
    let path = "/app/data/logs/operit.log";
    ensure_log_file(&files, path).unwrap();
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _batch = AppLogger::batch_file_writes();
        append_line(&LogFile::new(files.clone(), path), "execution failed\n");
        panic!("fixture execution failure");
    }));
    assert!(failure.is_err());
    complete_file_task(|| {}).await;
    assert_eq!(
        host.storage.lock().unwrap().files[path],
        "execution failed\n"
    );
    assert_eq!(
        host.append_count.load(std::sync::atomic::Ordering::Relaxed),
        1
    );
}

/// Flushes each poll before yielding and keeps unrelated work outside the suspended future's batch.
#[tokio::test]
async fn future_file_write_batches_flush_before_pending() {
    use std::future::{poll_fn, Future};
    use std::task::{Context, Poll, Waker};
    let host = Arc::new(TestFileSystemHost::default());
    let files = filesystem(host.clone());
    let path = "/app/data/logs/operit.log";
    ensure_log_file(&files, path).unwrap();
    let mut polls = 0;
    let mut future = Box::pin(AppLogger::batch_future_file_writes(poll_fn(|_| {
        append_line(&LogFile::new(files.clone(), path), "first record\n");
        append_line(&LogFile::new(files.clone(), path), "second record\n");
        polls += 1;
        if polls == 1 {
            Poll::Pending
        } else {
            Poll::Ready(42)
        }
    })));
    let _: &dyn Send = &future;
    let mut context = Context::from_waker(Waker::noop());
    assert!(future.as_mut().poll(&mut context).is_pending());
    complete_file_task(|| {}).await;
    assert_eq!(
        host.append_count.load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    assert_eq!(
        host.storage.lock().unwrap().files[path],
        "first record\nsecond record\n"
    );
    append_line(&LogFile::new(files.clone(), path), "unrelated task\n");
    complete_file_task(|| {}).await;
    assert_eq!(
        host.append_count.load(std::sync::atomic::Ordering::Relaxed),
        2
    );
    assert_eq!(future.as_mut().poll(&mut context), Poll::Ready(42));
    complete_file_task(|| {}).await;
    assert_eq!(
        host.append_count.load(std::sync::atomic::Ordering::Relaxed),
        3
    );
}

/// Builds one oversized log body with line-length-tagged records.
fn oversize_log_body(records: usize, line_bytes: usize) -> String {
    let filler = "x".repeat(line_bytes);
    (0..records)
        .map(|index| format!("record {index} {filler}\n"))
        .collect()
}

/// Evicts the oldest records of an oversized log file and keeps the newest.
#[test]
fn oversize_log_file_evicts_oldest_records() {
    let host = Arc::new(TestFileSystemHost::default());
    let files = filesystem(host.clone());
    let path = "/app/data/logs/operit.log";
    ensure_log_file(&files, path).unwrap();
    let body = oversize_log_body(640, 8 * 1024);
    files.writeFile(path, &body, true).unwrap();
    assert!(host.storage.lock().unwrap().files[path].len() as i64 > LOG_FILE_MAX_BYTES);

    evict_log_file_oldest(&files, path).unwrap();
    let trimmed = host.storage.lock().unwrap().files[path].clone();
    assert!(trimmed.contains("oldest records evicted"));
    assert!(
        trimmed.contains("record 639 "),
        "newest records must survive"
    );
    assert!(
        !trimmed.contains("record 0 "),
        "oldest records must be evicted"
    );
    assert!(
        trimmed.len() > LOG_FILE_KEEP_BYTES as usize / 2,
        "roughly half the cap is kept"
    );
    assert!(trimmed.lines().next().unwrap().contains("AppLogger"));

    let second_pass = trimmed.clone();
    evict_log_file_oldest(&files, path).unwrap();
    assert_eq!(
        host.storage.lock().unwrap().files[path],
        second_pass,
        "must be a no-op under the cap"
    );
}

/// Trims a legacy oversized log file when the logger binds its path.
#[test]
fn binding_trims_oversized_legacy_log_file() {
    let host = Arc::new(TestFileSystemHost::default());
    let path = "/app/data/logs/operit.log";
    {
        let mut storage = host.storage.lock().unwrap();
        storage.directories.insert("/app/data/logs".into());
        storage
            .files
            .insert(path.into(), oversize_log_body(640, 8 * 1024));
    }
    let files = filesystem(host.clone());
    ensure_log_file(&files, path).unwrap();
    let trimmed = host.storage.lock().unwrap().files[path].clone();
    assert!(trimmed.len() as i64 <= LOG_FILE_MAX_BYTES);
    assert!(trimmed.contains("oldest records evicted"));
}

/// Keeps whole records only, including across multi-byte character cuts.
#[test]
fn newest_log_records_keeps_whole_lines_only() {
    let content = "first\nsecond\nthird\n";
    assert_eq!(newest_log_records(content, 50).as_deref(), Some(content));
    assert_eq!(
        newest_log_records(content, 8).as_deref(),
        Some("third\n"),
        "a cut inside a record drops that partial record"
    );
    assert_eq!(
        newest_log_records("é\n中文记录\nlast\n", 6).as_deref(),
        Some("last\n"),
        "the cut advances past a split multi-byte character"
    );
    assert_eq!(newest_log_records("one-single-record", 4), None);
}

/// Evicts the oldest in-memory records once the history exceeds its cap.
#[test]
fn memory_history_is_capped_and_keeps_newest_entries() {
    let mut entries = Vector::new();
    for index in 0..(MAX_MEMORY_ENTRIES + 1024) {
        push_entry_capped(
            &mut entries,
            Arc::new(LogEntry {
                priority: INFO,
                verbose_level: None,
                tag: "RetentionTest".into(),
                message: format!("entry {index}"),
                throwable: None,
                timestamp_ms: index as u128,
            }),
        );
    }
    // One overflow pass drains down to KEEP; the remainder never crosses the cap again.
    let total = MAX_MEMORY_ENTRIES + 1024;
    assert_eq!(
        entries.len(),
        KEEP_MEMORY_ENTRIES + (total - MAX_MEMORY_ENTRIES - 1)
    );
    assert!(entries.len() <= MAX_MEMORY_ENTRIES);
    assert_eq!(
        entries[0].message,
        format!("entry {}", MAX_MEMORY_ENTRIES + 1 - KEEP_MEMORY_ENTRIES)
    );
    assert_eq!(
        entries.back().unwrap().message,
        format!("entry {}", total - 1)
    );
}

/// Keeps state reads and configuration updates independent of an in-flight file write.
#[tokio::test]
async fn state_updates_do_not_wait_for_file_writes() {
    let _global = global_log_guard();
    const LOG: &str = "/app/data/logs/operit.log";
    const PACKAGE_LOG: &str = "/app/data/logs/toolpkg.log";

    let gate = Arc::new(WriteGate::new());
    let host = Arc::new(TestFileSystemHost {
        write_gate: Some(gate.clone()),
        ..Default::default()
    });
    AppLogger::configure_log_files(filesystem(host), LOG.into(), PACKAGE_LOG.into()).await.unwrap();

    AppLogger::set_retain_entries(true);
    let writer = std::thread::spawn(|| AppLogger::i("GateTest", "line being written"));
    if !gate.wait_entered(Duration::from_secs(5)) {
        gate.release(); // never leave a writer parked on a failing run
        panic!("writer never reached the host file write");
    }

    let (done, state_updated) = std::sync::mpsc::channel();
    let other = std::thread::spawn(move || {
        AppLogger::set_enable_file_logging(true);
        let _ = done.send(AppLogger::entries().iter().any(|entry| entry.tag == "GateTest"));
    });
    let retained = state_updated.recv_timeout(Duration::from_secs(2));
    gate.release();
    writer.join().unwrap();
    other.join().unwrap();
    assert_eq!(retained.unwrap(), true);
}

/// Verifies concurrent appends never lose lines across rotation.
#[tokio::test]
async fn concurrent_appends_never_lose_lines_across_rotation() {
    const LOG: &str = "/app/data/logs/operit.log";
    const CAP: i64 = 2048;
    const THREADS: usize = 4;
    const LINES_PER_THREAD: usize = 30;
    const ROUNDS: usize = 60;
    const DIRECTORY: &str = "/app/data/logs";

    for round in 0..ROUNDS {
        let prefill = "x".repeat(CAP as usize + 64);
        let host = Arc::new(TestFileSystemHost::default());
        {
            let mut storage = host.storage.lock().unwrap();
            storage.directories.insert(DIRECTORY.into());
            storage.files.insert(LOG.into(), prefill.clone());
        }

        let file = LogFile::new(filesystem(host.clone()), LOG);
        let barrier = Arc::new(Barrier::new(THREADS));
        let writers: Vec<_> = (0..THREADS)
            .map(|thread| {
                let file = file.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
                    barrier.wait();
                    runtime.block_on(async {
                    for line in 0..LINES_PER_THREAD {
                        append_line_with_rotation_cap(
                            &file,
                            &format!("T{thread}L{line:03}\n"),
                            CAP,
                        ).await
                        .expect("an append under a healthy host must succeed");
                    }
                    });
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }

        let storage = host.storage.lock().unwrap();
        let archive = storage
            .files
            .get(&format!("{LOG}.1"))
            .cloned()
            .unwrap_or_default();
        let current = storage.files.get(LOG).cloned().unwrap_or_default();
        assert_eq!(
            archive, prefill,
            "round {round}: the single archive must hold exactly the pre-rotation file"
        );
        for thread in 0..THREADS {
            for line in 0..LINES_PER_THREAD {
                let expected = format!("T{thread}L{line:03}\n");
                assert_eq!(
                    current.matches(&expected).count(),
                    1,
                    "round {round}: line {expected:?} was lost or duplicated"
                );
            }
        }
        assert_eq!(
            current.matches('\n').count(),
            THREADS * LINES_PER_THREAD,
            "round {round}: unexpected extra or missing lines"
        );
    }
}

/// Verifies rotation failure is propagated and writes no line.
#[tokio::test]
async fn rotation_failure_is_propagated_and_writes_no_line() {
    const LOG: &str = "/app/data/logs/operit.log";
    const CAP: i64 = 2048;
    let prefill = "x".repeat(CAP as usize + 64);
    let host = Arc::new(TestFileSystemHost {
        fail_move: Some(LOG.into()),
        ..Default::default()
    });
    {
        let mut storage = host.storage.lock().unwrap();
        storage.directories.insert("/app/data/logs".into());
        storage.files.insert(LOG.into(), prefill.clone());
    }

    let files = filesystem(host.clone());
    let outcome =
        append_line_with_rotation_cap(&LogFile::new(files.clone(), LOG), "dropped\n", CAP).await;
    assert!(
        outcome.is_err(),
        "a failed rotation must surface as an explicit Err, not as a logged-and-continue"
    );

    let storage = host.storage.lock().unwrap();
    assert_eq!(
        storage.files[LOG], prefill,
        "after a failed rotation no line may be appended to the oversized file"
    );
    assert!(
        !storage.files.contains_key(&format!("{LOG}.1")),
        "the failed move must not produce an archive"
    );
}

/// Verifies append failure is propagated as err.
#[tokio::test]
async fn append_failure_is_propagated_as_err() {
    const LOG: &str = "/app/data/logs/operit.log";
    const CAP: i64 = 8192;
    let host = Arc::new(TestFileSystemHost {
        fail_write: Some(LOG.into()),
        ..Default::default()
    });
    host.storage
        .lock()
        .unwrap()
        .directories
        .insert("/app/data/logs".into());

    let files = filesystem(host.clone());
    let outcome =
        append_line_with_rotation_cap(&LogFile::new(files.clone(), LOG), "never lands\n", CAP).await;
    assert!(outcome.is_err(), "a failed append must be Err");
    assert!(
        !host.storage.lock().unwrap().files.contains_key(LOG),
        "nothing may be written when the append fails"
    );
}

/// Verifies report log io error is infallible and does not panic.
#[test]
fn report_log_io_error_is_infallible_and_does_not_panic() {
    // The report path runs while the state lock is held; it must not panic
    // (closed stderr) and must not re-enter the logger (deadlock).
    report_log_io_error("stat", "/app/data/logs/operit.log", "simulated failure");
}

/// Verifies write entry surfaces file failures to the caller.
#[tokio::test]
async fn write_entry_surfaces_file_failures_to_the_caller() {
    let _global = global_log_guard();
    const LOG: &str = "/app/data/logs/operit.log";
    const PACKAGE_LOG: &str = "/app/data/logs/toolpkg.log";

    // Oversized runtime log whose rotation move fails: the bound sink is
    // configured, but every write through it fails. write_entry uses the
    // production cap, so the file must exceed LOG_ROTATE_BYTES.
    let host = Arc::new(TestFileSystemHost {
        fail_move: Some(LOG.into()),
        ..Default::default()
    });
    AppLogger::configure_log_files(filesystem(host.clone()), LOG.into(), PACKAGE_LOG.into()).await.unwrap();
    host.storage
        .lock()
        .unwrap()
        .files
        .insert(LOG.into(), "x".repeat(LOG_ROTATE_BYTES as usize + 64));

    let outcome = AppLogger::println_checked(ERROR, "FailureTest", "line with a broken sink").await;
    assert!(
        outcome.is_err(),
        "write_entry must propagate a file sink failure as a value"
    );
    assert!(
        AppLogger::println_checked(ERROR, "FailureTest", "second failure with a bound sink").await.is_err(),
        "the public write API must expose the failure on its return value"
    );
}

/// Routes batch flushes through rotation while preserving one append per file.
#[tokio::test]
async fn batch_flush_rotates_oversized_files_and_preserves_all_queued_records() {
    const LOG: &str = "/app/data/logs/operit.log";
    let host = Arc::new(TestFileSystemHost::default());
    let files = filesystem(host.clone());
    ensure_log_file(&files, LOG).unwrap();
    let original = "x".repeat(LOG_ROTATE_BYTES as usize + 64);
    host.storage
        .lock()
        .unwrap()
        .files
        .insert(LOG.into(), original.clone());
    {
        let _batch = AppLogger::batch_file_writes();
        append_line(&LogFile::new(files.clone(), LOG), "first queued record\n");
        append_line(&LogFile::new(files.clone(), LOG), "second queued record\n");
        assert_eq!(host.storage.lock().unwrap().files[LOG], original);
    }
    complete_file_task(|| {}).await;
    let storage = host.storage.lock().unwrap();
    assert_eq!(storage.files[&format!("{LOG}.1")], original);
    assert_eq!(
        storage.files[LOG],
        "first queued record\nsecond queued record\n"
    );
    assert_eq!(
        host.append_count.load(std::sync::atomic::Ordering::Relaxed),
        1
    );
}

/// Makes diagnostic reads wait for a rotation's missing-path interval to finish.
#[tokio::test]
async fn diagnostic_reads_are_serialized_with_rotation() {
    let _global = global_log_guard();
    const LOG: &str = "/app/data/logs/operit.log";
    const PACKAGE_LOG: &str = "/app/data/logs/toolpkg.log";
    let gate = Arc::new(WriteGate::new());
    let host = Arc::new(TestFileSystemHost {
        move_gate: Some(gate.clone()),
        ..Default::default()
    });
    AppLogger::configure_log_files(filesystem(host.clone()), LOG.into(), PACKAGE_LOG.into()).await.unwrap();
    host.storage
        .lock()
        .unwrap()
        .files
        .insert(LOG.into(), "x".repeat(128));
    let files = filesystem(host);
    let writer = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
            append_line_with_rotation_cap(&LogFile::new(files, LOG), "after rotation\n", 64).await
        })
    });
    if !gate.wait_entered(Duration::from_secs(5)) {
        gate.release();
        writer.join().unwrap().unwrap();
        panic!("writer never entered rotation");
    }
    let mut reader = std::pin::pin!(AppLogger::text());
    let read_finished_during_rotation = std::future::poll_fn(|cx| {
        let outcome = std::future::Future::poll(reader.as_mut(), cx);
        std::task::Poll::Ready(outcome.is_ready())
    }).await;
    gate.release();
    writer.join().unwrap().unwrap();
    assert!(
        !read_finished_during_rotation,
        "export read an incomplete rotation"
    );
    assert_eq!(reader.await.unwrap(), "after rotation\n");
}

/// Deletes the previous archive generation during the next rotation.
#[tokio::test]
async fn repeated_rotation_keeps_only_the_latest_archive_generation() {
    const LOG: &str = "/app/data/logs/operit.log";
    let host = Arc::new(TestFileSystemHost::default());
    let files = filesystem(host.clone());
    ensure_log_file(&files, LOG).unwrap();
    for content in ["first generation\n", "second generation\n"] {
        host.storage
            .lock()
            .unwrap()
            .files
            .insert(LOG.into(), content.into());
        append_line_with_rotation_cap(&LogFile::new(files.clone(), LOG), "new current record\n", 4).await
            .unwrap();
    }
    let storage = host.storage.lock().unwrap();
    assert_eq!(storage.files[&format!("{LOG}.1")], "second generation\n");
    assert_eq!(storage.files[LOG], "new current record\n");
    assert_eq!(storage.files.len(), 2);
}

/// Surfaces errors while preparing an oversized legacy log for diagnostic export.
#[test]
fn binding_reports_legacy_log_trim_write_failures() {
    const LOG: &str = "/app/data/logs/operit.log";
    let host = Arc::new(TestFileSystemHost {
        fail_write: Some(LOG.into()),
        ..Default::default()
    });
    host.storage
        .lock()
        .unwrap()
        .files
        .insert(LOG.into(), oversize_log_body(640, 8 * 1024));
    let files = filesystem(host);
    assert_eq!(
        ensure_log_file(&files, LOG).unwrap_err(),
        "Permission denied writing file"
    );
}

/// Keeps every record immediately visible while opening and inspecting the file only once.
#[tokio::test]
async fn repeated_appends_reuse_the_descriptor_without_per_record_metadata() {
    const LOG: &str = "/app/data/logs/operit.log";
    let host = Arc::new(TestFileSystemHost::default());
    let files = filesystem(host.clone());
    ensure_log_file(&files, LOG).unwrap();
    let inspections = host
        .inspect_count
        .load(std::sync::atomic::Ordering::Relaxed);
    let file = LogFile::new(files, LOG);
    for index in 0..100 {
        let record = format!("record-{index}\n");
        append_line_with_rotation_cap(&file, &record, LOG_ROTATE_BYTES).await.unwrap();
        assert!(host.storage.lock().unwrap().files[LOG].ends_with(&record));
    }
    assert_eq!(
        host.open_count.load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    assert_eq!(
        host.inspect_count
            .load(std::sync::atomic::Ordering::Relaxed),
        inspections
    );
    assert_eq!(host.storage.lock().unwrap().files[LOG].lines().count(), 100);
}

/// Rotates using the bytes appended through the retained descriptor, then writes into a new file.
#[tokio::test]
async fn cached_length_triggers_rotation_and_reopens_the_current_file() {
    const LOG: &str = "/app/data/logs/operit.log";
    let host = Arc::new(TestFileSystemHost::default());
    let file = LogFile::new(filesystem(host.clone()), LOG);
    ensure_log_file(&file.host, LOG).unwrap();
    append_line_with_rotation_cap(&file, "123456789\n", 8).await.unwrap();
    append_line_with_rotation_cap(&file, "next\n", 8).await.unwrap();
    let storage = host.storage.lock().unwrap();
    assert_eq!(storage.files[&format!("{LOG}.1")], "123456789\n");
    assert_eq!(storage.files[LOG], "next\n");
    assert_eq!(
        host.open_count.load(std::sync::atomic::Ordering::Relaxed),
        2
    );
}

/// Invalidates an uncertain length after a partial append without retrying or duplicating the record.
#[tokio::test]
async fn partial_append_failure_discards_the_handle_and_reports_the_error() {
    const LOG: &str = "/app/data/logs/operit.log";
    let host = Arc::new(TestFileSystemHost::default());
    let file = LogFile::new(filesystem(host.clone()), LOG);
    ensure_log_file(&file.host, LOG).unwrap();
    append_line_with_rotation_cap(&file, "abc", 3).await.unwrap();
    host.fail_append
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(append_line_with_rotation_cap(&file, "xfailed", 3).await.is_err());
    assert!(file.writer.take().is_none());
    append_line_with_rotation_cap(&file, "ok", 3).await.unwrap();
    let storage = host.storage.lock().unwrap();
    assert_eq!(storage.files[&format!("{LOG}.1")], "abcx");
    assert_eq!(storage.files[LOG], "ok");
}

/// Drops retained descriptors before clearing files and never appends into the old generation.
#[tokio::test]
async fn resetting_logs_reopens_both_descriptors_with_fresh_lengths() {
    let _global = global_log_guard();
    const LOG: &str = "/app/data/logs/operit.log";
    const PACKAGE_LOG: &str = "/app/data/logs/toolpkg.log";
    let host = Arc::new(TestFileSystemHost::default());
    AppLogger::configure_log_files(filesystem(host.clone()), LOG.into(), PACKAGE_LOG.into()).await.unwrap();
    AppLogger::println_checked(INFO, "ToolPkg", "before reset").await.unwrap();
    AppLogger::reset_log_file().await;
    AppLogger::println_checked(INFO, "ToolPkg", "after reset").await.unwrap();
    let storage = host.storage.lock().unwrap();
    for path in [LOG, PACKAGE_LOG] {
        assert!(!storage.files[path].contains("before reset"));
        assert!(storage.files[path].contains("after reset"));
        assert_eq!(storage.files[path].lines().count(), 1);
    }
    assert_eq!(
        host.open_count.load(std::sync::atomic::Ordering::Relaxed),
        4
    );
}

/// A cold runtime must queue binding and its first records behind an active drain.
#[tokio::test]
async fn busy_startup_preserves_first_binding_and_ordered_records() {
    let _global = global_log_guard();
    let saved = STATE.swap(Some(Arc::new(LoggerState::default())));
    let gate = Arc::new(WriteGate::new());
    let parked = gate.clone();
    let worker = std::thread::spawn(move || enqueue_file_task(move || parked.wait_until_released()));
    assert!(gate.wait_entered(Duration::from_secs(5)));
    let host = Arc::new(TestFileSystemHost::default());
    let other = Arc::new(TestFileSystemHost::default());
    const LOG: &str = "/app/data/logs/start.log";
    const PKG: &str = "/app/data/logs/pkg.log";
    AppLogger::install_log_files_if_absent(filesystem(host.clone()), LOG.into(), PKG.into());
    {
        let _batch = AppLogger::batch_file_writes();
        AppLogger::i("Bootstrap", "initial record");
    }
    AppLogger::install_log_files_if_absent(filesystem(other.clone()), LOG.into(), PKG.into());
    AppLogger::i("Bootstrap", "next record");
    gate.release();
    worker.join().unwrap();
    // A concurrent producer may own the drain; wait for the queued read, not the producer.
    let text = AppLogger::text().await.unwrap();
    STATE.store(saved);
    assert_eq!(host.storage.lock().unwrap().files[LOG], text);
    assert!(text.find("initial record").unwrap() < text.find("next record").unwrap());
    assert!(other.storage.lock().unwrap().files.is_empty());
}

const LOG: &str = "/app/data/logs/operit.log";
const PACKAGE_LOG: &str = "/app/data/logs/toolpkg.log";
/// Bind the same VFS used by the writer, with a known pair of generations.
async fn retained_fixture(archive: Option<&str>, current: &str) -> Arc<TestFileSystemHost> {
    let host = Arc::new(TestFileSystemHost::default());
    AppLogger::configure_log_files(filesystem(host.clone()), LOG.into(), PACKAGE_LOG.into()).await.unwrap();
    {
        let mut storage = host.storage.lock().unwrap();
        storage.files.insert(LOG.into(), current.into());
        if let Some(text) = archive {
            storage.files.insert(format!("{LOG}.1"), text.into());
        }
    }
    host
}

#[tokio::test]
async fn retained_info_records_reads_archive_then_current() {
    let _global = global_log_guard();
    let current = "00:00:00.001 I/Stats: {\"seq\":2}\r\n00:00:00.002 I/Stats: {\"seq\":2}\n";
    let host = retained_fixture(Some("23:59:59.999 I/Stats: {\"seq\":1}"), current).await;
    host.storage.lock().unwrap().files.insert(
        PACKAGE_LOG.into(), "12:00:00.000 I/Stats: {\"seq\":3}\n".into(),
    );
    let (archived, evicted, records) = AppLogger::retained_info_records("Stats").await.unwrap();
    assert!(archived && !evicted);
    assert_eq!(records, [r#"{"seq":1}"#, r#"{"seq":2}"#, r#"{"seq":2}"#]);
    assert_eq!(AppLogger::text().await.unwrap(), current);
}

#[tokio::test]
async fn retained_info_records_requires_exact_info_json() {
    let _global = global_log_guard();
    retained_fixture(None, concat!(
        "prefix 12:34:56.789 I/Stats.1: {}\n",
        "12:34:56.789 W/Stats.1: {}\n",
        "12:34:56.789 I/StatsX1: {}\n",
        "12:34:56.789 I/Stats.12: {}\n",
        "12:34:56.789 I/Stats.1:{}\n",
        "12:34:56.78 I/Stats.1: {}\n",
        "24:00:00.000 I/Stats.1: {}\n",
        "12:60:00.000 I/Stats.1: {}\n",
        "12:34:60.000 I/Stats.1: {}\n",
        "12:34:56.789 I/Stats.1: raw text\n",
        "12:34:56.789 I/Stats.1: {} trailing\n",
        "12:34:56.789 I/Stats.1: {\"cut\":\n",
        "非日志行，不能按字节切断中文\n",
        "12:34:56.789 I/Stats.1: { \"label\": \"有效: 记录\" }\n",
        "12:34:56.790 I/Stats.1: [1,2]\n",
    )).await;
    let (archived, evicted, records) = AppLogger::retained_info_records("Stats.1").await.unwrap();
    assert!(!archived && !evicted);
    assert_eq!(records, [r#"{ "label": "有效: 记录" }"#, "[1,2]"]);
}

#[tokio::test]
async fn retained_info_records_distinguishes_archive_and_eviction() {
    let _global = global_log_guard();
    let marker = "01:02:03.004 I/AppLogger: log file exceeded the size limit; oldest records evicted\n";
    let lookalike = format!("01:02:03.004 I/Other: {marker}");
    for (archive, current, expected) in [
        (None, marker, (false, true)),
        (Some(""), lookalike.as_str(), (true, false)),
        (Some(marker), "", (true, true)),
        (None, "", (false, false)),
    ] {
        retained_fixture(archive, current).await;
        let (read, evicted, records) = AppLogger::retained_info_records("AppLogger").await.unwrap();
        assert_eq!((read, evicted), expected);
        assert!(records.is_empty());
    }
}

#[tokio::test]
async fn retained_info_records_propagates_read_errors() {
    let _global = global_log_guard();
    let host = retained_fixture(None, "12:00:00.000 I/Stats: {}\n").await;
    let archive = format!("{LOG}.1");
    host.storage.lock().unwrap().directories.insert(archive.clone());
    assert!(AppLogger::retained_info_records("Stats").await.is_err());
    {
        let mut storage = host.storage.lock().unwrap();
        storage.directories.remove(&archive);
        let previous = storage.files.remove(LOG).unwrap();
        storage.files.insert(archive, previous);
    }
    assert!(AppLogger::retained_info_records("Stats").await.is_err());
}

/// Makes diagnostic reads wait for a rotation's missing-path interval to finish.
#[tokio::test]
async fn retained_info_records_waits_for_rotation() {
    let _global = global_log_guard();
    const LOG: &str = "/app/data/logs/operit.log";
    const PACKAGE_LOG: &str = "/app/data/logs/toolpkg.log";
    let gate = Arc::new(WriteGate::new());
    let host = Arc::new(TestFileSystemHost {
        move_gate: Some(gate.clone()),
        ..Default::default()
    });
    AppLogger::configure_log_files(filesystem(host.clone()), LOG.into(), PACKAGE_LOG.into()).await.unwrap();
    host.storage
        .lock()
        .unwrap()
        .files
        .insert(LOG.into(), "x".repeat(128));
    let files = filesystem(host);
    let writer = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
            append_line_with_rotation_cap(&LogFile::new(files, LOG), "12:00:00.002 I/Stats: [2]\n", 64).await
        })
    });
    if !gate.wait_entered(Duration::from_secs(5)) {
        gate.release();
        writer.join().unwrap().unwrap();
        panic!("writer never entered rotation");
    }
    let mut reader = std::pin::pin!(AppLogger::retained_info_records("Stats"));
    let read_finished_during_rotation = std::future::poll_fn(|cx| {
        let outcome = std::future::Future::poll(reader.as_mut(), cx);
        std::task::Poll::Ready(outcome.is_ready())
    }).await;
    gate.release();
    writer.join().unwrap().unwrap();
    assert!(
        !read_finished_during_rotation,
        "export read an incomplete rotation"
    );
    assert_eq!(reader.await.unwrap().2, ["[2]"]);
}
