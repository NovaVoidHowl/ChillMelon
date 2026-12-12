# 0016: Local service API details

- Status: Accepted
- Date: 2026-11-29

## Context

[ADR 0014](0014-local-service-api.md) establishes the local service's security and approval requirements.
[ADR 0015](0015-local-service-api-contract.md) establishes versioning, plan and operation lifetimes, polling and
retry-safe application. Automation clients need a more concrete initial interface without bypassing those safeguards.

## Decision

### Resources and plans

Provide the following initial JSON API endpoints:

| Method | Path | Purpose |
| --- | --- | --- |
| GET | `/v1/installations` | List discovered game installations. |
| GET | `/v1/installations/{id}/mods` | List installed mods and their known state. |
| GET | `/v1/catalogue` | Read catalogue entries and their freshness. |
| GET | `/v1/installations/{id}/backups` | List available backups for an installation. |
| GET | `/v1/installations/{id}/recovery` | Inspect recovery state for an installation. |
| POST | `/v1/plans` | Create a plan for a specified action and installation. |
| GET | `/v1/plans/{id}` | Inspect a plan. |
| POST | `/v1/plans/{id}/apply` | Approve and apply a plan. |
| GET | `/v1/operations` | List retained operations. |
| GET | `/v1/operations/{id}` | Inspect an operation and its outcome. |

Use one planning endpoint with an explicit action type and action-specific parameters. Cover the existing install,
update, removal, move-aside, restoration, backup-restore and Proton workflows, subject to their respective ADRs and
any unresolved policies. Design interrupted-operation recovery separately; its existence must not permit bypassing
the recovery requirements in [ADR 0009](0009-backup-and-recovery.md).

Plans are immutable once created. Each plan exposes its ID, target installation ID, action, creation and expiry times,
proposed changes and warnings. Include sufficient information for a client to review the affected items and paths,
dependencies and other relevant risks. Apply requests must contain `{"approve": true}`; the plan ID identifies the
specific immutable contents and target being approved. Revalidate before application as required by ADR 0015.

Operations expose their ID, plan ID, state, progress, and, when finished, result and rollback details. Use the states
`queued`, `running`, `succeeded`, `failed` and `recovery_required`. A failed rollback or an interrupted operation
requiring recovery must not be reported as success. Unknown operation states must not be interpreted as success.

### HTTP responses and compatibility

Return `202 Accepted` with the operation ID and a `Location` header identifying the operation when an apply request
is accepted. A repeat returns the same operation: `202` while it is active and `200` once it is no longer active.
Apply remains single-use across concurrent requests, restarts and result cleanup as specified by ADR 0015.
Execution failures after acceptance appear in the operation result.

Use HTTP Problem Details, `application/problem+json`, for request errors, with a stable ChillMelon `code` extension
that clients can inspect without parsing human-readable text. Use these status codes:

- `400` for malformed requests.
- `401` for missing or invalid credentials.
- `403` for a rejected host or origin.
- `404` for an unknown resource ID.
- `409` for a stale plan or conflicting operation.
- `410` for a known expired plan.

Return contextual errors without exposing tokens or unnecessary sensitive details. A removed resource may be
unknown rather than distinguishable as expired. Other errors and status codes must also be documented.

Within `/v1`, allow compatible additions such as new optional response fields and endpoints; clients must ignore
unknown response fields. Do not remove existing fields, change their meaning or add required request fields within
the same major version. Document enum evolution and require clients to handle unrecognised values safely.

### Loopback and token rotation

Initially bind only to `127.0.0.1`. Clients use `http://127.0.0.1:<port>` with the configured listening port. Require
the HTTP Host authority to identify `127.0.0.1` and that port; do not accept `localhost`, other loopback aliases,
missing or duplicate Host headers, or proxy-forwarded host headers as substitutes. Apply the standard HTTP default
port semantics when the port is omitted. Reject requests carrying an Origin header, enforce bearer authentication
for every request and do not enable permissive CORS.

Provide a local administrative token-rotation command that works without the GUI. Rotation is offline: refuse it
while the service is running, rather than interrupting an operation. Coordinate startup and rotation so they cannot
race. Generate a new random token, replace the protected token file safely and report errors; never print or log
tokens as part of rotation. On the next start, the old token must no longer authenticate. If secure token storage
cannot be established, fail closed as required by ADR 0014.

## Alternatives considered

- Action-specific planning endpoints: explicit, but duplicate the common review and apply workflow.
- A custom error format: workable, but requires every client to learn a ChillMelon-specific envelope.
- Accepting `localhost` as a Host: convenient, but adds an alias and can resolve to IPv6 while the service is IPv4-only.
- Online token rotation: avoids downtime, but adds coordination between active requests, token storage and the service.
- Freezing all version 1 schemas: predictable, but requires a new version even for compatible additions.

## Consequences

- [ADR 0021](0021-configuration-and-operation-storage.md) defines stable installation IDs and selects SQLite for
  operation and recovery records.
- Define complete request and response schemas, action types, stable error codes, pagination, recovery actions,
  configuration discovery and token-file locations before implementation. This inventory does not imply that
  unresolved workflow policies have been decided.
- Test Host and Origin rejection, authentication, startup and rotation races, token-file permissions and failures,
  expiry and stale plans, apply retries, operation states and rollback reporting on Linux and Windows.
- Test compatibility with clients that encounter additional fields and unknown enum values, including ensuring that
  unknown operation states never become success.
