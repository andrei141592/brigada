"""Run with python3 -ISB scripts/brigada/test-context.py."""
from pathlib import Path
import runpy
import tempfile

sample = runpy.run_path(str(Path(__file__).with_name("codex-context.py")))["sample"]
with tempfile.TemporaryDirectory() as root:
    proc = Path(root)
    pid = proc / "123"
    fd = pid / "fd"
    fd.mkdir(parents=True)
    (pid / "comm").write_bytes(b"codex\n")
    (pid / "environ").write_bytes(b"HERDR_SOCKET_PATH=/test\0HERDR_PANE_ID=w1:p2\0")
    log = proc / "rollout-one.jsonl"
    meta = b'{"type":"session_meta","payload":{"source":"cli"}}\n'
    event = b'{"timestamp":"now","ordinal":6,"type":"compacted","payload":{}}\n'
    log.write_bytes(meta + b'{"type":"event_msg","payload":{"type":"compacted"}}\n')
    (fd / "1").symlink_to(log)
    cache = {}
    assert sample(proc, "/other", cache) == {}
    assert sample(proc, "/test", cache) == {"w1:p2": (0, False, 0)}
    with log.open("ab", buffering=0) as writer:
        import json
        def usage(total):
            info = dict(last_token_usage=dict(total_tokens=total), model_context_window=258400)
            return json.dumps(dict(type="event_msg", payload=dict(type="token_count", info=info)),
                              separators=(",", ":")).encode() + b"\n"
        for total, percent in [(100, 0), (119165, 43), (214859, 82), (300000, 100)]:
            writer.write(usage(total)[:-1])
            sample(proc, "/test", cache)
            writer.write(b"\n")
            assert sample(proc, "/test", cache)["w1:p2"][2] == percent
        writer.write(event * 2 + event[:-1])
        assert sample(proc, "/test", cache) == {"w1:p2": (2, False, None)}
        writer.write(b"\n")
        assert sample(proc, "/test", cache) == {"w1:p2": (3, False, None)}
        writer.write(b'{"type":"response_item","payload":{"type":"function_call","name":"request_user_input_async"}}\n')
        assert sample(proc, "/test", cache) == {"w1:p2": (3, True, None)}
        writer.write(b'{"type":"response_item","payload":{"type":"message","role":"user","content":"<send_user_message_question_reply>"}}\n')
        assert sample(proc, "/test", cache) == {"w1:p2": (3, False, None)}
    second = proc / "rollout-two.jsonl"
    second.write_bytes(meta + event)
    (fd / "2").symlink_to(second)
    assert sample(proc, "/test", cache) == {}
    (fd / "1").unlink()
    assert sample(proc, "/test", cache) == {"w1:p2": (1, False, None)}
    (fd / "2").unlink()
    assert sample(proc, "/test", cache) == {}
print("Codex context OK")

with tempfile.TemporaryDirectory() as root:
    import json
    home = Path(root)
    proc = home / "proc"
    pid = proc / "123"
    pid.mkdir(parents=True)
    (pid / "comm").write_bytes(b"claude\n")
    (pid / "environ").write_bytes(b"HERDR_SOCKET_PATH=/test\0HERDR_PANE_ID=w1:p3\0")
    (pid / "stat").write_text("123 (claude) " + "0 " * 19 + "999")
    registration = home / ".claude/sessions/123.json"
    registration.parent.mkdir(parents=True)
    session = "12345678-1234-1234-1234-123456789012"
    data = dict(sessionId=session, pid=123, procStart="999", cwd="/work/demo", kind="interactive")
    registration.write_text(json.dumps(data))
    log = home / ".claude/projects/-work-demo" / (session + ".jsonl")
    log.parent.mkdir(parents=True)
    log.write_bytes(b'{"type":"user","message":{"subtype":"compact_boundary"}}\n')
    cache = {}
    assert sample(proc, "/test", cache, home) == {"w1:p3": (0, False, None)}
    with log.open("ab", buffering=0) as writer:
        writer.write(b'{"type":"system","subtype":"compact_boundary"}')
        assert sample(proc, "/test", cache, home) == {"w1:p3": (0, False, None)}
        writer.write(b"\n")
        assert sample(proc, "/test", cache, home) == {"w1:p3": (1, False, None)}
        assert sample(proc, "/test", cache, home) == {"w1:p3": (1, False, None)}
    registration.write_text(json.dumps(dict(data, procStart="888")))
    assert sample(proc, "/test", cache, home) == {}
print("Claude context OK")
