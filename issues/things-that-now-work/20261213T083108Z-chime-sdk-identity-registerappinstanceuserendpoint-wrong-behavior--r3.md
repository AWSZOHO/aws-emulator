Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 0dc5423fa2f434389accd9b2694d14689b1dab33

# An honest register retry is refused 403 because the Pinpoint precondition is resolved before the ClientRequestToken replay

_Filed: 2026-12-13T08:31:08Z_
_Operation: RegisterAppInstanceUserEndpoint | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0dc5423fa2f434389accd9b2694d14689b1dab33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

RegisterAppInstanceUserEndpoint resolves the Amazon Pinpoint application its `ResourceArn` names — and refuses the call with the modelled `ForbiddenException` when Pinpoint answers it holds none — BEFORE it looks the request's `ClientRequestToken` up against the endpoint that token already minted. So a byte-identical RETRY of a register this service already served is refused 403 instead of replaying the `EndpointId` the first call minted, as soon as the Pinpoint application has been deleted in between. The endpoint itself is untouched and is still reported by `DescribeAppInstanceUserEndpoint` and `ListAppInstanceUserEndpoints`, so the caller is told its registration is not authorized while the resource it asked for exists, and no later retry can ever recover the `EndpointId` (the token stays spent on the stored record, so every repeat takes the same 403; a retry that differs in a member would instead earn the token conflict, also decided after the hop).

The crate states the opposite rule in two places: the handler's own idempotency comment, and the store's `token_replay` doc, which says a change made to the world AFTER the create must not turn an honest retry into a failure. Both sibling create operations order it that way — they resolve the token replay FIRST and only then the preconditions that can refuse (parent existence, store capacity) — so a replay there is answered even when the precondition would now refuse. This handler is the only one that puts a refusable precondition ahead of the replay. The user-first ordering a previous fix established is unaffected: the `AppInstanceUserArn` of the `@httpLabel` is resolved before either of them.

## Evidence

The handler states the rule it then breaks — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/register_app_instance_user_endpoint.rs:278-287:
```
        // Idempotency (`@idempotencyToken` on `ClientRequestToken`): a retry with the
        // same token answers with the endpoint the first call registered and registers
        // no second one. ...
        if let Some(registered) = state.endpoint_registered_with(&input.client_request_token) {
```
but the refusable Pinpoint precondition runs first, at the same file:244-260:
```
        if crate::state::pinpoint_application::application_is_absent(
            ctx,
            &region,
            &input.resource_arn,
        )
        .await
        {
            return Err(
                RegisterAppInstanceUserEndpointErrorModeled::ForbiddenException(
                    ForbiddenException {
                        code: Some("Forbidden".to_string()),
                        message: Some(crate::state::UNAUTHORIZED_ACTION_MESSAGE.to_string()),
```
The crate's own statement of the retry rule — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs:703-706 (doc of `token_replay`):
```
    /// The comparison is against the request the token MADE ([`IdempotentCreate`]'s
    /// fingerprint), not against what the resource holds now: an update or a tagging
    /// call that changed the resource afterwards must not turn an honest retry of the
    /// original create into a conflict.
```
Sibling handlers resolve the replay BEFORE any refusable precondition:
* create_app_instance.rs:209 `match state.token_replay(Self::NAME, &input.client_request_token, &fingerprint) {` precedes the capacity refusal at create_app_instance.rs:230 `if state.app_instances.len() >= crate::state::MAX_APP_INSTANCES {`.
* create_app_instance_user.rs:231 `match state.token_replay(Self::NAME, &input.client_request_token, &fingerprint) {` precedes `match state.insert_user(record) {` at create_app_instance_user.rs:268, which is what reports `NoSuchAppInstance` / `AtCapacity`.

The Pinpoint application's deletion is reachable in-process: services/service-com-amazonaws-pinpoint-pinpoint/src/ops/delete_app.rs carries no `//! SCAFFOLDED, NOT IMPLEMENTED:` header (its `async fn handle` is at delete_app.rs:145), and the existence hop is the mounted-Pinpoint path documented at services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/pinpoint_application.rs:15-20.

Test coverage: the register's idempotency is pinned in tests/all/user_endpoint_registration.rs ("one `ClientRequestToken` registers one endpoint: a repeat replays that endpoint's id"), but only with Pinpoint NOT mounted ("Pinpoint is not mounted beside this service in this suite, so nothing is refused on it", same file header), and the mounted-Pinpoint case core/router/tests/all/chime_identity_endpoint_resolves_its_pinpoint_application.rs pins the existence refusal without a retry — so no test covers a retry whose application has since been deleted.

## Steps to Reproduce

1. Mount Chime SDK Identity and Pinpoint on one shared engine (as core/router/tests/all/chime_identity_endpoint_resolves_its_pinpoint_application.rs does).
2. Pinpoint: create an application and note its 32-hex application id A.
3. Identity: CreateAppInstance, then CreateAppInstanceUser, giving the user ARN U.
4. POST /app-instance-users/{U}/endpoints with ClientRequestToken "tok-1", Type APNS, EndpointAttributes.DeviceToken set, and ResourceArn arn:aws:mobiletargeting:<region>:<account>:apps/A — note the 201 and the minted EndpointId E.
5. Pinpoint: DeleteApp A.
6. Repeat the identical request from step 4 (the retry a client makes when it did not see the first answer).
7. Expected (the handler's own stated rule): the retry answers with the endpoint the first call registered, i.e. EndpointId E, registering nothing new. Actual: 403 ForbiddenException, Code "Forbidden", Message "You are not authorized to perform this action." — while GET /app-instance-users/{U}/endpoints/{E} and GET /app-instance-users/{U}/endpoints still report that endpoint, so the caller can never learn E from a retry.
