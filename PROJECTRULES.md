# Project Rules

These rules apply to all contributors.

- Use UK/British English except where it would break code, such as `color` in CSS.
- Use two spaces for all indentation, overriding language-specific defaults without exception.
- Update the README alongside feature additions and removals.
- Do not use emoji in code or commits, except in code that renders them directly in the user interface.
- Never bypass or weaken linter rules; fix the documentation or code instead.
- Use pre-commit to check changed files before committing.
- Use Conventional Commit subjects for non-merge commits: `type(scope): description`, with an optional scope. Use
  `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore` or `revert` as the type.
- Use the same Conventional Commit format for pull request titles before merging. For GitHub merge commits, retain the
  standard `Merge pull request #...` subject and include the pull request title in the message body.
- Read relevant [architecture decision records](docs/adr/README.md) before making architectural changes. Record new or
  changed significant architectural decisions in `docs/adr/` alongside the change, including their context, alternatives,
  reasoning and consequences. Preserve prior records and identify any decisions they supersede.
- Configure rustfmt to use two-space indentation. Run `cargo fmt --check`, relevant tests and `cargo clippy` when the
  project supports them; report any checks that were not run.
- Prefer the Rust standard library and small, straightforward native Rust implementations over adding dependencies.
  Add a crate only when it provides a clear benefit that justifies its maintenance and security costs; prefer maintained
  crates and explain the need for each new dependency. Commit `Cargo.lock` for the application.
- Propagate errors with useful context instead of using `unwrap()` or `expect()` in production code. These are allowed in
  tests.
- Avoid `unsafe` Rust. When it is necessary, explain the safety invariants and require review of the unsafe code.
- Isolate platform-specific code and test supported platforms in CI. Do not assume Linux paths or case sensitivity on
  every platform.
- Validate archive paths before extraction, including path traversal and links. Do not overwrite unrelated files, and
  preserve existing mods if an installation fails.
- Use fixtures and temporary directories in tests; do not require a real game installation or live network services.
