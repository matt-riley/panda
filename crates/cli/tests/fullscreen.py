"""Exercise Panda's native terminal entry point with a disposable PTY."""
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path

from harness import saved_session, spawn

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    repo = root / 'repo'
    repo.mkdir()
    env=dict(os.environ, TERM="xterm-256color", PANDA_HOME=str(root / "state"))
    subprocess.run([sys.argv[1]],cwd=repo,env=env,input=b"/quit\n",check=True,stdout=subprocess.DEVNULL)
    saved=saved_session(root / "state")
    saved["name"]="Quartz branch"
    saved["history"]=[
        {"User":"\n".join(f"older message {i}" for i in range(30))},
        {"Assistant":{"text":"","calls":[{"id":"one","name":"edit","args":{"path":"style.css","old":"serif","new":"mono"}}]}},
        {"Result":{"id":"one","isError":False,"text":"saved\n  1  before\n− 2  font: serif;\n+ 2  font: mono;\n  3  after"}}
    ]
    saved["history"].insert(0, {"User": "The saffron fixture belongs to the typography test."})
    saved["history"].append({"User":"Summarize the change."})
    saved["history"].append({"Assistant":{"text":"## Summary\n\nUse **bold** and `inline`.","calls":[]}})
    with sqlite3.connect(root / "state" / "sessions.sqlite3") as db:
        db.execute("update sessions set data=? where id=1",(json.dumps(saved),))
    env.pop('NO_COLOR', None)
    with spawn([sys.argv[1]], repo, env, size=(28, 90), timeout=6) as term:
        expect, send = term.expect, term.send
        expect(b'\x1b[?1049h')
        expect('─'.encode())
        expect(b'insert')
        expect(b'deepseek-flash')
        send(b':resume\r')
        expect(b'Resume session')
        send(b'quartz')
        expect(b'inline')
        send(b'\x1b')
        expect(b'session 2')
        send(b':resume\r')
        expect(b'Resume session')
        send(b'saffron')
        expect(b'typography')
        send(b'\r')
        expect('− 2  font: serif;'.encode())
        expect(b'\x1b[32;48;5;22m')
        expect(b'+ 2  font: mono;')
        expect(b'bold')
        assert b'** and `inline`' not in term.pending
        expect(b'deepseek-flash')
        send(b'\x1b[5~')
        expect(b'older message 0')
        send(b'\x1b[6~')
        expect(b'+ 2  font: mono;')
        term.resize(18, 60)
        expect(('─'*59).encode())
        send(b'\x1b')
        expect(b'normal')
        send(b'i')
        expect(b'insert')
        send(b'/login\r')
        expect(b'providers')
        send(b'openai')
        expect(b'OpenAI')
        send(b'\r')
        expect(b'Sign')
        expect(b'device')
        send(b'\x1b')
        expect(b'insert')
        (root / 'state/openrouter.key').write_text('fixture')
        (root / 'state/catalog-openrouter.json').write_text(json.dumps([['fixture/alpha',8192], ['fixture/beta',8192], ['openai/gpt-fixture',8192]]))
        send(b'\x1b')
        expect(b'normal')
        send(b':mo')
        expect(b':model  :models')
        send(b'\t\r')
        expect(b'models')
        send(b'fixture')
        send(b'\x1b[B\r')
        expect(b'openrouter/fixture/beta')
        send(b'i')
        expect(b'insert')
        (root / 'state/codex-efforts.json').write_text(json.dumps({'gpt-fixture':['low','ultra']}))
        send(b':model openai gpt-fixture\r')
        expect(b'gpt-fixture')
        send(b'/effort\r')
        expect(b'Reasoning')
        send(b'ultra\r')
        expect(b'Thinking effort ultra')
        send(b':model deepseek checked\r')
        expect(b'deepseek/checked')
        assert json.loads((root / 'state/model.json').read_text()) == ['deepseek', 'checked']
        send(b'\x1b[200~first\nsecond\nthird\nfourth\nfifth\x1b[201~')
        expect(b'fifth')
        expect(b'deepseek/checked')
        send(b'\x03')
        expect(b'insert')
        send(b'draft\x1b')
        expect(b'normal')
        send(b':q\r')
        expect(b'\x1b[?1049l')
