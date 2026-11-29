# 0014: Local service API

- Status: Accepted
- Date: 2026-11-29

## Context

[ADR 0011](0011-application-architecture.md) calls for an independently started headless service, initially available
only on the local machine. Automation clients need a practical interface, but the service can modify game files and
must preserve the same approval, backup and recovery safeguards as the GUI and CLI.

## Decision

Provide a local HTTP API using JSON. Bind only to loopback addresses; do not expose the service on network interfaces
or provide an option to enable remote access initially. Remote access requires a separate design and security review.

Require a randomly generated per-user bearer token for every API request. Store and distribute it only through a local
file restricted to the service user, using appropriate operating-system permissions or access controls. If secure
storage or access control cannot be established, fail closed. Never place tokens in URLs or logs. Provide a documented
way for authorised automation clients to obtain the token without requiring the GUI.

Loopback and the token do not protect against a malicious process running as the same user. Protect against browser
and cross-origin requests as well: validate request origins and hosts appropriately, do not enable permissive CORS,
and do not treat an unauthenticated request as safe because it comes from localhost. Define and test the exact host,
origin and transport validation rules before implementation.

Use a two-step workflow for changes: a client requests a plan, inspects the proposed changes, then explicitly approves
and applies that specific plan. Bind approval to the plan's contents and target installation. Revalidate relevant state
before applying; if the plan is stale or no longer safe, reject it and require a new plan and approval.

Use the shared core for discovery, state, operations and recovery. Coordinate across GUI, CLI and service processes so
conflicting operations on an installation cannot run concurrently. Follow the backup, rollback and recovery rules in
[ADR 0009](0009-backup-and-recovery.md). Return clear errors and operation outcomes; do not report an accepted request
as a completed operation.

## Alternatives considered

- Local sockets and named pipes: can use operating-system access controls, but require platform-specific clients.
- Unauthenticated loopback HTTP: convenient, but does not sufficiently restrict access to file-changing operations.
- A service available only while the GUI runs: simpler lifecycle, but does not support independent headless automation.

## Consequences

- [ADR 0015](0015-local-service-api-contract.md) further defines versioning, plan lifetime, progress reporting, token
  lifecycle and port configuration. Define the remaining endpoint and security details before implementation. Avoid
  adding dependencies unless justified.
- Test authentication, token file permissions, origin and host validation, stale plans, concurrent clients, failed
  operations and recovery on Linux and Windows.
- Document that local clients authorised with the token can operate with the service user's permissions. Do not claim
  protection against other processes running as that same user.
