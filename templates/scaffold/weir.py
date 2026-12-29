"""The whole Weir extension kit for Python 3.9+: one file, no packages to install.

    from weir import Trigger, start

    class Ticket(Trigger):
        def poll(self, call):
            call.emit("ORDER-1:ready", {"key": "ORDER-1"})

    start(triggers={"ticket": Ticket()})

Raise an exception to fail, or `Retry("...")` when trying again may help.
"""
import json
import os
import re
import subprocess
import sys
import threading
import urllib.error
import urllib.parse
import urllib.request
from abc import ABC, abstractmethod


class Retry(Exception):
    """An error that is worth another try, such as a dropped connection."""


class Wait:
    """The outside is not ready yet. Weir calls again after this many seconds.

    With `person` it goes on only when somebody does something elsewhere, so people are told.
    """

    def __init__(self, seconds, reason="", person=False):
        self.seconds, self.reason, self.person = seconds, reason, person


class Call:
    """What every call gets.

    config    the settings of this part in the pipeline
    settings  what is filled in once for the whole extension
    secrets   values of the secrets listed under `permissions.secrets`
    dry_run   a test run: change nothing outside
    context   run_id, step_id, attempt and idempotency_key
    emit(id, data), log(text)

    A trigger also gets `cursor`, a step `run` and `report`, a notifier `event`, a runner `system`, `prompt`, `schema`,
    `model`, `dir`, `write` and `resume`.
    """

    def __init__(self, params, send):
        self.settings, self.cursor = {}, None
        self.__dict__.update(params)
        self._send = send

    def log(self, text):
        """Writes a line that people see while it works."""
        self._send({"log": str(text)})

    def emit(self, event_id, data=None):
        """One id starts one run, once. Emit everything there is: Weir remembers what it has seen."""
        if isinstance(event_id, dict):  # written the way it is in JavaScript
            event_id, data = event_id.get("id"), event_id.get("data")
        if not event_id:
            raise ValueError("an event needs an id that is the same every time")
        self._send({"emit": {"id": str(event_id), "data": data or {}}})


class Trigger(ABC):
    """Looks for something to start on. Called every few minutes."""

    @abstractmethod
    def poll(self, call):
        """Emits what there is. `{"cursor": ...}` comes back as `call.cursor` the next time."""


class Step(ABC):
    """Does something when it is its turn."""

    @abstractmethod
    def run(self, call):
        """Gives back `{"output": {...}}`, or a `Wait`."""


class Host(ABC):
    """A place that keeps code, such as GitHub or GitLab, for an extension with `provides: [host]`."""

    @abstractmethod
    def pr(self, call):
        """Pushes `call.run["branch"]` and opens a pull request into `base`, or updates the one that is there."""

    @abstractmethod
    def checks(self, call):
        """Gives back a `Wait` until every check of the newest commit has passed, and raises when one has failed."""

    @abstractmethod
    def merge(self, call):
        """Merges what was approved, or else `sha`, into `base`, and no other commit."""


class Notifier(ABC):
    """Passes news on."""

    @abstractmethod
    def notify(self, call):
        """`call.event["kind"]` is waiting, failed or done."""


class Runner(ABC):
    """Runs an agent another way. This one may still change."""

    @abstractmethod
    def run(self, call):
        """Gives back `{"result": {...}}` in the shape of `call.schema`."""


_written = json.dumps
_trusted = None  # the address in the settings: the person who filled it in may have chosen one without https
_example = None  # while `weir ext check` looks at an example input, answers of services and programs come from there


def start(triggers=None, steps=None, notifiers=None, runners=None, host=None):
    """Hands each call of Weir to its part."""
    global _trusted, _example
    out, sys.stdout = sys.stdout, sys.stderr  # a stray print() becomes a log line, not an answer
    answers = {}
    for call_name, method, parts, kind in (
        ("poll", "poll", triggers, Trigger),
        ("run", "run", steps, Step),
        ("notify", "notify", notifiers, Notifier),
        ("agent", "run", runners, Runner),
    ):
        for name, part in (parts or {}).items():
            if not isinstance(part, kind):
                raise TypeError(f"{name} has to be a {kind.__name__}")
            answers[f"{call_name}:{name}"] = getattr(part, method)

    if host is not None:
        if not isinstance(host, Host):
            raise TypeError("host has to be a Host")
        answers.update({f"run:{name}": getattr(host, name) for name in ("pr", "checks", "merge")})

    def send(message):
        out.write(json.dumps(message, ensure_ascii=False) + "\n")
        out.flush()

    def watch():
        for line in sys.stdin:
            if json.loads(line).get("cancel"):
                os._exit(1)

    asked = json.loads(sys.stdin.readline())
    threading.Thread(target=watch, daemon=True).start()
    try:
        answer = answers.get(asked["method"])
        if answer is None:
            raise ValueError(f'this extension has no "{asked["method"]}"')
        call = Call(asked["params"], send)
        _trusted, _example = call.settings.get("url"), asked["params"].get("example")
        result = answer(call)
        if isinstance(result, Wait):
            send({"id": asked["id"], "wait": vars(result)})
        else:
            send({"id": asked["id"], "result": result or {}})
    except Exception as error:  # noqa: BLE001 - every failure has to reach the person
        message = str(error) or type(error).__name__
        send({"id": asked["id"], "error": {"message": message, "retry": isinstance(error, Retry)}})
    out.flush()
    os._exit(0)


class _Stay(urllib.request.HTTPRedirectHandler):
    """What is sent can hold a token, so it never goes on to another server."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if _origin(newurl) != _origin(req.full_url) or req.get_method() != "GET":
            there = urllib.parse.urlsplit(newurl).netloc
            raise ValueError(f"{req.host} sent the question on to {there}. Is the address right, and the token valid?")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def _origin(url):
    return urllib.parse.urlsplit(url)[:2]


def http(url, json=None, method=None, headers=None):
    """Asks a service and gives back the JSON of its answer. Bad answers become readable errors."""
    to = urllib.parse.urlsplit(url)
    method = method or ("GET" if json is None else "POST")
    here = to.hostname in ("localhost", "127.0.0.1", "::1")
    if "@" in to.netloc:
        raise ValueError("an address has no name and no password in it")
    chosen = _trusted and _origin(_trusted) == _origin(url)
    if to.scheme != "https" and not (to.scheme == "http" and (here or chosen)):
        raise ValueError(f"the address of {to.netloc} has to start with https://")
    if _example is not None:
        return _answered(method, to)
    about = {"accept": "application/json", **({} if json is None else {"content-type": "application/json"})}
    body = None if json is None else _written(json).encode()
    ask = urllib.request.Request(url, data=body, method=method, headers={**about, **(headers or {})})
    try:
        with urllib.request.build_opener(_Stay).open(ask, timeout=30) as answer:
            return _read(to, answer.status, answer.read().decode("utf-8", "replace"))
    except urllib.error.HTTPError as error:
        return _read(to, error.code, error.read().decode("utf-8", "replace"))
    except (urllib.error.URLError, TimeoutError) as error:
        raise Retry(f"{to.netloc} did not answer: {getattr(error, 'reason', error)}") from error


def _read(to, status, text):
    if not 200 <= status < 300:
        kind = Retry if status == 429 or status >= 500 else ValueError
        error = kind(f"{to.netloc} answered {status}: {text[:300]}")
        error.status = status
        raise error
    try:
        return json.loads(text)
    except ValueError:
        return text


def _answered(method, to):
    """`"GET /issues?state=open": [...]` answers every question with that path and at least these values."""
    asked = urllib.parse.parse_qsl(to.query, keep_blank_values=True)

    def fits(key):
        how, where = key.split(" ", 1)
        want = urllib.parse.urlsplit(where)
        values = urllib.parse.parse_qsl(want.query, keep_blank_values=True)
        return how == method and want.path == to.path and all(v in asked for v in values)

    answers = _example.get("http", {})
    found = sorted(filter(fits, answers), key=len)
    if not found:
        raise ValueError(f'the example has no answer for "{method} {to.path}{"?" if to.query else ""}{to.query}"')
    said = answers[found[-1]]
    if isinstance(said, dict) and isinstance(said.get("status"), int) and "body" in said:
        return _read(to, said["status"], json.dumps(said["body"]))
    return said


def command(name, args, cwd=None, input="", env=None):
    """Runs a program without a shell, so that a title cannot become a command, and gives back what it printed."""
    if _example is not None:
        line, answers = " ".join([name, *args]), _example.get("commands", {})
        known = sorted((c for c in answers if line.startswith(c)), key=len)
        if not known:
            raise ValueError(f'the example has no answer for "{line}"')
        return answers[known[-1]]
    around = {**os.environ, "GIT_TERMINAL_PROMPT": "0", **(env or {})}
    try:
        done = subprocess.run([name, *args], cwd=cwd, env=around, capture_output=True, text=True, input=input)
    except FileNotFoundError:
        raise ValueError(f"{name} is not installed") from None
    if done.returncode:
        text = done.stderr.strip() or f"{name} ended with code {done.returncode}"
        passing = re.search(r"timeout|timed out|connection|could not resolve|502|503", text, re.I)
        raise (Retry if passing else ValueError)(text)
    return done.stdout.strip()


def push(run):
    """Pushes what a run has made to its branch, for a host.

    The branch belongs to this run alone: a rerun may replace what an earlier attempt pushed, and nothing else. After a
    merge the server may have deleted it, and then it has to be still gone.
    """
    ref = f"refs/heads/{run['branch']}"

    def git(*args):
        return command("git", args, cwd=run["dir"])

    try:
        there = git("ls-remote", "--heads", "--", "origin", ref)
        lease = "--force-with-lease" if there else f"--force-with-lease={ref}:"
        git("-c", "core.hooksPath=/dev/null", "push", lease, "--quiet", "--", "origin", f"HEAD:{ref}")
    except ValueError as error:
        if re.search(r"could not read (Username|Password)|Authentication failed|Permission denied \(", str(error), re.I):
            hint = "Try `git push` in it from a terminal once"
            raise ValueError(f"git cannot sign in to the server of this repository. {hint}") from None
        raise


_HIDDEN = re.compile("[\x00-\x08\x0b-\x1f\x7f-\x9f\u200b-\u200f\u202a-\u202e\u2060-\u2069\ufeff]")


def ending(log, lines=40):
    """The end of a log, for a person and for the agent that has to put it right.

    The last lines, none of them endless, and without the signs that move the cursor of a terminal, colour it or hide
    something.
    """
    text = re.sub(r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)", "", log[-65536:])
    text = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", text)
    shown = [_HIDDEN.sub("", line.rstrip("\r").split("\r")[-1]) for line in text.split("\n")]
    shown = [f"{line[:400]}…" if len(line) > 400 else line for line in shown]
    return "\n".join("\n".join(shown).strip().split("\n")[-lines:])[-8000:]
