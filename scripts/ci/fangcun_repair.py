"""Replay reviewed, exact file transitions on isolated branches. No generated code."""

import collections
import hashlib
import json
import os
import re
import sys
import urllib.error
import urllib.request
from urllib.parse import quote, urlsplit

REPO = "FangcunDraw/fangcun-draw"
ROOT = "https://github.com/" + REPO
API = "https://api.github.com/repos/" + REPO + "/"
MAIN = "refs/heads/main"
BUILD = ".github/workflows/build.yml"
MERGED = ".github/workflows/merged-work.yml"
SHA = re.compile("[0-9a-f]{40}")
Rule = collections.namedtuple("Rule", "test path before after main_blobs source")
# Only accept byte-identical inputs. The ticket fixture changed again in
# #572. The independent newline regression added in #598 must stay intact.
RULES = {
    "ticket": Rule(
        "ui::fc_backup::tests::every_ticket_is_one_line_after_the_headings",
        "apps/tracedraw/src/ui/fc_backup.rs",
        "2610a60581c0472369dd3ffa33fc7ad239d8007d",
        "c49a078e4c5b565e2490e4c206e78e20d9faa19e",
        {"c49a078e4c5b565e2490e4c206e78e20d9faa19e",
         "567d64deb51e19e6af855b5f6ca45441b74887d3"}, 598),
    "icons": Rule(
        "ui::icons::tests::coloured_icons_follow_the_toolbox_groups_and_can_be_off",
        "apps/tracedraw/src/ui/icons.rs",
        "a10a3dd06b147beb67028a7c34dbab58a21bc4c7",
        "d680e67cb7493d7afb4cc43417967e79ce54a4b7",
        {"d680e67cb7493d7afb4cc43417967e79ce54a4b7"}, 612),
}


def check(ok, reason):
    if not ok:
        raise ValueError(reason)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def api(path, data=None, *, optional=False, log=False):
    # Never forward credentials to signed log download URLs.
    req = urllib.request.Request((API + path).rstrip("/"), headers={
        "Authorization": "Bearer " + os.environ["GH_TOKEN"],
        "Content-Type": "application/json",
        "Accept": "application/vnd.github+json",
    }, data=None if data is None else json.dumps(data).encode())
    try:
        response = urllib.request.build_opener(NoRedirect).open(req, timeout=25)
    except urllib.error.HTTPError as err:
        if optional and err.code in (404, 410):
            return None
        if not log or err.code != 302:
            raise
        url = err.headers["Location"]
        check(urlsplit(url).scheme == "https", "Insecure log URL")
        response = urllib.request.urlopen(url, timeout=25)
    with response:
        if not log:
            return json.load(response)
        limit = 12 * 1024 * 1024
        body = response.read(limit + 1)
        if len(body) > limit:
            return None
        return re.sub(r"\x1b\[[0-9;]*m", "", body.decode(errors="replace"))


def summary(text):
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as f:
        print(text, file=f)


def output(key, value):
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as f:
        print(f"{key}={value}", file=f)


def eligible(p):
    head = p["head"]
    return (p["state"] == "open" and not p["draft"] and p["base"]["ref"] == "main"
            and p["base"]["repo"]["full_name"] == REPO
            and (head["repo"] or {}).get("full_name") == REPO
            and p["author_association"] in ("OWNER", "MEMBER", "COLLABORATOR")
            and SHA.fullmatch(head["sha"]) and head["ref"] != "main"
            and not head["ref"].startswith(("repair/", "dependabot/", "renovate/"))
            and re.fullmatch(r"[a-zA-Z0-9_./-]{1,155}", head["ref"]) is not None)


def matches(run, p):
    # One head can be sent to several bases. Never use a title to disambiguate.
    links = run["pull_requests"]
    return (run["event"] == "pull_request" and run["head_sha"] == p["head"]["sha"]
            and run["head_branch"] == p["head"]["ref"] and len(links) == 1
            and links[0]["id"] == p["id"] and links[0]["number"] == p["number"]
            and links[0]["base"]["ref"] == p["base"]["ref"])


def latest(p, runs):
    found = {}
    for run in sorted(runs, key=lambda x: x["id"], reverse=True):
        path = run["path"]
        if path not in (BUILD, MERGED) or run["head_sha"] != p["head"]["sha"]:
            continue
        # Ambiguous, newer runs must also block fallback to an older red run.
        if not run["pull_requests"] or any(i["id"] == p["id"] for i in run["pull_requests"]):
            found.setdefault(path, run if matches(run, p) else None)
    return found


def runs_for(p):
    return api("actions/runs?event=pull_request&per_page=100&head_sha="
               + p["head"]["sha"])["workflow_runs"]


def red(run):
    return bool(run and run["status"] == "completed" and run["conclusion"] == "failure")


def evidence(text):
    tests = set(re.findall(r"\btest ([a-zA-Z0-9_:]+) \.\.\. FAILED[ \t]*\r?$", text, re.M))
    hits = {k for k, r in RULES.items() if r.test in tests
            and ("panicked at " + r.path + ":") in text}
    labels = set(hits)
    for name in tests - {r.test for r in RULES.values()}:
        labels.add("test-" + hashlib.sha256(name.encode()).hexdigest()[:12])
    labels.update(re.findall(r"\berror\[(E[0-9]{4})\]", text))
    if "Every translation carries the keys" in text:
        labels.add("translations")
    return hits, labels


def inspect_run(run):
    jobs = api(f"actions/runs/{run['id']}/attempts/{run['run_attempt']}/jobs?per_page=100")
    hits, labels = set(), set()
    for job in jobs["jobs"]:
        if job["conclusion"] != "failure":
            continue
        if not re.fullmatch(r"test|app-test|app-test-shard \([0-9]+\)", job["name"]):
            labels.add("other-job")
            continue
        text = api(f"actions/jobs/{job['id']}/logs", log=True, optional=True)
        if not text:
            labels.add("log-unavailable")
            continue
        keys, classes = evidence(text)
        hits.update(keys)
        labels.update(classes)
    return hits, labels or {"unclassified"}


def blobs(commit):
    # Require regular files at their exact paths. Never resolve a symlink.
    check(SHA.fullmatch(commit), "Invalid commit")
    tree = api("git/commits/" + commit)["tree"]["sha"]
    response = api("git/trees/" + tree + "?recursive=1")
    check(not response["truncated"], "Incomplete Git tree")
    return {x["path"]: x["sha"] for x in response["tree"]
            if x["type"] == "blob" and x["mode"] == "100644"}


def applicable(hits, old, main):
    return sorted(k for k in hits if old.get(RULES[k].path) == RULES[k].before
                  and main.get(RULES[k].path) in RULES[k].main_blobs)


def branch(p):
    return f"repair/pr-{p['number']}-" + p["head"]["sha"]


def link(p):
    base = quote(p["head"]["ref"], safe="/")
    return f"[Review against #{p['number']}]({ROOT}/compare/{base}...{branch(p)}?expand=1)"


def covered(p, pulls):
    return any(q["base"]["ref"] == p["head"]["ref"] for q in pulls)


def scan():
    pulls = api("pulls?state=open&per_page=100")
    summary("## Known failure groups\n\nOnly exact matches on trusted in-repo heads can be repaired.")
    if len(pulls) == 100:
        summary("Open pull request page full. Review manually before enabling writes.")
        return
    recent = []
    for page in range(1, 4):
        batch = api(f"actions/runs?event=pull_request&per_page=100&page={page}")["workflow_runs"]
        recent.extend(batch)
        if len(batch) < 100:
            break
    groups = collections.defaultdict(list)
    candidates = []
    main = blobs(os.environ["GITHUB_SHA"])
    for p in sorted(pulls, key=lambda item: item["number"]):
        if p["draft"] or not SHA.fullmatch(p["head"]["sha"]):
            continue
        n = p["number"]
        checks = latest(p, recent)
        if len(checks) < 2:
            checks = latest(p, runs_for(p))
        if red(checks.get(MERGED)):
            groups["merged-work"].append(f"[#{n}]({ROOT}/actions/runs/{checks[MERGED]['id']})")
        run = checks.get(BUILD)
        if not red(run):
            continue
        hits, labels = inspect_run(run)
        item = f"[#{n}]({ROOT}/actions/runs/{run['id']})"
        for label in labels:
            groups[label].append(item)
        if not hits or not eligible(p) or covered(p, pulls):
            continue
        if api("git/ref/heads/" + branch(p), optional=True):
            summary("\nExisting branch, no new build. " + link(p))
            continue
        keys = applicable(hits, blobs(p["head"]["sha"]), main)
        if keys:
            candidates.append((n, run["id"], run["run_attempt"], p["head"]["sha"], keys))
            summary(f"\nCandidate {item} with " + ", ".join(keys))
    for label, items in sorted(groups.items()):
        summary(f"\n- {label} ({len(items)}) " + ", ".join(items))
    summary(f"\nEligible {len(candidates)}. At most one new branch per run. No automated merge.")
    if candidates:
        n, rid, attempt, sha, keys = candidates[0]
        output("candidate", f"{n}:{rid}:{attempt}:{sha}:" + ",".join(keys))


def publish(candidate):
    check(os.environ["GITHUB_REF"] == MAIN and os.environ["GITHUB_EVENT_NAME"]
          in {"push", "schedule", "workflow_dispatch"}, "Writes require main")
    number, run_id, attempt, sha, rules = candidate.split(":")
    n = int(number)
    check(SHA.fullmatch(sha) and n > 0, "Invalid input")
    main = os.environ["GITHUB_SHA"]
    p = api(f"pulls/{n}")
    check(eligible(p) and p["head"]["sha"] == sha and p["base"]["sha"] == main,
          "PR or main moved")
    name = branch(p)
    if api("git/ref/heads/" + name, optional=True):
        summary("Already handled. " + link(p))
        return
    run = latest(p, runs_for(p)).get(BUILD)
    check(red(run) and run["id"] == int(run_id) and run["run_attempt"] == int(attempt),
          "Run changed")
    hits, _ = inspect_run(run)
    keys = applicable(hits, blobs(sha), blobs(main))
    check(keys and keys == rules.split(","), "No exact match")
    edits = [{"path": RULES[k].path, "mode": "100644", "type": "blob",
              "sha": RULES[k].after} for k in keys]
    tree = api("git/trees", {"base_tree": api("git/commits/" + sha)["tree"]["sha"],
                             "tree": edits})
    sources = ", ".join("#" + str(RULES[k].source) for k in keys)
    message = (f"Replay reviewed fixes {sources} for #{n}\n\n"
               f"Failed build {ROOT}/actions/runs/{run_id}\n\n"
               "Signed-off-by: github-actions[bot] <41898282+github-actions[bot]@users.noreply.github.com>")
    commit = api("git/commits", {"message": message, "tree": tree["sha"], "parents": [sha]})
    child = commit["sha"]
    check(SHA.fullmatch(child) and [x["sha"] for x in commit["parents"]] == [sha],
          "Unexpected commit parent")
    changes = api(f"compare/{sha}...{child}")["files"]
    check(len(changes) == len(keys) and all(f["status"] == "modified" for f in changes)
          and {f["filename"]: f["sha"] for f in changes} == {x["path"]: x["sha"] for x in edits},
          "Changed files differ from reviewed repair")
    now = api(f"pulls/{n}")
    check(eligible(now) and now["head"]["ref"] == p["head"]["ref"]
          and now["head"]["sha"] == sha and now["base"]["sha"] == main
          and not api("pulls?state=open&base=" + quote(p["head"]["ref"], safe="")),
          "Target moved or a fix already exists")
    current = latest(now, runs_for(now)).get(BUILD)
    check(red(current) and current["id"] == run["id"] and current["run_attempt"] == run["run_attempt"],
          "Failure superseded")
    ref = "refs/heads/" + name
    # Create only. Never update a reference, even an existing repair branch.
    receipt = api("git/refs", {"ref": ref, "sha": child})
    check(receipt["ref"] == ref and receipt["object"]["sha"] == child, "Unexpected ref")
    output("commit", child)
    output("rules", ",".join(keys))
    summary(f"## Isolated repair for #{n}\n\n[{child[:10]}]({ROOT}/commit/{child})"
            f" reuses {sources}. Check the separate verification job before opening a PR.\n\n"
            + link(p))


def self_test():
    ticket, icons = RULES.values()
    fixture = "\n".join(f"test {r.test} ... FAILED\nthread 'test' panicked at {r.path}:332:9:"
                        for r in (ticket, icons))
    hits, _ = evidence(fixture)
    before = {r.path: r.before for r in RULES.values()}
    after = {r.path: r.after for r in RULES.values()}
    check(applicable(hits, before, after) == ["icons", "ticket"], "Combined case")
    check(not evidence(fixture.replace("FAILED", "ok"))[0], "Passing test")
    check(not evidence(fixture.replace("panicked at", "warning at"))[0], "No panic site")
    check(not applicable(hits, after, after), "Already applied")
    check(not applicable(hits, before, before), "Main reverted")
    check(applicable(hits, {icons.path: "changed", ticket.path: ticket.before}, after)
          == ["ticket"], "Preserve edits")
    p = dict(id=10, number=3, state="open", author_association="MEMBER", draft=False,
             base={"ref": "main", "repo": {"full_name": REPO}},
             head={"ref": "feature/sample", "sha": "a" * 40, "repo": {"full_name": REPO}})
    run = dict(id=1, status="completed", conclusion="failure", path=BUILD,
               event="pull_request", head_sha="a" * 40, head_branch="feature/sample",
               pull_requests=[p])
    check(eligible(p) and red(latest(p, [run])[BUILD]), "Expected failure")
    for invalid in (dict(p, draft=True), dict(p, author_association="NONE"),
                    dict(p, head=dict(p["head"], repo={"full_name": "elsewhere/repo"})),
                    dict(p, head=dict(p["head"], ref="repair/pr-7"))):
        check(not eligible(invalid), "Untrusted candidate")
    check(covered(p, [dict(p, base=dict(ref="feature/sample"))]), "Pending repair")
    for change in (dict(conclusion="cancelled"), dict(conclusion="success"),
                   dict(status="queued"), dict(pull_requests=[]), dict(pull_requests=[p, p])):
        check(not red(latest(p, [run, dict(run, id=2, **change)])[BUILD]), "Stale result")
    check(not latest(p, [dict(run, head_sha="b" * 40)]), "Outdated head")
    check(not matches(dict(run, pull_requests=[dict(p, number=4)]), p), "Shared SHA")
    print("Known repair policy checks passed")


if __name__ == "__main__":
    check(os.environ["GITHUB_REPOSITORY"] == REPO, "Unexpected repository")
    self_test()
    meta = api("")
    check(meta["id"] == 1508047160 and meta["visibility"] == "public" and meta["full_name"] == REPO,
          "Only the original public repository is supported")
    if sys.argv[1:] == ["scan"]:
        scan()
    elif sys.argv[1:] == ["publish"]:
        publish(os.environ["CANDIDATE"])
    else:
        raise SystemExit("Expected scan or publish")
