# Terminal command execution

Super Admin exposes two launch modes over the existing Host PTY transport.

- `terminal` / SDK `runStream`: start a fresh command process in the current file
  directory. The complete script is supplied before execution. Each invocation
  has its own variables, environment changes and working directory changes.
- `terminal_open` / SDK `open`: start a persistent interactive shell in the
  current file directory. Input is literal, and the shell retains its variables,
  directory and foreground programs until it exits or the caller closes it.
  Typing a command does not create a managed exit receipt.

Both modes support `get_screen`, `input` and `close` while running. `input` can
send text and Enter in one atomic write. Ctrl+C sends only the control byte; it
does not type a literal `c` first. A write copies its writer handle under the
registry lock, then releases that lock before OS I/O, so a slow write cannot
retain the registry needed by screen reads or other sessions.

The legacy SDK `create` + `exec` APIs retain their persistent-shell protocol.
New process launches bypass it. Managed commands interrupt only on
timeout. Reader errors retire the session and retain the original error; failed
timeout cleanup retires the session while retaining the timeout receipt.

## Process launch and completion

`TerminalHost::openTerminalSession` receives the selected terminal profile,
resolved working directory and an optional complete script. Omitting the script
opens an interactive shell. `ProfileTerminalHost` records the immutable backend
owner; the publishing wrapper forwards the same request and session identity.

POSIX, Android PRoot and Android system shells receive `-c` with a literal script
argument. Chroot passes launch mode and script as literal arguments through the
root/mount bootstrap. Termux passes them through the Android service to its
Python PTY owner. The iOS ARM64 bridge supplies the script before loading the
guest shell. OHOS preserves its QEMU launcher prefix and passes shell arguments
through the guest directory bootstrap.

Android chroot mounts are prepared as Root, then a host-native bootstrap enters
the rootfs and applies the original app supplementary groups, GID and UID before
executing any guest program. Both interactive and command modes use this boundary.
Guest HOME is app-owned. Explicit `su` invokes the authorized Android Root manager
with guest Bash, retaining the chroot and its private mount namespace. It does not
require a guest Root password or a setuid executable in the rootfs.

Windows uses a Host-owned temporary UTF-8 script file and launches Bash with the
file path or PowerShell with `-File`. This avoids Windows command-line size limits
and the observed silent truncation of long `-c` arguments in the packaged Bash
runtime. WSL maps the script path through the explicitly selected distribution.
The script file is deleted on observed process exit or session teardown.

The browser guest receives a read-only launch file over its existing 9P mount.
The guest relay starts the shell with that file before accepting terminal input
and emits a process-exit record derived from `waitpid`. This requires rebuilding
and distributing the V86 runtime image with the updated relay and init program.
An older guest image reports an explicit version error rather than running a
different execution protocol.

The shared observer samples Host process status and drains output using finite
Host tasks, with Host-owned 25 ms delays between samples. Completion depends on
actual process exit, never silence, prompt appearance or output-channel EOF.
After exit, it drains until 100 ms without output, with a one-second maximum
drain period. A descendant retaining the PTY cannot hold the parent's receipt
indefinitely. Termux and the browser relay likewise observe the child separately
from output EOF. Retained command output is bounded to the latest 1 MiB.

The publishing wrapper registers command presentation before announcing the
session. Its process observer is the only Host output reader and fans the original
bytes out to workspace viewers. Each viewer receives the submitted script as a
presentation header, retained output, then live bytes; the header is independent
of output replay eviction. This header never enters SDK receipts or AI output.
Interactive PTYs continue to use the shared asynchronous output reader.

## Foreground waiting and cleanup

Super Admin consumes SDK `runStream` through actual process completion. The
outer package execution owns the foreground wait, including startup and output
file persistence: it waits up to 20 seconds, then returns an `execution_id` if
work is still running. `package_wait` collects later output and the final result
without invoking the command again. Proxy `timeout_ms: 0` returns immediately.
There is no terminal-specific wait tool or foreground budget. Start events expose
the `sessionId` for input, screen and close while execution continues.

Super Admin projects SDK start/chunk events and final command receipts into an
explicit AI result contract: session identity, platform/interpreter, streamed
output, exit code and execution state. Command output is delivered only in chunk
events; the final AI result omits `output` and contains completion metadata and,
for large retained output, its file reference. Unread chunks remain in the
package execution and are collected through `package_wait`, even after completion.
No text comparison is used to deduplicate output: identical consecutive chunks
are still distinct output. SDK receipts retain complete output and the original command
for programmatic consumers, but the AI result never forwards that `command` or
unlisted SDK fields. The submitted script already belongs to the tool call;
returning it again on each observation needlessly duplicates it in model history.
Oversized output is saved separately and returns its file reference and character
count through the same contract. Actual stdout is preserved, including commands
that intentionally print their own source; no content-based stripping is applied.

Running processes remain Host-owned after the foreground wait expires. The
plugin holds its session lease until the stream completes or fails. After output
collection and any large-output file persistence, Super Admin closes its one-shot
session before returning the final result. A failed stream also closes its
session. The final receipt's `sessionId` identifies the execution; it does not
keep a live terminal available for subsequent screen reads or input. Closing the
terminal releases process, PTY and relay resources without deleting output and
receipts already retained by the package execution, so `package_wait` can still
collect unread output after completion.

A live interactive shell remains protected until explicit `close` or shell exit.
Its `commandRunning` field represents the live session process, not the status
of each manually typed command. Exited interactive sessions are reclaimed by the
plugin's minute clock after ten minutes without activity. Exact record identity,
activity revision and leases are checked after each async probe, and Host
`closeIfIdle` validates the session family and running state atomically. Manual
workspace terminals and terminals owned by other plugins are outside Super
Admin's cleanup registry.

The managed observer registry retains at most 32 entries and may evict completed
receipts to admit a new process. It never evicts running work. Super Admin closes
its completed one-shot sessions; direct SDK callers own their session lifecycle.

## Verification

The terminal contract fixture exercises real Linux Bash and Windows Bash and
PowerShell processes: scripts without a trailing newline, long scripts, syntax
errors, silent exit, output redirection, input while observing, Ctrl+C, close and
persistent interactive state. Core tests cover bounded waits, owner isolation,
late streamed output and independent fresh commands. Node tests exercise the
generated SDK and production plugin's cleanup and concurrency behavior.

`tools/tests/test_terminal_process_relays.py` runs the production Termux Python
helper and browser C relay on POSIX, including a parent exiting while a
descendant holds output open. The Android fixture also supports an ARM64 target
check. These checks do not establish Android Root/Shizuku/PRoot device behavior,
iOS/Objective-C++ execution, OHOS execution or an installed browser guest image.
