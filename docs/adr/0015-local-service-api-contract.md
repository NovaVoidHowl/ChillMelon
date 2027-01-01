# 0015: Local service API contract

- Status: Accepted
- Date: 2026-11-29

## Context

[ADR 0014](0014-local-service-api.md) establishes an authenticated, loopback-only HTTP service with reviewed plans,
shared-core safeguards and recovery. Automation clients need a predictable way to find the service, submit changes
and check their outcomes, including after a restart or a lost response.

## Decision

Use JSON endpoints with a major API version in the URL, such as `/v1/plans` and `/v1/operations`. Define the complete
resources, schemas, error responses and compatibility rules before implementation.

Listen on a fixed default loopback port that the user can configure. Choose and document the default during
implementation. If the configured port is unavailable, report the error; do not silently select a different port.
The service remains independently started and local-only as specified in ADR 0014.

Persist the per-user bearer token across service restarts and provide a documented local way to rotate it without the
GUI. Rotation invalidates the old token for subsequent authentication. Continue to enforce the secure storage,
permission and logging requirements in ADR 0014.

Initially support native clients, not browser-based clients. Reject requests carrying an `Origin` header and do not
enable permissive CORS. This is an additional safeguard, not a substitute for authentication or host validation.
Define and test the exact host and transport validation rules before implementation; browser support requires a
separate design.

Clients create and inspect a plan, then explicitly apply that specific plan. Unapplied plans persist across service
restarts and expire after a configurable period, defaulting to one hour. Revalidate the plan and its target before
applying, including after a restart. An expired, stale or unsafe plan requires a new plan and approval.

Apply operations run asynchronously. Return an operation identifier when a request is accepted, and let clients
poll for progress and the final outcome. Acceptance is not success. Do not support cancellation of an operation
already applying changes initially; failures still trigger whole-plan rollback as required by
[ADR 0009](0009-backup-and-recovery.md).

Repeated apply requests for the same plan must not start another operation. While its operation record is retained,
return the existing operation so a client can recover from a lost response. Coordinate this across concurrent requests
and restarts. Once the operation result has been removed, reject a repeat rather than applying the plan again.

Keep [operation log retention](0030-retention.md) separate from API results.
Persist completed operation results across restarts for a configurable period, defaulting to 30 days. Result-history
retention must not delete recovery data or incomplete operation records needed by ADR 0009. Preserve interrupted
operation records and offer recovery before allowing further changes to the affected installation. Return the failure
and rollback outcome rather than reporting an interrupted or failed operation as successful.

## Alternatives considered

- A dynamically selected port: avoids a fixed-port conflict, but requires discovery before every connection.
- New tokens on every restart: limits token lifetime, but makes unattended clients reacquire credentials.
- In-memory plans and results: simpler, but loses approvals and outcomes after a restart.
- Live progress streams: useful for interactive clients, but polling is sufficient for the initial API.
- Reapplying on a repeated request: risks performing the same file-changing operation twice after a lost response.

## Consequences

- [ADR 0021](0021-configuration-and-operation-storage.md) selects SQLite for shared operation and recovery records;
  cross-store coordination still needs a detailed design.
- Design secure storage and cleanup for plans and operation results, including sensitive paths and error details.
  Plan expiry and result retention must not compromise the single-use apply guarantee or recovery records.
- [ADR 0016](0016-local-service-api-details.md) defines the initial endpoints, response conventions, host validation
  and offline token rotation. Define the remaining schemas and error codes before implementation. Document how clients
  find configuration and securely obtain the token.
- Test expiry and revalidation across restarts, token rotation, port conflicts, origin and host rejection, concurrent
  and retried apply requests, retained results, interrupted operations and history cleanup on Linux and Windows.
- Coordinate applying a plan and recording its operation so crashes or retries cannot silently start duplicate work.
  Use the existing durable recovery safeguards rather than automatically re-executing an interrupted operation.
