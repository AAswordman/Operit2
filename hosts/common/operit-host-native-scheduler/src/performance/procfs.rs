use super::*;
use std::fs;

/// Correlates Linux, Android and OHOS task ids with perf and system traces.
pub(crate) fn thread_id() -> Option<u64> {
    let id = unsafe { libc::syscall(libc::SYS_gettid) };
    (id > 0).then_some(id as u64)
}

/// Parses /proc stat after the final parenthesis since comm may contain spaces and parentheses.
fn parse(text: &str, hz: u64) -> Option<(HostThreadSample, u64)> {
    let (id, rest) = text.split_once(" (")?;
    let (name, rest) = rest.rsplit_once(") ")?;
    let mut fields = rest.split_ascii_whitespace();
    let state = match fields.next()? {
        "R" => "runnable",
        "S" => "sleeping",
        "D" => "uninterruptible",
        "T" => "stopped",
        "Z" => "zombie",
        "I" => "idle",
        other => other,
    };
    let user = fields.nth(10)?.parse::<u64>().ok()?;
    let kernel = fields.next()?.parse::<u64>().ok()?;
    let pages = fields.nth(8)?.parse().ok()?;
    Some((
        HostThreadSample {
            tid: id.parse().ok()?,
            name: Some(name.to_owned()),
            state: state.to_owned(),
            cpuUs: Some((user + kernel) * 1_000_000 / hz),
        },
        pages,
    ))
}

/// Reads one process counter file per tick and enumerates tasks only on demand.
pub(crate) fn sample(threads: bool) -> HostResult<HostProcessSample> {
    // SAFETY: both selectors are process-wide constants with no pointer arguments.
    let (hz, page) = unsafe {
        (
            libc::sysconf(libc::_SC_CLK_TCK),
            libc::sysconf(libc::_SC_PAGESIZE),
        )
    };
    if hz <= 0 || page <= 0 {
        return Err(HostError::new("Invalid process counter units"));
    }
    let io = |err: std::io::Error| HostError::new(err.to_string());
    let stat = fs::read_to_string("/proc/self/stat").map_err(io)?;
    let (process, pages) =
        parse(&stat, hz as u64).ok_or_else(|| HostError::new("Invalid process stat"))?;
    let mut result = HostProcessSample {
        pid: Some(process.tid as u32),
        cpuUs: process.cpuUs,
        rssBytes: Some(pages * page as u64),
        ..Default::default()
    };
    if threads {
        for entry in fs::read_dir("/proc/self/task").map_err(io)? {
            // An individual thread may exit while the directory is being traversed.
            let path = entry.map_err(io)?.path().join("stat");
            let Ok(bytes) = fs::read(path) else { continue };
            if let Some((thread, _)) = parse(&String::from_utf8_lossy(&bytes), hz as u64) {
                result.threads.push(thread);
            }
        }
    }
    Ok(result)
}
