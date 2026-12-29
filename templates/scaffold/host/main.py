from urllib.parse import quote

from weir import Host, Wait, http, push, start


def ask(call, path, body=None):
    """Asks the service. Change the path and the header to what it expects."""
    headers = {"authorization": f"Bearer {call.secrets.get('API_TOKEN')}"}
    return http(f"{call.settings['url']}/api{path}", json=body, headers=headers)


class OurHost(Host):
    def pr(self, call):
        """Pushes the branch of the run and opens a pull request, or updates the one that is there."""
        run, title = call.run, call.config.get("title") or call.run["title"]
        if call.dry_run:
            return {"output": {"number": 0, "url": "", "would_open": {"title": title}}}
        push(run)
        about = {"title": title, "body": call.report, "from": run["branch"], "into": run["base"]}
        pr = ask(call, "/pulls", {**about, "draft": call.config["draft"]})
        return {"output": {"number": pr["number"], "url": pr["url"]}}

    def checks(self, call):
        """Goes on once every check has passed. What is raised goes back to the step that wrote the code."""
        if call.dry_run:
            return {"output": {"passed": 0}}
        checks = ask(call, f"/checks?branch={quote(call.run['branch'], safe='')}")
        if checks["state"] == "failed":
            raise ValueError("the checks failed")
        if checks["state"] != "passed":
            return Wait(30, "The checks are still running")
        return {"output": {"passed": checks["passed"]}}

    def merge(self, call):
        """Merges the commit that a person approved into the base branch, and no other."""
        run, sha = call.run, call.run.get("approved") or call.run.get("sha")
        if call.dry_run:
            return {"output": {"merged": False, "url": "", "would_merge": sha}}
        about = {"from": run["branch"], "into": run.get("base"), "sha": sha}
        pr = ask(call, "/merge", {**about, "method": call.config["method"]})
        return {"output": {"merged": True, "url": pr["url"]}}


start(host=OurHost())
