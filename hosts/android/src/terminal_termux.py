"""Runs as Termux's app user and relays a real Bash PTY to Operit."""

import errno
import fcntl
import json
import os
import pty
import select
import signal
import socket
import struct
import sys
import termios
import time


def connect(port, token, role):
    """Authenticates one connection using the per-session launch token."""
    connection = socket.create_connection(("127.0.0.1", int(port)), timeout=10)
    connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    connection.sendall(token.encode("ascii") + role)
    return connection


def child_signal(_signum, _frame):
    """Lets Python deliver SIGCHLD to the nonblocking wakeup pipe."""


def relay(master, data, control, child, wakeup):
    """Reports the real child exit even when the terminal output is backpressured."""
    pending_input = bytearray()
    pending_output = bytearray()
    sizes = bytearray()
    status = None
    exited_at = last_output = None
    output_open = True
    os.set_blocking(master, False)
    data.setblocking(False)
    try:
        while True:
            timeout = None
            if status is not None:
                if not output_open and not pending_output:
                    return
                deadline = exited_at + 1
                if not pending_output:
                    deadline = min(deadline, last_output + 0.1)
                timeout = deadline - time.monotonic()
                if timeout <= 0:
                    return
            readers = [control, wakeup]
            writers = []
            if output_open and len(pending_output) < 65536:
                readers.append(master)
            if status is None and len(pending_input) < 65536:
                readers.append(data)
            if pending_input and output_open and status is None:
                writers.append(master)
            if pending_output:
                writers.append(data)
            readable, writable, _ = select.select(readers, writers, [], timeout)
            if wakeup in readable:
                os.read(wakeup, 4096)
                if status is None:
                    waited, child_status = os.waitpid(child, os.WNOHANG)
                    if waited:
                        status = child_status
                        code = os.waitstatus_to_exitcode(status)
                        control.sendall(struct.pack("!i", code if code >= 0 else 128 - code))
                        exited_at = last_output = time.monotonic()
            if control in readable:
                chunk = control.recv(4096)
                if not chunk:
                    return
                sizes.extend(chunk)
                while len(sizes) >= 4:
                    rows, cols = struct.unpack("!HH", sizes[:4])
                    del sizes[:4]
                    fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
            if data in readable:
                chunk = data.recv(16384)
                if not chunk:
                    return
                pending_input.extend(chunk)
            if master in readable:
                try:
                    chunk = os.read(master, 16384)
                except OSError as error:
                    if error.errno == errno.EIO:
                        chunk = b""
                    else:
                        raise
                if chunk:
                    pending_output.extend(chunk)
                    last_output = time.monotonic()
                else:
                    output_open = False
            if master in writable:
                try:
                    del pending_input[:os.write(master, pending_input)]
                except BlockingIOError:
                    pass
            if data in writable:
                try:
                    del pending_output[:data.send(pending_output)]
                except BlockingIOError:
                    pass
    finally:
        os.close(master)
        if status is None:
            try:
                os.killpg(child, signal.SIGKILL)
            except ProcessLookupError:
                pass
            os.waitpid(child, 0)


def run(data, control, rows, cols, prompt, directory, mode, command, document_bridge):
    """Installs the exit event before forking, including for immediately exiting shells."""
    wakeup, notify = os.pipe2(os.O_NONBLOCK | os.O_CLOEXEC)
    previous = signal.signal(signal.SIGCHLD, child_signal)
    previous_fd = signal.set_wakeup_fd(notify)
    try:
        launch(data, control, rows, cols, prompt, directory, mode, command, document_bridge, wakeup)
    finally:
        signal.set_wakeup_fd(previous_fd)
        signal.signal(signal.SIGCHLD, previous)
        os.close(notify)
        os.close(wakeup)


def launch(data, control, rows, cols, prompt, directory, mode, command, document_bridge, wakeup):
    """Starts Bash with the requested PTY settings and relays its streams."""
    child, master = pty.fork()
    if child == 0:
        try:
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
            os.chdir(os.environ["HOME"] if document_bridge else directory)
            os.environ["TERM"] = "xterm-256color"
            if mode == "command":
                os.environ["GIT_PAGER"] = "cat"
            if prompt:
                os.environ.update(PROMPT_COMMAND=prompt, PS1="$PWD $ ")
            else:
                os.environ.pop("PROMPT_COMMAND", None)
                os.environ.pop("PS1", None)
            shell = os.path.join(os.environ["PREFIX"], "bin", "bash")
            arguments = [shell, "--noprofile", "--norc"] + (["-c", command] if mode == "command" else ["-i"])
            if document_bridge:
                os.environ.update(PROOT_LOADER=document_bridge["loader"], PROOT_TMP_DIR=os.path.join(os.environ["PREFIX"], "tmp"))
                arguments = [document_bridge["proot"], "--operit-document-fs=" + document_bridge["endpoint"], "-r", "/", "-w", directory] + arguments
            os.execv(arguments[0], arguments)
        except BaseException as error:
            print(f"Termux Bash startup failed: {error}", file=sys.stderr, flush=True)
            os._exit(126)
    relay(master, data, control, child, wakeup)


if __name__ == "__main__":
    port, token, rows, cols, prompt, directory, mode, command, document_bridge = sys.argv[1:]
    with connect(port, token, b"D") as data, connect(port, token, b"C") as control:
        run(data, control, int(rows), int(cols), prompt, directory, mode, command, json.loads(document_bridge))
