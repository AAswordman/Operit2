use arc_swap::ArcSwapOption;
use crossbeam_utils::atomic::AtomicCell;
use im::Vector;
use operit_vfs::VisualFileSystem::VisualFileSystem;
#[cfg(not(target_os = "espidf"))]
use std::backtrace::Backtrace;
use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::oneshot;

#[cfg(not(target_os = "espidf"))]
use chrono::{DateTime, Local, Utc};
use operit_host_api::FileAppendHandle;
use serde::{Deserialize, Serialize};

/// Compile-time policy; selected only by the product, never by node role.
pub const COMPILED: bool = !cfg!(feature = "no-app-logging");

/// Android-compatible verbose log priority.
pub const VERBOSE: i32 = 2;
/// Android-compatible debug log priority.
pub const DEBUG: i32 = 3;
/// Android-compatible info log priority.
pub const INFO: i32 = 4;
/// Android-compatible warning log priority.
pub const WARN: i32 = 5;
/// Android-compatible error log priority.
pub const ERROR: i32 = 6;
/// Android-compatible assert log priority.
pub const ASSERT: i32 = 7;

/// Process and configuration lifecycle diagnostics (V1).
pub const VERBOSE_LEVEL_1: i32 = 1;
/// User-operation stages and aggregate timings (V2).
pub const VERBOSE_LEVEL_2: i32 = 2;
/// Service, provider, plugin, and tool invocation boundaries (V3).
pub const VERBOSE_LEVEL_3: i32 = 3;
/// Component, session, and resource lifecycle diagnostics (V4).
pub const VERBOSE_LEVEL_4: i32 = 4;
/// Routing, scheduling, persistence, and state propagation internals (V5).
pub const VERBOSE_LEVEL_5: i32 = 5;
/// Per-item, per-chunk, repeated-loop, and payload diagnostics (V6).
pub const VERBOSE_LEVEL_6: i32 = 6;

const TOOLPKG_LOG_TAG: &str = "ToolPkg";
const LOG_EVICTION_MESSAGE: &str = "log file exceeded the size limit; oldest records evicted";

/// Size cap for one log file; crossing it evicts the oldest records.
const LOG_FILE_MAX_BYTES: i64 = 4 * 1024 * 1024;
/// Newest bytes kept after one log file eviction pass.
const LOG_FILE_KEEP_BYTES: i64 = 2 * 1024 * 1024;
/// Cap for the in-memory entry history.
const MAX_MEMORY_ENTRIES: usize = 4096;
/// Entries kept after one in-memory eviction pass.
const KEEP_MEMORY_ENTRIES: usize = 2048;

#[derive(Debug, Clone, Serialize, Deserialize)]
/// One in-memory and file-backed application log entry.
pub struct LogEntry {
    pub priority: i32,
    pub verbose_level: Option<i32>,
    pub tag: String,
    pub message: String,
    pub throwable: Option<String>,
    pub timestamp_ms: u128,
}

#[derive(Clone)]
struct LoggerState {
    enable_file_logging: bool,
    enable_console_logging: bool,
    console_min_level: i32,
    console_max_verbose_level: i32,
    log_file: Option<Arc<LogFile>>,
    package_log_file: Option<Arc<LogFile>>,
    entries: Vector<Arc<LogEntry>>,
    retain_entries: bool,
}

/// Owns the configured host and append descriptor for one exclusively managed log.
struct LogFile {
    host: Arc<VisualFileSystem>,
    path: String,
    writer: AtomicCell<Option<Box<Box<dyn FileAppendHandle>>>>,
}

impl LogFile {
    /// Binds a log path; its descriptor is opened on the first append.
    fn new(host: Arc<VisualFileSystem>, path: &str) -> Arc<Self> {
        Arc::new(Self {
            host,
            path: path.into(),
            writer: AtomicCell::new(None),
        })
    }

    /// Releases the descriptor before the caller truncates or prepares the path.
    fn close(&self) {
        self.writer.take();
    }
}

/// Retains formatted file records only for the current synchronous execution step.
struct BatchedLogFileWrite {
    file: Arc<LogFile>,
    content: String,
}

#[derive(Default)]
struct LogFileWriteBatchState {
    depth: usize,
    writes: Vec<BatchedLogFileWrite>,
}

thread_local! {
    static FILE_WRITE_BATCH: RefCell<LogFileWriteBatchState> = RefCell::new(LogFileWriteBatchState::default());
    static IN_FILE_OPERATION: Cell<bool> = const { Cell::new(false) };
    static IN_CONSOLE_SINK: Cell<bool> = const { Cell::new(false) };
}

/// Flushes each file once when the owning thread leaves its outermost synchronous batch.
pub struct LogFileWriteBatch {
    owner_thread: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl Drop for LogFileWriteBatch {
    /// Flushes after releasing the thread-local borrow, including during error unwinding.
    fn drop(&mut self) {
        let outermost = FILE_WRITE_BATCH.with(|batch| {
            let mut batch = batch.borrow_mut();
            batch.depth -= 1;
            batch.depth == 0
        });
        if outermost {
            flush_file_write_batch();
        }
    }
}

static STATE: ArcSwapOption<LoggerState> = ArcSwapOption::const_empty();
static HOST_LOG_SINK_INSTALLED: AtomicBool = AtomicBool::new(false);

type FileTask = Box<dyn FnOnce() + Send>;
type PendingFileTasks = Vector<Arc<AtomicCell<Option<Box<FileTask>>>>>;

/// `None` means idle. A present queue belongs to one drainer, even while empty.
static FILE_TASKS: ArcSwapOption<PendingFileTasks> = ArcSwapOption::const_empty();

/// Publishes an operation before deciding who will drain it.
fn enqueue_file_task(task: impl FnOnce() + Send + 'static) {
    const { assert!(AtomicCell::<Option<Box<FileTask>>>::is_lock_free()) };
    let task = Arc::new(AtomicCell::new(Some(Box::new(Box::new(task) as FileTask))));
    let previous = FILE_TASKS.rcu(|pending| {
        let mut next = pending.as_deref().cloned().unwrap_or_default();
        next.push_back(task.clone());
        Some(Arc::new(next))
    });
    if previous.is_some() {
        return;
    }

    // Take a snapshot in enqueue order, or release ownership in the same CAS
    // that observes an empty queue. A racing producer either joins this drain
    // or starts the next one. Only the owner calls the synchronous VFS methods.
    let empty = Arc::new(Vector::new());
    let mut panic = None;
    loop {
        let pending = FILE_TASKS.rcu(|pending| {
            pending.as_ref().filter(|tasks| !tasks.is_empty()).map(|_| empty.clone())
        });
        let pending = pending.expect("file queue must have a drainer");
        if pending.is_empty() {
            break;
        }
        for task in pending.iter() {
            let task = task.take().expect("file task must run exactly once");
            let outcome = IN_FILE_OPERATION.with(|active| {
                active.set(true);
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(*task));
                active.set(false);
                outcome
            });
            if let Err(payload) = outcome {
                panic.get_or_insert(payload);
            }
        }
    }
    if let Some(payload) = panic {
        std::panic::resume_unwind(payload);
    }
}

/// Enqueues a file operation and asynchronously delivers its actual outcome.
async fn complete_file_task<T: Send + 'static>(task: impl FnOnce() -> T + Send + 'static) -> T {
    flush_file_write_batch();
    let (send, receive) = oneshot::channel();
    enqueue_file_task(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
        let _ = send.send(outcome);
    });
    match receive.await.expect("file task must send a completion") {
        Ok(value) => value,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

/// Submits the current thread's records as one ordered file operation.
fn flush_file_write_batch() {
    let writes = FILE_WRITE_BATCH.with(|batch| std::mem::take(&mut batch.borrow_mut().writes));
    if !writes.is_empty() {
        enqueue_file_task(move || {
            for write in writes {
                let _ = append_record(&write.file, &write.content, LOG_ROTATE_BYTES);
            }
        });
    }
}

impl Default for LoggerState {
    /// Creates the initial configuration and history.
    fn default() -> Self {
        Self {
            enable_file_logging: true,
            enable_console_logging: true,
            console_min_level: INFO,
            console_max_verbose_level: VERBOSE_LEVEL_6,
            log_file: None,
            package_log_file: None,
            entries: Vector::new(),
            retain_entries: true,
        }
    }
}

/// Obtains one immutable configuration and history snapshot.
fn state() -> Arc<LoggerState> {
    install_host_log_sink();
    if let Some(state) = STATE.load_full() {
        return state;
    }
    let initial = Arc::new(LoggerState::default());
    let previous = STATE.compare_and_swap(&None::<Arc<LoggerState>>, Some(initial.clone()));
    previous.as_ref().cloned().unwrap_or(initial)
}

/// Publishes a change using a persistent entry history.
fn update_state(mut edit: impl FnMut(&mut LoggerState)) {
    install_host_log_sink();
    STATE.rcu(|current| {
        let mut next = current.as_deref().cloned().unwrap_or_default();
        edit(&mut next);
        Some(Arc::new(next))
    });
}

/// Records initialization only after the Host installs the callback.
fn install_host_log_sink() {
    if !HOST_LOG_SINK_INSTALLED.load(Ordering::Acquire) {
        operit_host_api::setHostLogSink(Arc::new(|tag, message| {
            AppLogger::e(tag, message);
        }));
        HOST_LOG_SINK_INSTALLED.store(true, Ordering::Release);
    }
}

/// Process-wide application logger used by host and runtime code.
pub struct AppLogger;

impl AppLogger {
    /// Coalesces file writes for a synchronous scope while preserving individual records and timestamps.
    pub fn batch_file_writes() -> LogFileWriteBatch {
        FILE_WRITE_BATCH.with(|batch| batch.borrow_mut().depth += 1);
        LogFileWriteBatch {
            owner_thread: std::marker::PhantomData,
        }
    }

    /// Batches only each synchronous poll and flushes before a future yields or changes threads.
    pub async fn batch_future_file_writes<F: std::future::Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        std::future::poll_fn(|context| {
            let _batch = Self::batch_file_writes();
            future.as_mut().poll(context)
        })
        .await
    }

    /// Controls in-memory history independently of console/file sinks.
    /// Constrained apps may disable retention without changing other hosts.
    pub fn set_retain_entries(enabled: bool) {
        update_state(|state| {
            state.retain_entries = enabled;
            if !enabled {
                state.entries.clear();
            }
        });
    }

    /// Enables or disables file logging.
    pub fn set_enable_file_logging(enabled: bool) {
        update_state(|state| state.enable_file_logging = enabled);
    }

    /// Returns whether file logging is enabled.
    pub fn enable_file_logging() -> bool {
        state().enable_file_logging
    }

    /// Enables or disables console logging.
    pub fn set_enable_console_logging(enabled: bool) {
        update_state(|state| state.enable_console_logging = enabled);
    }

    /// Returns whether console logging is enabled.
    pub fn enable_console_logging() -> bool {
        state().enable_console_logging
    }

    /// Sets the minimum severity emitted to the live console.
    pub fn set_console_min_level(level: i32) -> Result<(), String> {
        if level < VERBOSE || level > ASSERT {
            return Err(format!(
                "console log level must be between {VERBOSE} and {ASSERT}"
            ));
        }
        update_state(|state| state.console_min_level = level);
        Ok(())
    }

    /// Returns the minimum severity emitted to the live console.
    pub fn console_min_level() -> i32 {
        state().console_min_level
    }

    /// Sets the maximum Verbose detail level emitted to the live console.
    pub fn set_console_max_verbose_level(level: i32) -> Result<(), String> {
        if !(VERBOSE_LEVEL_1..=VERBOSE_LEVEL_6).contains(&level) {
            return Err(format!(
                "Verbose detail level must be between {VERBOSE_LEVEL_1} and {VERBOSE_LEVEL_6}"
            ));
        }
        update_state(|state| state.console_max_verbose_level = level);
        Ok(())
    }

    /// Returns the maximum Verbose detail level emitted to the live console.
    pub fn console_max_verbose_level() -> i32 {
        state().console_max_verbose_level
    }

    /// Queue the first runtime binding before any records produced by this runtime.
    /// Explicit reconfiguration uses `configure_log_files` and awaits its result.
    pub fn install_log_files_if_absent(
        file_system_host: Arc<VisualFileSystem>,
        log_file: String,
        package_log_file: String,
    ) {
        flush_file_write_batch();
        enqueue_file_task(move || {
            let current = state();
            if current.log_file.is_some() || current.package_log_file.is_some() {
                Self::w("OperitApplication", "another application already owns the process log files; this instance shares the first identity's logs");
                return;
            }
            if let Err(error) = configure_files(file_system_host, log_file.clone(), package_log_file) {
                report_log_io_error("bind", &log_file, &error);
            }
        });
    }

    /// Configures runtime and ToolPkg logs through the supplied file-system host.
    pub async fn configure_log_files(
        file_system_host: Arc<VisualFileSystem>,
        log_file: String,
        package_log_file: String,
    ) -> Result<(), String> {
        complete_file_task(move || configure_files(file_system_host, log_file, package_log_file))
            .await
    }

    /// Returns the bound runtime log file path.
    pub fn get_log_file() -> Option<String> {
        state().log_file.as_ref().map(|file| file.path.clone())
    }

    /// Returns the bound ToolPkg log file path.
    pub fn get_package_log_file() -> Option<String> {
        state()
            .package_log_file
            .as_ref()
            .map(|file| file.path.clone())
    }

    /// Returns the runtime log file path as display text.
    pub fn get_log_file_path() -> Result<String, String> {
        Self::get_log_file().ok_or_else(|| "AppLogger log file is not bound".to_string())
    }

    /// Returns the ToolPkg log file path as display text.
    pub fn get_package_log_file_path() -> Result<String, String> {
        Self::get_package_log_file()
            .ok_or_else(|| "AppLogger package log file is not bound".to_string())
    }

    /// Clears current log files and in-memory log entries.
    pub async fn reset_log_file() {
        complete_file_task(|| {
            let current = state();
            for file in [&current.log_file, &current.package_log_file].into_iter().flatten() {
                file.close();
                if let Err(error) = file.host.writeFile(&file.path, "", false) {
                    report_log_io_error("reset", &file.path, &error.to_string());
                }
            }
            update_state(|state| state.entries.clear());
        })
        .await;
    }

    /// Returns a snapshot of in-memory log entries.
    pub fn entries() -> Vec<LogEntry> {
        state()
            .entries
            .iter()
            .map(|entry| (**entry).clone())
            .collect()
    }

    /// Returns in-memory log entries as JSON.
    pub fn entries_json() -> serde_json::Value {
        serde_json::to_value(Self::entries()).expect("LogEntry serialization must succeed")
    }

    /// Reads the runtime log file as text.
    pub async fn text() -> Result<String, String> {
        complete_file_task(|| read_log_file(false)).await
    }

    /// Returns (archive read, explicit eviction marker seen, JSON payloads).
    /// Keep the two generations in append order, including repeated records.
    pub async fn retained_info_records(tag: &str) -> Result<(bool, bool, Vec<String>), String> {
        let (archive, current) = complete_file_task(|| {
            let file = state().log_file.clone().ok_or("AppLogger log file is not bound")?;
            let previous = format!("{}.1", file.path);
            let archive = file.host.fileExists(&previous).map_err(|e| e.to_string())?.exists
                .then(|| file.host.readFile(&previous).map_err(|e| e.to_string()))
                .transpose()?;
            let current = file.host.readFile(&file.path).map_err(|e| e.to_string())?;
            Ok::<_, String>((archive, current))
        }).await?;

        // Parsing and JSON validation must never block the next append.
        let mut evicted = false;
        let mut records = Vec::new();
        for text in archive.iter().chain(std::iter::once(&current)) {
            for (entry_tag, body) in text.lines().filter_map(info_line) {
                if entry_tag == "AppLogger" && body == LOG_EVICTION_MESSAGE {
                    evicted = true;
                } else if entry_tag == tag && serde_json::from_str::<serde_json::Value>(body).is_ok() {
                    records.push(body.to_owned());
                }
            }
        }
        Ok((archive.is_some(), evicted, records))
    }

    /// Reads the ToolPkg log file as text.
    pub async fn package_text() -> Result<String, String> {
        complete_file_task(|| read_log_file(true)).await
    }

    /// Writes process or configuration lifecycle diagnostics at Verbose level one.
    pub fn v(tag: &str, msg: &str) {
        Self::v_with_level(tag, msg, VERBOSE_LEVEL_1);
    }

    /// Writes diagnostics at an explicit depth from lifecycle (V1) through per-item detail (V6).
    pub fn v_with_level(tag: &str, msg: &str, verbose_level: i32) {
        assert!((VERBOSE_LEVEL_1..=VERBOSE_LEVEL_6).contains(&verbose_level));
        write_entry(VERBOSE, Some(verbose_level), tag, msg, None);
    }

    /// Writes routing, scheduling, persistence, or state propagation diagnostics at V5.
    pub fn trace(tag: &str, msg: &str) {
        Self::v_with_level(tag, msg, VERBOSE_LEVEL_5);
    }

    /// Writes per-item, per-chunk, or repeated-loop diagnostics at V6.
    pub fn trace_detail(tag: &str, msg: &str) {
        Self::v_with_level(tag, msg, VERBOSE_LEVEL_6);
    }

    /// Writes a debug log message.
    pub fn d(tag: &str, msg: &str) {
        Self::println(DEBUG, tag, msg);
    }

    /// Writes an info log message.
    pub fn i(tag: &str, msg: &str) {
        Self::println(INFO, tag, msg);
    }

    /// Writes a warning log message.
    pub fn w(tag: &str, msg: &str) {
        Self::println(WARN, tag, msg);
    }

    /// Writes an error log message.
    pub fn e(tag: &str, msg: &str) {
        Self::println(ERROR, tag, msg);
    }

    /// Writes an assert-level log message.
    pub fn wtf(tag: &str, msg: &str) {
        Self::println(ASSERT, tag, msg);
    }

    /// Submits a log message with an explicit priority and reports file failures to the console.
    pub fn println(priority: i32, tag: &str, msg: &str) {
        write_entry(priority, (priority == VERBOSE).then_some(VERBOSE_LEVEL_1), tag, msg, None);
    }

    /// Submits a log message together with an error chain.
    pub fn println_with_error(priority: i32, tag: &str, msg: &str, tr: &dyn std::error::Error) {
        write_entry(
            priority,
            (priority == VERBOSE).then_some(VERBOSE_LEVEL_1),
            tag,
            msg,
            Some(error_chain(tr)),
        );
    }

    /// Writes a record and waits for both configured file sinks to finish.
    pub async fn println_checked(priority: i32, tag: &str, msg: &str) -> Result<(), String> {
        let records = record_entry(priority, (priority == VERBOSE).then_some(VERBOSE_LEVEL_1), tag, msg, None);
        if let Some(records) = records {
            if IN_FILE_OPERATION.with(Cell::get) || IN_CONSOLE_SINK.with(Cell::get) {
                return Err("Cannot wait for the AppLogger file sink from a log callback".into());
            }
            return complete_file_task(move || write_file_records(&records.0, records.1.as_deref()))
                .await
                .map_err(|()| "AppLogger file write failed".into());
        }
        Ok(())
    }

    /// Captures the current stack trace as display text.
    pub fn get_stack_trace_string(_tr: &(dyn std::error::Error)) -> String {
        #[cfg(not(target_os = "espidf"))]
        {
            format!("{:?}", Backtrace::capture())
        }
        #[cfg(target_os = "espidf")]
        {
            "Backtrace unavailable on ESP-IDF".to_string()
        }
    }

    /// Returns whether a severity is enabled by the console threshold.
    pub fn is_loggable(_tag: &str, level: i32) -> bool {
        level >= Self::console_min_level()
    }

    /// Returns whether a Verbose detail level is enabled by the console thresholds.
    pub fn is_verbose_loggable(verbose_level: i32) -> bool {
        VERBOSE >= Self::console_min_level()
            && (VERBOSE_LEVEL_1..=Self::console_max_verbose_level()).contains(&verbose_level)
    }
}

/// Submits one record to the file queue or the current synchronous batch.
fn write_entry(priority: i32, verbose_level: Option<i32>, tag: &str, msg: &str, throwable: Option<String>) {
    let Some((line, package_line)) = record_entry(priority, verbose_level, tag, msg, throwable) else {
        return;
    };
    if IN_FILE_OPERATION.with(Cell::get) || IN_CONSOLE_SINK.with(Cell::get) {
        return;
    }
    let batched = FILE_WRITE_BATCH.with(|batch| {
        let mut batch = batch.borrow_mut();
        if batch.depth == 0 {
            return false;
        }
        let current = state();
        if current.log_file.is_none() && current.package_log_file.is_none() {
            return false;
        }
        if current.enable_file_logging {
            if let Some(file) = &current.log_file {
                append_batched(&mut batch.writes, file, &line);
            }
            if let (Some(file), Some(line)) = (&current.package_log_file, package_line.as_deref()) {
                append_batched(&mut batch.writes, file, line);
            }
        }
        true
    });
    if !batched {
        enqueue_file_task(move || {
            let _ = write_file_records(&line, package_line.as_deref());
        });
    }
}

/// Records the entry in memory and emits it to the console before submitting file output.
fn record_entry(
    priority: i32,
    verbose_level: Option<i32>,
    tag: &str,
    msg: &str,
    throwable: Option<String>,
) -> Option<(String, Option<String>)> {
    if !COMPILED {
        return None;
    }
    let timestamp_ms = operit_host_api::TimeUtils::currentTimeMillisU128();
    let entry = LogEntry {
        priority,
        verbose_level,
        tag: tag.to_string(),
        message: msg.to_string(),
        throwable,
        timestamp_ms,
    };

    let line = format_log_line(&entry, tag);
    let package_line = tag
        .eq_ignore_ascii_case(TOOLPKG_LOG_TAG)
        .then(|| format_package_log_line(&entry));

    // An earlier binding may be preparing its files. Capture the queue before
    // reading state so a just-completed binding cannot be missed.
    let pending = FILE_TASKS.load().is_some();
    let settings = state();
    if settings.retain_entries {
        let entry = Arc::new(entry);
        update_state(|state| {
            if state.retain_entries {
                push_entry_capped(&mut state.entries, entry.clone());
            }
        });
    }
    if settings.enable_console_logging
        && is_console_loggable(
            priority,
            verbose_level,
            settings.console_min_level,
            settings.console_max_verbose_level,
        )
    {
        emit_console(priority, tag, &line);
    }
    (pending || (settings.enable_file_logging && (settings.log_file.is_some() || settings.package_log_file.is_some())))
        .then_some((line, package_line))
}

/// Writes using the file configuration current at the start of the I/O operation.
fn write_file_records(line: &str, package_line: Option<&str>) -> Result<(), ()> {
    let current = state();
    if current.enable_file_logging {
        if let Some(file) = &current.log_file {
            append_record(file, line, LOG_ROTATE_BYTES)?;
        }
        if let (Some(file), Some(line)) = (&current.package_log_file, package_line) {
            append_record(file, line, LOG_ROTATE_BYTES)?;
        }
    }
    Ok(())
}

/// Coalesces records for one path on the same filesystem instance.
fn append_batched(writes: &mut Vec<BatchedLogFileWrite>, file: &Arc<LogFile>, line: &str) {
    match writes.iter_mut().find(|write| {
        write.file.path == file.path && Arc::ptr_eq(&write.file.host, &file.host)
    }) {
        Some(write) => write.content.push_str(line),
        None => writes.push(BatchedLogFileWrite { file: file.clone(), content: line.to_owned() }),
    }
}

/// Submits a fixture record through the same batching and file queue as production.
#[cfg(test)]
fn append_line(file: &Arc<LogFile>, line: &str) {
    let batched = FILE_WRITE_BATCH.with(|batch| {
        let mut batch = batch.borrow_mut();
        if batch.depth == 0 {
            return false;
        }
        append_batched(&mut batch.writes, file, line);
        true
    });
    if !batched {
        let file = file.clone();
        let line = line.to_owned();
        enqueue_file_task(move || append_record(&file, &line, LOG_ROTATE_BYTES).unwrap());
    }
}

/// Awaits a fixture append with a smaller rotation cap.
#[cfg(test)]
async fn append_line_with_rotation_cap(file: &Arc<LogFile>, line: &str, rotate_bytes: i64) -> Result<(), ()> {
    let file = file.clone();
    let line = line.to_owned();
    complete_file_task(move || append_record(&file, &line, rotate_bytes)).await
}

/// Reuses the append descriptor across serialized filesystem operations.
fn append_record(file: &LogFile, line: &str, rotate_bytes: i64) -> Result<(), ()> {
    const { assert!(AtomicCell::<Option<Box<Box<dyn FileAppendHandle>>>>::is_lock_free()) };
    let open = || {
        file.host
            .openAppendFile(&file.path)
            .map_err(|error| report_log_io_error("open-append", &file.path, &error.to_string()))
    };
    let mut writer = match file.writer.take() {
        Some(writer) => writer,
        None => Box::new(open()?),
    };
    if writer.byteLength() > rotate_bytes as u64 {
        drop(writer);
        rotate_log_file(&file.host, &file.path)?;
        writer = Box::new(open()?);
    }
    if let Err(error) = writer.append(line.as_bytes()) {
        return Err(report_log_io_error(
            "append",
            &file.path,
            &error.to_string(),
        ));
    }
    file.writer.store(Some(writer));
    Ok(())
}

/// Size cap before a log file rotates (bytes).
const LOG_ROTATE_BYTES: i64 = LOG_FILE_MAX_BYTES;

/// Rotates one log file once it exceeds the size cap, keeping a single `.1` archive.
/// Returns an error before appending when any rotation operation fails.
fn rotate_log_file(file_system_host: &Arc<VisualFileSystem>, path: &str) -> Result<(), ()> {
    let archive = format!("{path}.1");
    // Only touch a stale archive that actually exists — a missing archive is
    // the normal first rotation, not a failure worth reporting.
    match file_system_host.fileExists(&archive) {
        Ok(existence) if !existence.exists => {}
        Ok(_) => {
            file_system_host
                .deleteFile(&archive, false)
                .map_err(|error| {
                    report_log_io_error("delete-archive", &archive, &error.to_string())
                })?;
        }
        Err(error) => {
            return Err(report_log_io_error(
                "inspect-archive",
                &archive,
                &error.to_string(),
            ));
        }
    }
    file_system_host
        .moveFile(path, &archive)
        .map_err(|error| report_log_io_error("rotate-move", path, &error.to_string()))?;
    file_system_host
        .writeFile(path, "", false)
        .map_err(|error| report_log_io_error("rotate-recreate", path, &error.to_string()))
}

/// Reports a file failure directly to the console and stderr.
fn report_log_io_error(action: &str, path: &str, message: &str) {
    use std::io::Write as _;
    let line = format!("AppLogger: failed to {action} '{path}': {message}\n");
    send_host_console(ERROR, "AppLogger", &line);
    let _ = std::io::stderr().write_all(line.as_bytes());
}

/// Delivers a console record while keeping a reentrant sink from calling itself.
fn send_host_console(priority: i32, tag: &str, line: &str) -> bool {
    IN_CONSOLE_SINK.with(|active| {
        if active.replace(true) {
            return false;
        }
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            operit_host_api::tryLogHostConsole(priority, tag, line)
        }));
        active.set(false);
        outcome.unwrap_or_else(|payload| std::panic::resume_unwind(payload))
    })
}

/// Emits to the host console or the standard stream for this priority.
fn emit_console(priority: i32, tag: &str, line: &str) {
    use std::io::Write as _;
    if !send_host_console(priority, tag, line) {
        match priority {
            ERROR | ASSERT => { let _ = std::io::stderr().write_all(line.as_bytes()); }
            _ => { let _ = std::io::stdout().write_all(line.as_bytes()); }
        }
    }
}

/// Appends one entry, evicting the oldest records once the history exceeds its cap.
fn push_entry_capped(entries: &mut Vector<Arc<LogEntry>>, entry: Arc<LogEntry>) {
    entries.push_back(entry);
    let overflow = entries.len().saturating_sub(MAX_MEMORY_ENTRIES);
    if overflow > 0 {
        *entries = entries.skip(entries.len() - KEEP_MEMORY_ENTRIES);
    }
}

/// Drops the oldest records of one log file once it exceeds the size cap.
/// Returns preparation failures without re-entering the logger.
fn evict_log_file_oldest(
    file_system_host: &Arc<VisualFileSystem>,
    path: &str,
) -> Result<(), String> {
    let metadata = file_system_host
        .fileExists(path)
        .map_err(|error| error.to_string())?;
    if !metadata.exists || metadata.isDirectory || metadata.size <= LOG_FILE_MAX_BYTES {
        return Ok(());
    }
    let content = file_system_host
        .readFile(path)
        .map_err(|error| error.to_string())?;
    let Some(kept) = newest_log_records(&content, LOG_FILE_KEEP_BYTES as usize) else {
        return Err(format!(
            "Oversized log contains no complete records to retain: '{path}'"
        ));
    };
    let mut trimmed = format!(
        "{} I/AppLogger: {LOG_EVICTION_MESSAGE}\n",
        format_timestamp_ms(operit_host_api::TimeUtils::currentTimeMillisU128())
    );
    trimmed.push_str(&kept);
    file_system_host
        .writeFile(path, &trimmed, false)
        .map_err(|error| error.to_string())
}

/// Returns the newest records of one log text, keeping at most `keep_bytes`
/// bytes and starting at a record boundary; `None` when nothing can be kept.
fn newest_log_records(content: &str, keep_bytes: usize) -> Option<String> {
    if content.len() <= keep_bytes {
        return Some(content.to_string());
    }
    let mut cut = content.len() - keep_bytes;
    while cut < content.len() && !content.is_char_boundary(cut) {
        cut += 1;
    }
    match content[cut..].find('\n') {
        Some(offset) => Some(content[cut + offset + 1..].to_string()),
        None => None,
    }
}

/// Prepares both files and publishes their binding within the serialized file operation.
fn configure_files(
    host: Arc<VisualFileSystem>,
    log_file: String,
    package_log_file: String,
) -> Result<(), String> {
    let current = state();
    for file in [&current.log_file, &current.package_log_file]
        .into_iter()
        .flatten()
    {
        file.close();
    }
    let prepared =
        ensure_log_file(&host, &log_file).and_then(|()| ensure_log_file(&host, &package_log_file));
    let files = prepared.as_ref().ok().map(|_| {
        (
            LogFile::new(host.clone(), &log_file),
            LogFile::new(host, &package_log_file),
        )
    });
    update_state(|state| {
        state.enable_file_logging = files.is_some();
        state.log_file = files.as_ref().map(|(file, _)| file.clone());
        state.package_log_file = files.as_ref().map(|(_, file)| file.clone());
    });
    prepared
}

/// Creates the log file through its filesystem when the path is absent.
fn ensure_log_file(file_system_host: &Arc<VisualFileSystem>, path: &str) -> Result<(), String> {
    let metadata = file_system_host
        .fileExists(path)
        .map_err(|error| format!("Cannot inspect log file '{path}': {}", error.to_string()))?;
    if metadata.exists && metadata.isDirectory {
        return Err(format!("Log file path is a directory: '{path}'"));
    }
    if !metadata.exists {
        if let Some(parent) = std::path::Path::new(path).parent() {
            let parent = parent.to_string_lossy();
            if !parent.is_empty() {
                file_system_host
                    .makeDirectory(&parent, true)
                    .map_err(|error| {
                        format!(
                            "Cannot create log directory '{parent}': {}",
                            error.to_string()
                        )
                    })?;
            }
        }
        file_system_host
            .writeFile(path, "", false)
            .map_err(|error| format!("Cannot create log file '{path}': {}", error.to_string()))?;
    } else if !metadata.isDirectory {
        // Trims oversized logs left behind by previous runs at bind time.
        evict_log_file_oldest(file_system_host, path)?;
    }
    Ok(())
}

/// Returns the host and path for one configured runtime or ToolPkg log file.
fn read_log_file(package_log: bool) -> Result<String, String> {
    let guard = state();
    let file = if package_log {
        guard.package_log_file.clone()
    } else {
        guard.log_file.clone()
    }
    .ok_or_else(|| "AppLogger log file is not bound".to_string())?;
    file.host.readFile(&file.path).map_err(|error| error.to_string())
}

/// Accept exactly the clock and INFO header emitted by format_log_line.
fn info_line(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    if !matches!(bytes, [
        b'0'..=b'2', b'0'..=b'9', b':', b'0'..=b'5', b'0'..=b'9', b':',
        b'0'..=b'5', b'0'..=b'9', b'.', b'0'..=b'9', b'0'..=b'9', b'0'..=b'9',
        b' ', b'I', b'/', ..
    ]) || (bytes[0] == b'2' && bytes[1] > b'3') {
        return None;
    }
    line[15..].split_once(": ")
}

/// Formats one runtime log record with its timestamp and error details.
fn format_log_line(entry: &LogEntry, tag: &str) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "{} {}/{}: {}",
        format_timestamp_ms(entry.timestamp_ms),
        priority_label(entry.priority, entry.verbose_level),
        tag,
        entry.message
    );
    if let Some(throwable) = &entry.throwable {
        let prefix = format!(
            "{} {}/{}: ",
            format_timestamp_ms(entry.timestamp_ms),
            priority_label(entry.priority, entry.verbose_level),
            tag
        );
        for line in throwable.lines() {
            let _ = write!(out, "\n{prefix}{line}");
        }
    }
    out.push('\n');
    out
}

/// Formats one ToolPkg record with its package and script identifiers.
fn format_package_log_line(entry: &LogEntry) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "{} {}/{} ",
        format_timestamp_ms(entry.timestamp_ms),
        priority_label(entry.priority, entry.verbose_level),
        TOOLPKG_LOG_TAG
    );
    if let Some(package_id) = extract_named_token(
        &entry.message,
        &["toolPkgId", "package", "subpackage", "container", "target"],
    ) {
        let _ = write!(out, "[PKG:{package_id}]");
    }
    if let Some(script_id) =
        extract_named_token(&entry.message, &["script", "path", "screen", "function"])
    {
        let _ = write!(out, "[SCRIPT:{script_id}]");
    }
    if let Some(plugin_id) = extract_named_token(&entry.message, &["plugin", "pluginId", "hookId"])
    {
        let _ = write!(out, "[PLUGIN:{plugin_id}]");
    }
    out.push(' ');
    out.push_str(&entry.message);
    if let Some(throwable) = &entry.throwable {
        let prefix = format!(
            "{} {}/{} ",
            format_timestamp_ms(entry.timestamp_ms),
            priority_label(entry.priority, entry.verbose_level),
            TOOLPKG_LOG_TAG
        );
        for line in throwable.lines() {
            let _ = write!(out, "\n{prefix}{line}");
        }
    }
    out.push('\n');
    out
}

/// The device uses UTC clock fields directly, avoiding the desktop local-time
/// formatter and timezone machinery in the fixed 4 MB firmware image.
#[cfg(target_os = "espidf")]
fn format_timestamp_ms(timestamp_ms: u128) -> String {
    let day = timestamp_ms % 86_400_000;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        day / 3_600_000,
        day / 60_000 % 60,
        day / 1_000 % 60,
        day % 1_000
    )
}

/// Formats one epoch-millis timestamp for human-readable local diagnostics.
#[cfg(not(target_os = "espidf"))]
fn format_timestamp_ms(timestamp_ms: u128) -> String {
    let timestamp = timestamp_ms.min(i64::MAX as u128) as i64;
    let Some(datetime) = DateTime::<Utc>::from_timestamp_millis(timestamp) else {
        return timestamp_ms.to_string();
    };
    datetime
        .with_timezone(&Local)
        .format("%H:%M:%S%.3f")
        .to_string()
}

/// Returns the display character for one log priority.
fn priority_char(priority: i32) -> char {
    match priority {
        VERBOSE => 'V',
        DEBUG => 'D',
        INFO => 'I',
        WARN => 'W',
        ERROR => 'E',
        ASSERT => 'A',
        _ => '?',
    }
}

/// Formats a severity code with the Verbose detail level when present.
fn priority_label(priority: i32, verbose_level: Option<i32>) -> String {
    if priority == VERBOSE {
        if let Some(verbose_level) = verbose_level {
            return format!("V{verbose_level}");
        }
    }
    priority_char(priority).to_string()
}

/// Returns whether one log entry passes both console thresholds.
fn is_console_loggable(
    priority: i32,
    verbose_level: Option<i32>,
    console_min_level: i32,
    console_max_verbose_level: i32,
) -> bool {
    if priority < console_min_level {
        return false;
    }
    if priority == VERBOSE {
        return verbose_level.is_some_and(|level| level <= console_max_verbose_level);
    }
    true
}

/// Reads the first configured name-value token from a log message.
fn extract_named_token(text: &str, names: &[&str]) -> Option<String> {
    for name in names {
        let marker = format!("{name}=");
        if let Some(start) = text.find(&marker) {
            let value_start = start + marker.len();
            let value = text[value_start..]
                .split(|ch: char| ch.is_whitespace() || ch == ',')
                .next()
                .unwrap_or("")
                .trim_matches('"')
                .trim_matches('\'')
                .trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// Formats an error and its source chain as multiline text.
fn error_chain(error: &(dyn std::error::Error)) -> String {
    let mut out = error.to_string();
    let mut source = error.source();
    while let Some(err) = source {
        out.push_str("\ncaused by: ");
        out.push_str(&err.to_string());
        source = err.source();
    }
    out
}

#[cfg(test)]
#[path = "AppLoggerTests.rs"]
mod tests;
