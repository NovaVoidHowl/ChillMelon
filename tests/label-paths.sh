#!/usr/bin/env bash
# Run from the repo root with a local actions/labeler clone.
set -euo pipefail
pin=$(sed -n 's/.*uses: actions\/labeler@\([0-9a-f]\{40\}\).*/\1/p' .github/workflows/labeler.yml)
test "${#pin}" = 40

# Replace only the entry point, keeping the bundled YAML parser and matcher.
bundle=$(git -C "${1:?pass the actions/labeler clone path}" show "$pin:dist/index.js")
[[ "$bundle" == *$'\nrun();' ]]
{
  printf '%s\n' "${bundle%run();}"
  cat <<'JS'
import assert from 'node:assert/strict'
const {labelConfigs} = await getLabelConfigs(null, '.github/labeler.yml')
const cases = [
  [['README.md'], ['documentation']],
  [['docs/index.md'], ['documentation']],
  [['docs/a/b/image.png'], ['documentation']],
  [['docs/adr/001.md'], ['ADR']],
  [['docs/adr/a/b.md', 'other.txt'], ['ADR']],
  [['docs/adr/001.md', 'docs/a/b.md'], ['ADR', 'documentation']],
  [['docs/adr-more/file.md'], ['documentation']],
  [['other.txt'], []],
  [['crates/chillmelon-core/src/lib.rs'], ['ChillMelon-Core']],
  [['crates/chillmelon-cli/src/main.rs'], ['ChillMelon-CLI']],
  [['crates/chillmelon-gui/Cargo.toml'], ['ChillMelon-GUI']],
  [['crates/chillmelon-cli/a', 'crates/chillmelon-gui/b'], ['ChillMelon-CLI', 'ChillMelon-GUI']]
]
for (const [files, expected] of cases) {
  const actual = [...labelConfigs]
    .filter(([, rules]) => checkMatchConfigs(files, rules, true))
    .map(([label]) => label).sort()
  console.log(files.join(', '), '=>', actual.join(', '))
  assert.deepEqual(actual, expected)
}
JS
} | node --input-type=module
