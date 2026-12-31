# Proposed backup manifest fixtures

Run from the repository root with Python 3 and its standard library.

```sh
python3 -B -m unittest discover -s tests -p test_backup_manifest.py
```

The [cases](test_backup_manifest.py) exercise the [proposal](../docs/backup-format.md).
Accept the synthetic Linux plan because its three steps match the inventory and only prior files have payloads.
Assume the parent directory already exists. The payload names use entry indices, so the gap is intentional.

| Index | Before | Action | Member | Raw bytes (hex) |
| --- | --- | --- | --- | --- |
| 0 | Absent | Create | None | None |
| 1 | Empty file | Remove | `payloads/00000001` | Zero bytes |
| 2 | Populated file | Remove | `payloads/00000002` | `61 62 63` |

The expected states use fixed SHA-256 vectors. Each negative case names its rejection reason.
Apply each edit to the original bytes in isolation. Check decoded key pairs before building maps.
Otherwise even an escaped duplicate can silently replace a value. Member names stay in memory.

Keep explicit absence and indexed names to avoid confusing creation with replacement.
Owners still need to confirm UTF-8 JSON, SHA-256, size and depth bounds, Linux modes, Windows
read-only flags and whether timestamps matter. A digest cannot prove ownership.

These tests classify only the listed examples. They do not implement a codec or test round trips,
complete schema and transition rules, bounded reads, protected intent, swapped sets, filesystem aliases,
links, Windows access controls, publication, recovery or durability. No game changes are authorised.
