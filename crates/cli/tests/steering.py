"""Send steering and a follow-up during an actual Seatbelt shell command."""
import os
import sys
import tempfile
import time
from pathlib import Path

from harness import spawn

with tempfile.TemporaryDirectory() as tmp:
    repo = Path(tmp) / "repo"
    repo.mkdir()
    env = dict(os.environ, TERM="xterm-256color", PANDA_HOME=tmp + "/state", PANDA_STEERING_FIXTURE="1")
    argv = [sys.argv[1], "--exact", "active::tests::fixture", "--nocapture"]
    with spawn(argv, repo, env, size=(24, 90)) as term:
        deadline = time.monotonic() + 10
        term.expect(b"RUNNINGFIXTURE", timeout=10)
        term.send(b"wrong\x1b")
        time.sleep(0.08)
        term.send(b":mo\t\r0cwcorrection\rnext\x1b\r")
        assert term.wait(deadline - time.monotonic()) == 0, bytes(term.output[-1600:])
