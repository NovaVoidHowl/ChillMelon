"""Synthetic cases for the proposed manifest. No game or payload I/O."""

import hashlib
import json
import re
import unittest
import uuid

EMPTY = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
ABC = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
A = "payloads/00000001"
B = "payloads/00000002"
MEMBERS = {A: b"", B: b"abc"}


class ManifestTests(unittest.TestCase):
  def test_accept_prior_inventory(self):
    # Creation has no payload. Both removals need one, even for zero bytes.
    self.assertEqual(check(RAW, MEMBERS), "accept")
    doc = json.loads(RAW)
    self.assertEqual(doc["format"], "chillmelon-game-backup")
    self.assertEqual(doc["profile"], "linux-v1")
    ids = [value for key, value in doc.items() if key.endswith("_id") or key == "config_revision"]
    self.assertEqual(len(set(ids)), 7)
    for value in ids:
      self.assertEqual(str(uuid.UUID(value)), value)
    absent = {"kind": "absent"}
    empty = {"kind": "file", "size": 0, "sha256": EMPTY, "attributes": {"mode": 420}}
    full = dict(empty, size=3, sha256=ABC)
    self.assertEqual(doc["entries"], [
      {"path": "Mods/new", "before": absent, "after": full},
      {"path": "Mods/empty", "before": empty, "after": absent},
      {"path": "Mods/old", "before": full, "after": absent},
    ])
    self.assertEqual(doc["steps"], [
      {"entry": 0, "action": "create", "result": full},
      {"entry": 1, "action": "remove", "result": absent},
      {"entry": 2, "action": "remove", "result": absent},
    ])

  def test_reject_raw_edits(self):
    for old, new, reason in [
      (b'"version":1', b'"version":2', "unsupported version"),
      (b'"version":1', b'"version":true', "unsupported version"),
      (b'"version":1', b'"version":1,"version":1', "duplicate key"),
      (b'"mode":420', br'"mode":420,"m\u006fde":420', "duplicate key"),
      (b'"size":0', b'"size":-1', "invalid size"),
      (b'"size":0', b'"size":1.0', "invalid size"),
      (b'"size":0', b'"size":18446744073709551616', "invalid size"),
      (b'"size":0', b'"size":1', "wrong length"),
      (EMPTY.encode(), ABC.encode(), "wrong digest"),
      (b'Mods/new', b'\xff', "invalid UTF-8"),
      (b'Mods/new', br'\ud800', "invalid Unicode"),
      (b'"kind":"absent"', b'"kind":"absent","size":0', "invalid absence"),
      (b'"version":1', b'"version":1,"extra":0', "unknown field"),
    ]:
      with self.subTest(edit=new):
        self.assertIn(old, RAW)
        self.assertEqual(check(RAW.replace(old, new, 1), MEMBERS), reason)
    for raw in [RAW[:-1], RAW + b"{}", b"\xef\xbb\xbf" + RAW]:
      self.assertEqual(check(raw, MEMBERS), "invalid JSON")

  def test_reject_unsafe_paths(self):
    for path in [
      "", "/root", "../escape", "a/../b", "./x", "a//b", "x/", "a\\b",
      "C:/x", "C:x", "//host/share", "\\\\host\\share", "a:stream",
      "CON.txt", "aux", "Lpt1", "x.", "x ", "a\0b", "a\nb",
    ]:
      with self.subTest(path=path):
        raw = RAW.replace(b'"Mods/new"', json.dumps(path).encode())
        self.assertEqual(check(raw, MEMBERS), "unsafe path")

  def test_reject_payload_changes(self):
    for members, reason in [
      ({B: b"abc"}, "missing member"),
      ({A: b""}, "missing member"),
      ({**MEMBERS, "payloads/00000000": b""}, "extra member"),
      ({**MEMBERS, "payloads/00000003": b"x"}, "extra member"),
      ({A: b"abc", B: b""}, "wrong length"),
      ({A: b"", B: b"ab"}, "wrong length"),
      ({A: b"", B: b"abcd"}, "wrong length"),
      ({A: b"", B: b"abd"}, "wrong digest"),
    ]:
      with self.subTest(members=members):
        self.assertEqual(check(RAW, members), reason)


RAW = b'''{
  "format":"chillmelon-game-backup",
  "version":1,
  "profile":"linux-v1",
  "installation_id":"00000000-0000-4000-8000-000000000001",
  "operation_id":"00000000-0000-4000-8000-000000000002",
  "backup_id":"00000000-0000-4000-8000-000000000003",
  "plan_id":"00000000-0000-4000-8000-000000000004",
  "game_root_id":"00000000-0000-4000-8000-000000000005",
  "destination_id":"00000000-0000-4000-8000-000000000006",
  "config_revision":"00000000-0000-4000-8000-000000000007",
  "entries":[
    {"path":"Mods/new","before":{"kind":"absent"},"after":{"kind":"file","size":3,"sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","attributes":{"mode":420}}},
    {"path":"Mods/empty","before":{"kind":"file","size":0,"sha256":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855","attributes":{"mode":420}},"after":{"kind":"absent"}},
    {"path":"Mods/old","before":{"kind":"file","size":3,"sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","attributes":{"mode":420}},"after":{"kind":"absent"}}
  ],
  "steps":[
    {"entry":0,"action":"create","result":{"kind":"file","size":3,"sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","attributes":{"mode":420}}},
    {"entry":1,"action":"remove","result":{"kind":"absent"}},
    {"entry":2,"action":"remove","result":{"kind":"absent"}}
  ]
}'''


def unique_object(pairs):
  # The decoder supplies every decoded key, including escaped spellings.
  keys = [key for key, _ in pairs]
  if len(set(keys)) != len(keys):
    raise ValueError("duplicate key")
  return dict(pairs)


def check(raw, members):
  # shortcut: only classify these small vectors until a real codec exists.
  try:
    doc = json.loads(raw.decode("utf-8"), object_pairs_hook=unique_object)
  except UnicodeDecodeError:
    return "invalid UTF-8"
  except json.JSONDecodeError:
    return "invalid JSON"
  except ValueError as error:
    return str(error)

  if type(doc["version"]) is not int or doc["version"] != 1:
    return "unsupported version"
  fields = {"format", "version", "profile", "entries", "steps", "installation_id",
            "operation_id", "backup_id", "plan_id", "game_root_id", "destination_id",
            "config_revision"}
  if doc.keys() != fields:
    return "unknown field"

  expected = {}
  for index, entry in enumerate(doc["entries"]):
    path = entry["path"]
    try:
      path.encode("utf-8")
    except UnicodeEncodeError:
      return "invalid Unicode"
    if re.search(r"[\\:\x00-\x1f\x7f]", path):
      return "unsafe path"
    for part in path.split("/"):
      if not part or part.endswith((".", " ")):
        return "unsafe path"
      if re.fullmatch(r"CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9]", part.split(".")[0].upper()):
        return "unsafe path"

    prior = entry["before"]
    if prior["kind"] == "absent":
      if len(prior) != 1:
        return "invalid absence"
      continue
    if type(prior["size"]) is not int or not 0 <= prior["size"] < 2**64:
      return "invalid size"
    expected[f"payloads/{index:08d}"] = prior

  if expected.keys() - members.keys():
    return "missing member"
  if members.keys() - expected.keys():
    return "extra member"
  for name, prior in expected.items():
    data = members[name]
    if len(data) != prior["size"]:
      return "wrong length"
    if hashlib.sha256(data).hexdigest() != prior["sha256"]:
      return "wrong digest"
  return "accept"
