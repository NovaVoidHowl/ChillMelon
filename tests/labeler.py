"""Run with Python 3 and PyYAML from the repository root."""

import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from unittest.mock import patch

import yaml


step = yaml.safe_load(Path(".github/workflows/labeler.yml").read_text())["jobs"]["label"]["steps"][0]
base = {"id": 1, "full_name": "owner/project"}
fork = {"id": 2, "full_name": "other/project"}
head = {"repo": fork, "ref": "topic", "sha": "a" * 40}
pr = {"number": 7, "state": "open", "base": {"repo": base}, "head": head}
run = {
  "event": "pull_request", "conclusion": "success", "repository": base,
  "path": ".github/workflows/label-signal.yml", "pull_requests": [],
  "head_repository": fork, "head_branch": head["ref"], "head_sha": head["sha"],
}


def check(source, pulls, expected=""):
  with TemporaryDirectory() as folder:
    event = Path(folder) / "event"
    output = Path(folder) / "output"
    event.write_text(json.dumps({"workflow_run": source, "repository": base}))
    output.touch()
    env = {"GITHUB_EVENT_PATH": str(event), "GITHUB_OUTPUT": str(output),
           "GITHUB_REPOSITORY": base["full_name"]}
    with patch.dict(os.environ, env), patch.object(subprocess, "check_output", return_value=json.dumps(pulls)):
      exec(step["run"], {})
    assert output.read_text() == expected, (source, pulls)


check(run, [[], [pr]], "number=7\n")
check(dict(run, head_repository=base, pull_requests=[{"number": 7}]),
      [[dict(pr, head=dict(head, repo=base))]], "number=7\n")
check(run, [[pr], [dict(pr, number=8)]])
check(run, [[dict(pr, state="closed")]])
check(run, [[dict(pr, base={"repo": fork})]])
for change in ({"sha": "b" * 40}, {"repo": base}, {"ref": "other"}, {"repo": None}):
  check(run, [[dict(pr, head=dict(head, **change))]])
for change in ({"event": "push"}, {"path": ".github/workflows/other.yml"},
               {"conclusion": "failure"}, {"repository": fork}, {"head_repository": None},
               {"pull_requests": [{"number": 8}]}, {"pull_requests": [{"number": 7}, {"number": 8}]}):
  check(dict(run, **change), [[pr]])
