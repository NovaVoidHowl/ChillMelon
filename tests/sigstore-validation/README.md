# Sigstore verifier validation

This isolated experiment tests `sigstore-verify` 0.18.0 on Linux and Windows;
it is not ChillMelon's updater or a complete release verification policy.

The offline fixture `fixtures/cli-attestation.json` is public attestation data
obtained from the [GitHub CLI repository's attestation API](https://docs.github.com/en/rest/repos/attestations).
It attests the GitHub CLI v2.50.0 `gh_2.50.0_windows_arm64.zip` release asset.
The tests pin its SHA-256 digest, GitHub OIDC issuer, workflow identity,
repository ID and SLSA v1 predicate. They verify the Sigstore public-good trust
root, certificate, SCT and transparency evidence, and reject modified evidence
and incorrect identities. The fixture does not include the release asset itself.

From this directory, run the ordinary offline tests and checks with:

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

Dependencies must already be available locally for a fully offline run.
Two additional ignored tests require network access and can be run separately:

```sh
cargo test --locked --test tuf -- --ignored --nocapture
cargo test --locked --test verification -- --ignored --nocapture
```

The first fetches current TUF metadata into an isolated temporary cache, checks
offline reuse and rejects expired metadata. The second downloads the original
release asset into memory, verifies its actual bytes and rejects modified bytes.
Network availability, upstream asset availability, and current TUF metadata
can affect these live checks.

The GitHub Actions workflow runs both offline checks and separately labelled
live checks on hosted Linux and Windows runners when the validation branch is
pushed. Passing them does not by itself approve production self-updates.
