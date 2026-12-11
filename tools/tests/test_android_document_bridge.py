"""Exercises the production PRoot adapter against a provider with no native directory tree."""
import array
import errno
import os
from pathlib import Path
import socket
import stat
import struct
import subprocess
import tempfile
import threading
import unittest
import uuid

ROOT = Path(__file__).resolve().parents[2]
PROOT = ROOT / "core/target/document-proot-linux/src/proot"
MOUNT = "/virtual/android/documents/opaque-tree"


class Provider:
    """Owns opaque directory records and memfds; none of the guest paths exists on the host."""
    def __init__(self):
        self.name = "operit-test-" + uuid.uuid4().hex
        self.server = socket.socket(socket.AF_UNIX)
        self.server.bind("\0" + self.name)
        self.server.listen()
        pipe_read, pipe_write = os.pipe()
        os.write(pipe_write, b"provider pipe bytes")
        os.close(pipe_write)
        self.entries = {"": None, "denied": None, "pipe": pipe_read}
        self.opens = []
        self.closed = False
        self.thread = threading.Thread(target=self.serve, daemon=True)
        self.thread.start()

    def metadata(self, path):
        """Returns the architecture-independent metadata frame used by the Android owner."""
        if path not in self.entries:
            raise OSError(errno.ENOENT, path)
        fd = self.entries[path]
        return struct.pack("!QQQQ", 0 if fd is None else os.fstat(fd).st_size, 123000,
                           (stat.S_IFDIR | 0o755) if fd is None else (stat.S_IFREG | 0o644),
                           abs(hash(path)) & 0xffffffff)

    @staticmethod
    def read(connection, count):
        """Reads exactly one bounded protocol field."""
        result = b""
        while len(result) < count:
            part = connection.recv(count - len(result))
            if not part:
                raise EOFError()
            result += part
        return result

    def serve(self):
        """Transfers open capabilities using SCM_RIGHTS, including directory marker descriptors."""
        while not self.closed:
            try:
                connection, _ = self.server.accept()
            except OSError:
                return
            with connection:
                descriptor = None
                opcode = -1
                try:
                    magic, opcode, flags, a, b = struct.unpack("!IIIII", self.read(connection, 20))
                    assert magic == 0x4f444653
                    path = self.read(connection, a).decode()
                    target = self.read(connection, b).decode()
                    if opcode == 0:
                        payload = MOUNT.encode() + b"\0"
                    else:
                        assert path == MOUNT or path.startswith(MOUNT + "/"), path
                        path = path[len(MOUNT):].lstrip("/")
                        if path == "denied" or path.startswith("denied/"):
                            raise OSError(errno.EACCES, "grant revoked")
                        if opcode == 1:
                            payload = self.metadata(path)
                        elif opcode == 2:
                            flags = (flags & 3) | (os.O_CREAT if flags & 4 else 0) | (os.O_EXCL if flags & 8 else 0) | (os.O_TRUNC if flags & 16 else 0) | (os.O_APPEND if flags & 32 else 0) | (os.O_DIRECTORY if flags & 64 else 0)
                            if path in self.entries and flags & os.O_CREAT and flags & os.O_EXCL:
                                raise OSError(errno.EEXIST, path)
                            if path not in self.entries:
                                if not flags & os.O_CREAT:
                                    raise OSError(errno.ENOENT, path)
                                self.entries[path] = os.memfd_create("opaque-provider-file")
                            fd = self.entries[path]
                            descriptor = os.open("/dev/null", os.O_RDONLY) if fd is None else (
                                os.dup(fd) if path == "pipe" else os.open(f"/proc/self/fd/{fd}", flags & (os.O_ACCMODE | os.O_TRUNC | os.O_APPEND)))
                            payload = self.metadata(path)
                            self.opens.append((path, flags))
                        elif opcode == 3:
                            self.metadata(path)
                            prefix = path + "/" if path else ""
                            children = [p for p in self.entries if p.startswith(prefix) and
                                        p != path and "/" not in p[len(prefix):]]
                            payload = struct.pack("!I", len(children))
                            for child in sorted(children):
                                name = child[len(prefix):].encode()
                                payload += self.metadata(child) + struct.pack("!I", len(name)) + name
                        elif opcode == 4:
                            if path in self.entries:
                                raise OSError(errno.EEXIST, path)
                            self.entries[path] = None
                            payload = b""
                        elif opcode == 5:
                            if path not in self.entries:
                                raise OSError(errno.ENOENT, path)
                            self.entries.pop(path)
                            payload = b""
                        elif opcode == 6:
                            destination = target[len(MOUNT):].lstrip("/")
                            self.entries[destination] = self.entries.pop(path)
                            payload = b""
                        elif opcode == 7:
                            self.metadata(path)
                            payload = b""
                        else:
                            raise OSError(errno.EOPNOTSUPP, "unsupported operation")
                    packet = struct.pack("!iI", 0, len(payload)) + payload
                    rights = [] if descriptor is None else [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array("i", [descriptor]))]
                    connection.sendmsg([packet], rights)
                except OSError as error:
                    payload = bytes(32) if opcode == 2 else b""
                    connection.sendall(struct.pack("!iI", -error.errno, len(payload)) + payload)
                finally:
                    if descriptor is not None:
                        os.close(descriptor)

    def close(self):
        """Releases provider-owned descriptors after the process tree has exited."""
        self.closed = True
        self.server.close()
        for fd in set(self.entries.values()) - {None}:
            os.close(fd)


class DocumentBridgeTest(unittest.TestCase):
    """Runs real guest filesystem calls across the production syscall and fd-transfer adapter."""
    def test_live_filesystem_and_descriptor_inheritance(self):
        if not PROOT.exists():
            self.fail(f"Build the production PRoot adapter before running: {PROOT}")
        guest = r'''
import errno, mmap, os, stat
root = "/virtual/android/documents/opaque-tree"
assert os.getcwd() == root
os.chdir(root)
assert os.getcwd() == root
os.mkdir("项目 with spaces")
directory = os.open("项目 with spaces", os.O_RDONLY | os.O_DIRECTORY)
fd = os.open("first.txt", os.O_RDWR | os.O_CREAT | os.O_EXCL, 0o600, dir_fd=directory)
os.write(fd, b"live provider data")
assert os.pread(fd, 4, 5) == b"prov"
with mmap.mmap(fd, 0) as memory:
    assert memory[:] == b"live provider data"
with open(root + "/pipe", "rb", buffering=0) as pipe:
    assert pipe.read() == b"provider pipe bytes"
write_only = os.open("first.txt", os.O_WRONLY, dir_fd=directory)
try:
    os.read(write_only, 1)
    raise AssertionError("write-only provider capability was readable")
except OSError as error:
    assert error.errno == errno.EBADF
os.close(write_only)
assert stat.S_ISDIR(os.fstat(directory).st_mode)
assert os.listdir(directory) == ["first.txt"]
os.lseek(directory, 0, os.SEEK_SET)
assert os.listdir(os.dup(directory)) == ["first.txt"]
os.set_inheritable(directory, True)
import subprocess, sys
subprocess.run([sys.executable, "-c", "import os; assert os.listdir(" + str(directory) + ") == ['first.txt']"], close_fds=False, check=True)
child = os.fork()
if child == 0:
    os.pwrite(fd, b"LIVE", 0)
    assert os.listdir(directory) == ["first.txt"]
    os._exit(0)
assert os.waitpid(child, 0)[1] == 0
assert os.pread(fd, 4, 0) == b"LIVE"
os.close(fd)
os.rename("first.txt", "renamed.txt", src_dir_fd=directory, dst_dir_fd=directory)
assert os.stat("renamed.txt", dir_fd=directory).st_size == 18
assert os.listdir("项目 with spaces") == ["renamed.txt"]
os.chdir("项目 with spaces")
assert os.getcwd() == root + "/项目 with spaces"
with open("renamed.txt", "rb") as file:
    assert file.read() == b"LIVE provider data"
os.unlink("renamed.txt")
os.chdir("..")
os.rmdir("项目 with spaces")
try:
    os.listdir("denied")
    raise AssertionError("revoked grant was accepted")
except PermissionError:
    pass
os.close(directory)
print("DOCUMENT_BRIDGE_PASSED")
'''
        for seccomp in (True, False):
            with self.subTest(seccomp=seccomp):
                provider = Provider()
                try:
                    environment = os.environ.copy()
                    if not seccomp:
                        environment["PROOT_NO_SECCOMP"] = "1"
                    result = subprocess.run([str(PROOT), "-0", f"--operit-document-fs={provider.name}",
                                             "--kill-on-exit", "-r", "/", "-w", MOUNT, "/usr/bin/python3", "-c", guest],
                                            env=environment, capture_output=True, text=True, timeout=45)
                    self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                    self.assertIn("DOCUMENT_BRIDGE_PASSED", result.stdout)
                    self.assertTrue(any(path.endswith("first.txt") for path, _ in provider.opens))
                finally:
                    provider.close()


if __name__ == "__main__":
    unittest.main()
