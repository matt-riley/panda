"""Shared helpers for the Python integration tests: PTY driving and saved-session reads."""
import fcntl
import json
import os
import pty
import select
import signal
import sqlite3
import struct
import termios
import time
from contextlib import contextmanager
from pathlib import Path

CURSOR_QUERY = b"\x1b[6n"


class Terminal:
    """The master side of a PTY: answers cursor queries and waits for markers.

    `output` keeps everything read; `expect` advances a cursor past each marker so
    later markers must appear after earlier ones.
    """

    def __init__(self, fd, size=(24, 80), timeout=8, cursor_reply=b"\x1b[1;1R"):
        self.fd, self.timeout, self.cursor_reply = fd, timeout, cursor_reply
        self.output = bytearray()
        self.cursor = 0
        self.resize(*size)

    def resize(self, rows, cols):
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

    def send(self, data):
        os.write(self.fd, data.encode() if isinstance(data, str) else data)

    def read(self, wait=0.1):
        """Read one chunk if one arrives within `wait`; None at end of file."""
        if not select.select([self.fd], [], [], wait)[0]:
            return b""
        try:
            chunk = os.read(self.fd, 65536)
        except OSError:  # Linux reports a closed PTY as EIO.
            return None
        if not chunk:
            return None
        self.output.extend(chunk)
        if CURSOR_QUERY in chunk:
            os.write(self.fd, self.cursor_reply)
        return chunk

    @property
    def pending(self):
        return bytes(self.output[self.cursor:])

    def skip(self):
        """Ignore everything read so far."""
        self.cursor = len(self.output)

    def expect(self, marker, timeout=None):
        marker = marker.encode() if isinstance(marker, str) else marker
        deadline = time.monotonic() + (self.timeout if timeout is None else timeout)
        while marker not in self.output[self.cursor:]:
            assert time.monotonic() < deadline, (marker, bytes(self.output[-1600:]))
            assert self.read() is not None, (marker, bytes(self.output[-1600:]))
        self.cursor = self.output.index(marker, self.cursor) + len(marker)


def open_terminal(**options):
    """A Terminal plus its slave fd, for callers that start the child themselves."""
    master, slave = pty.openpty()
    return Terminal(master, **options), slave


class Child(Terminal):
    """A Terminal whose child was forked onto the PTY."""

    def __init__(self, pid, fd, **options):
        super().__init__(fd, **options)
        self.pid, self.status = pid, None

    def wait(self, timeout):
        """Drain output until the child closes the PTY, killing it after `timeout`; return its exit code."""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline and self.read(0.05) is not None:
            pass
        if time.monotonic() >= deadline:
            os.kill(self.pid, signal.SIGKILL)
        _, status = os.waitpid(self.pid, 0)
        self.status = os.waitstatus_to_exitcode(status)
        return self.status


@contextmanager
def spawn(argv, cwd, env, stop=signal.SIGHUP, **options):
    """Run `argv` on a fresh PTY; on exit close it and stop the child with `stop` if it is still running."""
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(cwd)
        os.execve(argv[0], list(argv), env)
    try:
        child = Child(pid, fd, **options)
    except BaseException:
        os.close(fd)
        os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
        raise
    try:
        yield child
    finally:
        os.close(fd)
        if child.status is None and not os.waitpid(pid, os.WNOHANG)[0]:
            try:
                os.kill(pid, stop)
            except ProcessLookupError:
                pass
            os.waitpid(pid, 0)


def saved_sessions(state):
    """Every saved session in `state`, keyed by id."""
    with sqlite3.connect(Path(state) / "sessions.sqlite3") as db:
        return {sid: json.loads(data) for sid, data in db.execute("SELECT id,data FROM sessions")}


def saved_session(state, sid=None):
    """Session `sid`, or with no `sid` the only session, which must be #1."""
    sessions = saved_sessions(state)
    if sid is None:
        assert list(sessions) == [1], list(sessions)
        sid = 1
    return sessions[sid]
