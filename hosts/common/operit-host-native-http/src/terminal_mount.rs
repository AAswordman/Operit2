//! Read-only desktop mounts. The HTTP adapter is private to one rclone process.
use axum::{extract::{Path, State}, http::{header, HeaderMap, Method, StatusCode}, response::{Html, IntoResponse, Response}, routing::get, Router};
use operit_host_api::{HostError, HostResult, TerminalDirectory, TerminalDirectoryMount};
use operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost;
use std::{path::PathBuf, process::{Child, Command, Stdio}, sync::Arc, time::Duration};

struct Mount {
    path: PathBuf,
    process: Child,
    server: tokio::task::AbortHandle,
}

impl Drop for Mount {
    /// Revoke the endpoint and release the kernel mount on startup failure or session close.
    fn drop(&mut self) {
        self.server.abort();
        #[cfg(target_os = "linux")]
        let _ = Command::new("fusermount3").arg("-uz").arg(&self.path).status();
        #[cfg(target_os = "macos")]
        let _ = Command::new("/sbin/umount").arg(&self.path).status();
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = std::fs::remove_dir(&self.path);
    }
}

/// Carries the endpoint capability in a private header, outside filenames and process arguments.
async fn serve(State((directory, key)): State<(Arc<dyn TerminalDirectory>, String)>,
    method: Method, headers: HeaderMap, path: Option<Path<String>>) -> Result<Response, StatusCode> {
    if headers.get("x-operit-mount").and_then(|value| value.to_str().ok()) != Some(&key) {
        return Err(StatusCode::FORBIDDEN);
    }
    let path = path.map(|Path(path)| path).unwrap_or_default();
    if path.is_empty() || path.ends_with('/') {
        let entries = directory.list(path.trim_end_matches('/')).await.map_err(|_| StatusCode::BAD_GATEWAY)?;
        let mut links = String::new();
        for entry in entries {
            let name = entry.name.bytes().map(|byte| format!("%{byte:02X}")).collect::<String>();
            let slash = if entry.isDirectory { "/" } else { "" };
            links.push_str(&format!("<a href=\"{name}{slash}\"></a>\n"));
        }
        return Ok(Html(links).into_response());
    }
    if method == Method::HEAD {
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", &path));
        let entries = directory.list(parent).await.map_err(|_| StatusCode::BAD_GATEWAY)?;
        let entry = entries.iter().find(|entry| entry.name == name).ok_or(StatusCode::NOT_FOUND)?;
        return Ok(([(header::CONTENT_LENGTH, entry.size.to_string())], ()).into_response());
    }
    let data = directory.read(&path).await.map_err(|_| StatusCode::BAD_GATEWAY)?;
    let Some(range) = headers.get(header::RANGE) else { return Ok(data.into_response()); };
    let invalid = StatusCode::RANGE_NOT_SATISFIABLE;
    let (start, end) = range.to_str().ok().and_then(|v| v.strip_prefix("bytes="))
        .and_then(|v| v.split_once('-')).ok_or(invalid)?;
    let start = start.parse::<usize>().map_err(|_| invalid)?;
    if start >= data.len() { return Err(invalid); }
    let last = data.len() - 1;
    let end = if end.is_empty() { last } else { end.parse::<usize>().map_err(|_| invalid)?.min(last) };
    if start > end { return Err(invalid); }
    let range = format!("bytes {start}-{end}/{}", data.len());
    Ok((StatusCode::PARTIAL_CONTENT, [(header::CONTENT_RANGE, range)], axum::body::Bytes::from(data).slice(start..=end)).into_response())
}

/// Starts the native driver and waits for the OS to expose the mount before launching any shell.
pub fn attach(directory: Arc<dyn TerminalDirectory>, key: String) -> HostResult<TerminalDirectoryMount> {
    NativeHostRuntimeTaskSchedulerHost::new().runNetworkTask("terminal-mount", move || async move {
        directory.list("").await?;
        let path = std::env::temp_dir().join(format!("operit-{}", &key[..12]));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/", listener.local_addr()?);
        let mut command = Command::new("rclone");
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x08000000);
        #[cfg(unix)]
        std::fs::create_dir(&path)?;
        let process = command.args(["mount", ":http:"]).arg(&path)
            .args(["--http-url", &url, "--read-only", "--dir-cache-time", "0s", "--attr-timeout", "0s"])
            .env("RCLONE_HTTP_HEADERS", format!("X-Operit-Mount,{key}")).env("NO_PROXY", "127.0.0.1")
            .stdin(Stdio::null()).spawn().map_err(|error| {
                let _ = std::fs::remove_dir(&path);
                HostError::new(format!("Remote mounts require rclone and a filesystem driver: {error}"))
            })?;
        let app = Router::new().route("/", get(serve)).route("/*path", get(serve)).with_state((directory, key));
        let server = tokio::spawn(async move { axum::serve(listener, app).await }).abort_handle();
        let mut mount = Mount { path, process, server };
        for _ in 0..200 {
            if let Some(status) = mount.process.try_wait()? {
                return Err(HostError::new(format!("Remote mount failed ({status}). Check FUSE or WinFsp")));
            }
            #[cfg(unix)]
            let ready = {
                use std::os::unix::fs::MetadataExt;
                mount.path.metadata()?.dev() != std::env::temp_dir().metadata()?.dev()
            };
            #[cfg(windows)]
            let ready = mount.path.is_dir();
            if ready { return Ok(TerminalDirectoryMount { path: mount.path.to_string_lossy().into_owned(), lease: Box::new(mount) }); }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Err(HostError::new("Remote filesystem mount timed out"))
    })
}
