Issue-Severity: CRITICAL
Issue-Gap-Class: stub
Issue-Finder-Service: com.amazonaws.codaaccess#CODAAccess_20261007
Issue-Commit: 4b63374b9eb36f4a4ee1de737adce64759fe37e2

# Bootstrap the CODA Access emulator

_Filed: 2026-12-15T23:45:52Z_
_Operation: service-com-amazonaws-codaaccess-codaaccess-20261007 | Class: stub_

> _Note: this issue was identified against the code base at commit `4b63374b9eb36f4a4ee1de737adce64759fe37e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate `service-com-amazonaws-codaaccess-codaaccess-20261007` has exactly ONE modeled operation, so the whole happy path is a single call that must become stateful:

1. **IssueGrantContext** — input `AccessGroupArn` (string, len 1..1011, pattern `^arn:aws[a-z0-9-]*:coda::[0-9]{12}:access-group/[a-z0-9]{1,64}$`, required) and `CapabilityGrantArn` (string, len 1..1011, pattern `^arn:aws[a-z0-9-]*:coda::[0-9]{12}:capability-grant/[a-z0-9]{1,64}$`, required). Output `GrantContext` (required) = `RoleArn` (pattern `^arn:aws[a-z0-9-]*:iam::[0-9]{12}:role/.+$`, required), `ProvidedContext` (required: `ProviderArn` pattern `^arn:aws[a-z0-9-]*:iam::[a-z0-9]*:contextProvider/[\w+=,.@-]+$`, `ContextAssertion` len 1..8192, sensitive), `ExpiresAt` (timestamp, required), `RequestId` (len 1..64, pattern `^[a-z0-9-]{1,64}$`, required). Modeled errors: `AccessDeniedException` (400), `ValidationException` (400), `ThrottlingException` (400), `InternalServerException` (500).

Because the service models no create/list/delete operations, the lifecycle this bootstrap must make real is: **pre-provisioned access group + capability grant (+ its delegation) in state → IssueGrantContext resolves them → a NEW grant context is persisted with an `ExpiresAt` and a fresh `RequestId` → a second call returns a DIFFERENT `RequestId` → an unknown/ineligible group or grant answers `AccessDeniedException`.**

Every field of the response must be COMPUTED FROM PERSISTED STATE, never canned or echoed:
- `RoleArn` and `ProvidedContext.ProviderArn`/`ContextAssertion` come from the stored grant/access-group record, not from a literal in the handler.
- `ExpiresAt` is derived from the clock and the stored delegation: per the model, "The session that you obtain lasts up to 1 hour and ends no later than the delegation's `ExpiresAt`" — i.e. `min(now + 1h, delegation.expires_at)`.
- `RequestId` is newly generated per call and RECORDED ("Each call returns a new grant context"), so two calls differ and an issued context can be looked up/expired.
- Resolution failures must return `AccessDeniedException`, not a hollow 200: the model says if the grant is not `ACTIVE`, not of type `DELEGATION_AND_ACCESS`, its delegation is not `ACCEPTED`, or "the access group or the grant does not exist or is not in your account, the operation fails with `AccessDeniedException`". A missing/unresolvable session-context mapping (`Operator`, `OperatorEntity`) must return `ValidationException`.

Seeding: provide a way for a test to place access groups and grants into state (a `Default`-constructed fixture in `state.rs` plus a test helper is fine) so the happy path is exercisable without any create API. Modeled constraints (`@required`, `@length`, `@pattern`) are already enforced before `handle` runs — do not re-check them.

## State Model

In `src/state.rs`, replace the empty `ComAmazonawsCodaaccessCodaaccess20261007State` (currently `// TODO: add service-specific state fields`) with:

```
ComAmazonawsCodaaccessCodaaccess20261007State {
    access_groups: HashMap<String /* AccessGroupArn */, AccessGroup>,
    grants:        HashMap<String /* CapabilityGrantArn */, CapabilityGrant>,
    issued:        HashMap<String /* RequestId */, IssuedGrantContext>,
}

AccessGroup {
    arn: String,
    account_id: String,
    resource_policy_allows: Vec<String> /* principals allowed to call */,
    grant_arns: HashSet<String> /* grants associated with this group */,
}

CapabilityGrant {
    arn: String,
    access_group_arn: String,
    status: GrantStatus /* ACTIVE | other */,
    grant_type: GrantType /* DELEGATION_AND_ACCESS | other */,
    delegation_status: DelegationStatus /* ACCEPTED | other */,
    delegation_expires_at: SystemTime,
    role_arn: String,
    provider_arn: String,
    context_assertion: String,
}

IssuedGrantContext {
    request_id: String,
    capability_grant_arn: String,
    access_group_arn: String,
    principal: String /* the caller it is valid for */,
    role_arn: String,
    expires_at: SystemTime,
}
```

Operations outside this slice: none — this service binds only `IssueGrantContext`.

## Evidence

Handler is an untouched scaffold: `services/service-com-amazonaws-codaaccess-codaaccess-20261007/src/ops/issue_grant_context.rs:4` — `//! SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 `NotImplemented` and asserts NOTHING about `IssueGrantContext`'s real behaviour.` and :176 — `Err(crate::scaffolded::Scaffolded::not_implemented("IssueGrantContext"))`. It is the ONLY handler file in the crate (`src/ops/` contains just `issue_grant_context.rs` and `mod.rs`).

State is empty: `services/service-com-amazonaws-codaaccess-codaaccess-20261007/src/state.rs:7-9` — `pub struct ComAmazonawsCodaaccessCodaaccess20261007State { // TODO: add service-specific state fields }`.

Contract, from `OPERATIONS.md:27-31`: "## IssueGrantContext — **Input:** `AccessGroupArn` (string, len 1..1011, pattern ^arn:aws[a-z0-9-]*:coda::[0-9]{12}:access-group/[a-z0-9]{1,64}$, required), `CapabilityGrantArn` (...required) — **Output:** `GrantContext` (GrantContext, required) — **Errors:** `AccessDeniedException (HTTP 400)`, `InternalServerException (HTTP 500)`, `ThrottlingException (HTTP 400)`, `ValidationException (HTTP 400)`".

Smithy operation doc (smithy_query query="doc", shape="IssueGrantContext"): "The grant must be `ACTIVE` and of type `DELEGATION_AND_ACCESS`, and its delegation must be `ACCEPTED` and not about to expire. Otherwise, or if the access group or the grant does not exist or is not in your account, the operation fails with `AccessDeniedException`." ... "The session context mapping of your account must set `Operator` and `OperatorEntity`, and both must resolve for the calling principal; otherwise, the operation fails with `ValidationException`." ... "The session that you obtain lasts up to 1 hour and ends no later than the delegation's `ExpiresAt`. ... Each call returns a new grant context, and an unused grant context expires."

`GrantContext` members (smithy_query query="closure"): `RoleArn` required, `ProvidedContext` required (`ProviderArn` required, `ContextAssertion` required/sensitive), `ExpiresAt` required timestamp, `RequestId` required pattern `^[a-z0-9-]{1,64}$`.

Wire protocol, `README.md`/`OPERATIONS.md:10-14`: `awsJson1_0`, `POST /` with `X-Amz-Target: CODAAccess_20261007.IssueGrantContext`, sigv4 signing name `coda-access`.

## Steps to Reproduce

1. Seed state with one access group `arn:aws:coda::123456789012:access-group/group1` whose resource policy allows the caller, and one associated capability grant `arn:aws:coda::123456789012:capability-grant/grant1` that is ACTIVE, type DELEGATION_AND_ACCESS, delegation ACCEPTED with `delegation_expires_at = now + 30m`, role `arn:aws:iam::123456789012:role/CodaRole`, provider `arn:aws:iam::123456789012:contextProvider/coda`.
2. POST / with `X-Amz-Target: CODAAccess_20261007.IssueGrantContext` and body `{"AccessGroupArn":"arn:aws:coda::123456789012:access-group/group1","CapabilityGrantArn":"arn:aws:coda::123456789012:capability-grant/grant1"}`.
3. Expect HTTP 200 (today: HTTP 501 NotImplemented) with `GrantContext.RoleArn == "arn:aws:iam::123456789012:role/CodaRole"`, `GrantContext.ProvidedContext.ProviderArn` and `ContextAssertion` taken from the stored grant, `GrantContext.ExpiresAt == min(now+1h, delegation_expires_at)` (so ~now+30m here), and `GrantContext.RequestId` matching `^[a-z0-9-]{1,64}$`.
4. Repeat the same call and assert the returned `RequestId` DIFFERS from the first, and that both request ids are present in the service's issued-context store.
5. Call again with `CapabilityGrantArn = arn:aws:coda::123456789012:capability-grant/missing` and expect `AccessDeniedException` (HTTP 400), not 200 and not 501.
6. Flip the seeded grant's delegation status away from ACCEPTED (or its status away from ACTIVE) and expect `AccessDeniedException` (HTTP 400).
7. Remove the account's session context mapping for `Operator`/`OperatorEntity` and expect `ValidationException` (HTTP 400).
