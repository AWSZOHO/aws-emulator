Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.subscription-request-double-accept-conflict-rejected
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.subscription-request-double-accept-conflict-rejected|_error_code_and_message#11|AssertionError|raise AssertionError("expected the call to be rejected, but it succeeded")
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 72b0bff8de3f155ab7e40409680d8a55723bf505

# datazone: a redundant AcceptSubscriptionRequest on an already-ACCEPTED request is answered 200 instead of refused ValidationException

> _Note: this issue was identified against the code base at commit `72b0bff8de3f155ab7e40409680d8a55723bf505`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcceptSubscriptionRequest

## Description
Cause 1 of 1: AcceptSubscriptionRequest does not refuse a subscription request that is already resolved ACCEPTED — it treats the call as an idempotent repeat and answers 200 with the stored record.

AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models AcceptSubscriptionRequest as PUT /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept, success 200, with ValidationException (HTTP 400) among its errors ("The input fails to satisfy the constraints specified by the Amazon Web Services service."). The model marks the operation @idempotent but says nothing about which stored statuses still admit a decision, so for the state gate: recorded behavior only. The recording shows AWS refusing an accept of a request that is NO LONGER PENDING with HTTP 400, error code ValidationException, and the message "The approved subscription is already revoked or unsubscribed." — that message is entirely fixed text for this error class (it interpolates nothing from the request or from the store), which is exactly how this checkout itself documents it in state/subscription_requests.rs as SUBSCRIPTION_ALREADY_DECIDED_MESSAGE. The request this applies to here is one CreateSubscriptionRequest itself auto-resolved to ACCEPTED (the asker owns the project that published the only subscribed listing, and the listing has no SubscriptionTarget), so there is no decision left to take and the explicit accept is redundant. AWS also leaves the record unmutated: status stays ACCEPTED, updatedAt is unchanged, and no Subscription materializes (existingSubscriptionId stays absent).

Emulator: the request is admitted. The handler computes `repeats_the_recorded_decision = request.carries_decision(ACCEPTED)` and refuses ONLY when the request neither repeats the recorded decision nor still awaits one — i.e. only a request carrying the OPPOSITE (REJECTED) decision is refused. For an already-ACCEPTED request the guard short-circuits, the write block is skipped, and the handler returns 200 with the rendered subscription-request view. The behavioral check reaches `AssertionError: expected the call to be rejected, but it succeeded` at the accept call; the preceding positive control passed (CreateSubscriptionRequest returned status ACCEPTED and an independent GetSubscriptionRequestDetails confirmed ACCEPTED with no existingSubscriptionId), so this is specifically the missing refusal, not a broken setup.

Why: a client relying on AWS's behavior uses the 400/ValidationException to detect that a request has already been decided — e.g. an approval workflow that retries or races two reviewers, or a consumer that accepts before reading the auto-resolved status. Against the emulator every such call returns 200, so the client concludes it performed a fresh approval that AWS never performed, never runs its already-decided branch, and cannot distinguish "I just approved this" from "this was already resolved". Any code that treats a 200 accept as proof that a grant now exists is also misled, because no Subscription is materialized on this path.

Fix: the state gate in the AcceptSubscriptionRequest handler (services/service-com-amazonaws-datazone-datazone/src/ops/accept_subscription_request.rs, the `repeats_the_recorded_decision` block) together with the shared predicate it asks (SubscriptionRequest::carries_decision / awaits_a_decision in services/service-com-amazonaws-datazone-datazone/src/state/subscription_requests.rs): an accept must be admitted only while the stored request still awaits a decision, and every non-PENDING request — ACCEPTED included — must be refused with ValidationException and the existing SUBSCRIPTION_ALREADY_DECIDED_MESSAGE, writing nothing (status, updatedAt/updatedBy, reviewerId, decisionComment and the domain's subscriptions map all untouched). Note RejectSubscriptionRequest shares that predicate, so changing it must keep reject's own refusal wording (cannot_reject_message) intact.

Traces: datazone.subscription-request-double-accept-conflict-rejected.

## Evidence
Failing behavioral check: datazone.subscription-request-double-accept-conflict-rejected (verdict: mismatch).

Replay output:
  File "check_datazone_subscription_request_double_accept_conflict_rejected.py", line 45, in run
    code, message = _error_code_and_message(
  File "check_datazone_subscription_request_double_accept_conflict_rejected.py", line 97, in _error_code_and_message
    raise AssertionError("expected the call to be rejected, but it succeeded")
  AssertionError: expected the call to be rejected, but it succeeded

Expected (AWS, recorded): AcceptSubscriptionRequest on a request whose status is already ACCEPTED ->
  HTTP 400, Error.Code = "ValidationException",
  Error.Message = "The approved subscription is already revoked or unsubscribed."
  (whole message is fixed text; no request- or state-derived variable parts)
  and the record unmutated: status ACCEPTED, updatedAt unchanged, existingSubscriptionId still absent.

Actual (emulator): HTTP 200 with the AcceptSubscriptionRequestOutput view of the stored request; no error is raised, so the check's subsequent effect-absent assertions are never reached.

Positive control in the same check passed against the emulator: CreateSubscriptionRequest for a listing with no SubscriptionTarget, requested by the owner of the publishing project, returned status == "ACCEPTED", and an independent GetSubscriptionRequestDetails returned status == "ACCEPTED" with no existingSubscriptionId — so the account/credential path for this service is healthy and the divergence is the missing refusal.

Code: services/service-com-amazonaws-datazone-datazone/src/ops/accept_subscription_request.rs lines 228-254 refuse only when `!repeats && !request.awaits_a_decision()`, so `repeats == true` (status already ACCEPTED) falls through to the 200 response at lines 368-402. The required message already exists unused for this case as SUBSCRIPTION_ALREADY_DECIDED_MESSAGE in services/service-com-amazonaws-datazone-datazone/src/state/subscription_requests.rs lines 88-89.

Smithy cited: AcceptSubscriptionRequest http {method: PUT, uri: /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept, code: 200}; errors include ValidationException (httpError 400) and ConflictException (409); idempotent: true; output member status -> SubscriptionRequestStatus (ACCEPTED | PENDING | REJECTED), existingSubscriptionId -> SubscriptionId (optional).

## Steps to Reproduce
1. git clone the project repo, build and boot the emulator from the checkout.
2. Replay the simparity-behavioral-aws-v1 suite (run_behavioral_suite) and observe check datazone.subscription-request-double-accept-conflict-rejected fail.
3. Manually: CreateDomain (with an IAM domain-execution role) and wait for AVAILABLE; CreateProject twice (producer, consumer).
4. CreateAssetType with formsInput={} owned by the producer project, CreateAsset of that type in the producer project, then CreateListingChangeSet(entityType="ASSET", action="PUBLISH") and poll GetListing until status == ACTIVE. Do NOT create a SubscriptionTarget.
5. CreateSubscriptionRequest(domainIdentifier=<domain>, subscribedPrincipals=[{project:{identifier:<consumer>}}], subscribedListings=[{identifier:<listingId>}], requestReason="...") as the owner of the publishing project. It returns status == "ACCEPTED" (auto-resolved); GetSubscriptionRequestDetails confirms ACCEPTED with no existingSubscriptionId.
6. Call AcceptSubscriptionRequest(domainIdentifier=<domain>, identifier=<requestId>) on that already-ACCEPTED request.
   AWS: HTTP 400 ValidationException "The approved subscription is already revoked or unsubscribed.", record unchanged.
   Emulator: HTTP 200 with the subscription-request body.
