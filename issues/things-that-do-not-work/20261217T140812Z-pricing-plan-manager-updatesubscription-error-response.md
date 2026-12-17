Issue-Severity: HIGH
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 561f1a477f0671f9ac9dc3300caef38676f2929b

# Answer an If-Match/ETag mismatch with ConflictException (409), not ValidationException (400)

_Filed: 2026-12-17T14:08:12Z_
_Operation: UpdateSubscription | Class: error-response_

> _Note: this issue was identified against the code base at commit `561f1a477f0671f9ac9dc3300caef38676f2929b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every mutator of a subscription resolves the record through the shared helper `ComAmazonawsPricingplanmanagerAwspricingplanmanagerState::resolve_for_mutation`, which reports a caller `If-Match` value that is not the record's current eTag as `PreconditionFailure::ETagMismatch`. `PreconditionFailure::into_operation_error` then maps that arm to the operation's `ValidationException` constructor, so the service answers HTTP 400 `ValidationException` with `Invalid or outdated ETag '<tag>': retrieve current ETag and retry.`

The model documents that exact condition as the `ConflictException` (HTTP 409), and it says so in the very file whose handler maps it elsewhere: the rendered contract block at the top of `update_subscription.rs` carries the sentence, and the `handle` body underneath hands `ValidationException` to the mismatch arm. The same single mapping is used by all six `ifMatch`-bearing operations (ApprovePaidSubscription, AssociateResourcesToSubscription, CancelSubscription, CancelSubscriptionChange, DisassociateResourcesFromSubscription, UpdateSubscription), so the wrong class is returned for the most common optimistic-concurrency failure of every mutating call; a client branching on the error code is told to fix its input rather than to re-read the current version and retry. Note that `ConflictException` is declared on exactly the six operations that carry `ifMatch` and on none of the two that do not (`GetSubscription`, `ListSubscriptions`). Only the mismatch arm is at issue — the `NotFound` arm (404 `ResourceNotFoundException`) and the pending-change conflict are unaffected.

## Evidence

Smithy model (`smithy_query(query="shape", shape="ConflictException")`): `"httpError": 409`, doc = "<p>The request conflicts with the current state of the resource. This typically occurs when the <code>ETag</code> value in the <code>If-Match</code> header does not match the current version of the subscription. Retrieve the latest version and retry.</p>". The sibling class says nothing about an ETag — `ValidationException` doc: "<p>The request failed a business rule validation. For example, the specified resource might already be associated with another subscription, or the subscription might not be in the required state for this operation.</p>".

The same sentence is rendered into the handler file itself — services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/ops/update_subscription.rs:78-80:
```
//! * `ConflictException` (HTTP 409) — The request conflicts with the current state of the
//!   resource. This typically occurs when the ETag value in the If-Match header does not
//!   match the current version of the subscription. Retrieve the latest version and retry.
```
and the code under it maps that condition to the other class — update_subscription.rs:233-242:
```
        let record = store
            .resolve_for_mutation(&arn, &if_match)
            .map_err(|failure| {
                failure.into_operation_error(
                    &arn,
                    &if_match,
                    UpdateSubscriptionErrorModeled::ResourceNotFoundException,
                    UpdateSubscriptionErrorModeled::ValidationException,
                )
            })?;
```
The shared mapping — src/state.rs:559-562:
```
        match self {
            Self::NotFound => not_found(subscription_not_found(arn)),
            Self::ETagMismatch => validation(stale_etag(if_match)),
        }
```
and src/state.rs:656-660:
```
pub fn stale_etag(if_match: &str) -> ValidationException {
    ValidationException {
        message: format!("Invalid or outdated ETag '{if_match}': retrieve current ETag and retry."),
        resource_id: None,
```
The mismatch is produced at src/state.rs:836-838 (`if record.etag() != if_match { return Err(PreconditionFailure::ETagMismatch); }`).

Test coverage that currently pins the 400: tests/all/precondition_failure_is_one_mapping.rs:13-15 — "a tag that is not the record's current version is HTTP 400 `ValidationException` with `Invalid or outdated ETag '<tag>': retrieve current ETag and retry.`" — driven through all six mutators; tests/all/a_lost_version_is_the_validation_class.rs:118-124 asserts `(400, Some("ValidationException"))` for a lost version. The stated reason there ("a value the caller must correct … the conflict is reserved for a request that carries the record's current version") is the crate's own rationale and is contradicted by the ConflictException sentence quoted above.

## Steps to Reproduce

1. POST /v1/CreateSubscription with {"planFamily":"CloudFront","planTier":"BUSINESS","resourceArns":[<one distribution>,<one web ACL>],"approvalMode":"IMMEDIATE"} and note the ETag response header (e.g. "2").
2. POST /v1/UpdateSubscription with {"arn":"<arn>","planTier":"PREMIUM"} and header If-Match: 0 (a tag the service issued for no current version of the record).
3. Observe HTTP 400 with __type ValidationException and message "Invalid or outdated ETag '0': retrieve current ETag and retry."
4. Expected per the model: HTTP 409 ConflictException ("This typically occurs when the ETag value in the If-Match header does not match the current version of the subscription. Retrieve the latest version and retry."), with its @required resourceId naming the subscription.
5. Repeat with If-Match: 0 against ApprovePaidSubscription, CancelSubscription, CancelSubscriptionChange, AssociateResourcesToSubscription and DisassociateResourcesFromSubscription — every one answers 400 ValidationException through the same shared mapping.
