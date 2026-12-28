from weir import extension


def echo(prompt, **_):
    empty = {k: [] for k in ("decisions", "risks", "checks", "files", "questions", "findings")}
    return {"result": {"title": "Echo", "conclusion": prompt, "body": prompt, "verdict": "none", **empty}, "session": None, "tokens": 0}


extension({"agent:echo": echo})
