"""The whole Weir extension kit for Python 3.9+: one file, no packages to install.

    from weir import extension, Retry, Wait

    def poll(config, secrets, cursor, emit, log, **_):
        emit("ORDER-1:ready", {"key": "ORDER-1"})
        return {"cursor": "1"}

    extension({"poll:ticket": poll})
"""
import json
import os
import sys
import threading


class Retry(Exception):
    """An error that is worth another try, such as a dropped connection."""


class Wait:
    """The outside is not ready yet. Weir calls again after this many seconds."""

    def __init__(self, seconds, reason=""):
        self.seconds, self.reason = seconds, reason


def extension(handlers):
    out = sys.stdout
    sys.stdout = sys.stderr  # a stray print() becomes a log line, not an answer

    def send(message):
        out.write(json.dumps(message, ensure_ascii=False) + "\n")
        out.flush()

    def emit(event_id, data=None):
        if not event_id:
            raise ValueError("an event needs an id that is the same every time")
        send({"emit": {"id": str(event_id), "data": data or {}}})

    def watch():
        for line in sys.stdin:
            if json.loads(line).get("cancel"):
                os._exit(1)

    call = json.loads(sys.stdin.readline())
    threading.Thread(target=watch, daemon=True).start()
    try:
        handler = handlers.get(call["method"])
        if handler is None:
            raise ValueError(f'this extension has no "{call["method"]}"')
        result = handler(**call["params"], emit=emit, log=lambda text: send({"log": str(text)}))
        if isinstance(result, Wait):
            send({"id": call["id"], "wait": {"seconds": result.seconds, "reason": result.reason}})
        else:
            send({"id": call["id"], "result": result or {}})
    except Exception as error:  # noqa: BLE001 - every failure has to reach the person
        send({"id": call["id"], "error": {"message": str(error) or type(error).__name__, "retry": isinstance(error, Retry)}})
    out.flush()
    os._exit(0)
