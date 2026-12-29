from weir import Runner, start


class Echo(Runner):
    def run(self, call):
        empty = {k: [] for k in ("decisions", "risks", "checks", "files", "questions", "findings")}
        result = {"title": "Echo", "conclusion": call.prompt, "body": call.prompt, "verdict": "none", **empty}
        return {"result": result, "session": None, "tokens": 0}


start(runners={"echo": Echo()})
