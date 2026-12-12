Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.cloudtraildata#CloudTrailDataService
Issue-Commit: 12692c06ef0fa50321a50f93f8ac8ab8060a7be7

# The no-state-store refusal answers UnsupportedOperationException with an emulator-authored sentence, breaking the rule the handler's own doc states for every refusal of a modelled shape

_Filed: 2026-12-12T09:54:50Z_
_Operation: PutAuditEvents | Class: error-response_

> _Note: this issue was identified against the code base at commit `12692c06ef0fa50321a50f93f8ac8ab8060a7be7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PutAuditEvents` answers six modelled error shapes. Five of them state the sentence this service's model documents for the shape, each held in a named constant beside the handler (`INVALID_CHANNEL_ARN_MESSAGE`, `CHANNEL_INSUFFICIENT_PERMISSION_MESSAGE`, `DUPLICATED_AUDIT_EVENT_ID_MESSAGE`, `CHANNEL_UNSUPPORTED_SCHEMA_MESSAGE`, and `channel_not_found_message`, which embeds the documented sentence around the one slot its wording has for the reference).

The sixth — `UnsupportedOperationException`, returned when `crate::state::service_state` hands back no store — carries a sentence written inline in the handler body: "PutAuditEvents is not supported here: this emulator engine holds no CloudTrail Data state." That sentence appears nowhere in this service's model, and it reports an EMULATOR implementation fact ("this emulator engine holds no CloudTrail Data state") under a shape the model documents as "The operation requested is not supported in this region or account."

That breaks the rule this very handler's module doc states for its refusals, 600 lines above the code that breaks it: "Each refusal states the message the service words for its class: the sentence the model documents for the error shape" and "A refusal this service's model declares a shape for travels as that shape, under the status the model gives it". It is the same defect class as the already-fixed external-id spelling of `ChannelInsufficientPermission` (issues/things-that-now-work/20261208T215918Z-cloudtrail-data-putauditevents-error-response--r7.md), on the one remaining refusal of this handler that still words itself.

Scope note, stated plainly: this branch is reached only when the service is mounted on an engine that is not the shared `engine::InMemoryEngine` (that is what `service_state`'s downcast decides), so a normally mounted emulator never serves it. The defect is the sentence and the constant that is missing for it, not the shape or the status, both of which are correct.

## Evidence

The rule the handler states for its own refusals — services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/ops/put_audit_events.rs:28-39:
```
//! Each refusal states the message the service words for its class: the sentence the
//! model documents for the error shape, which carries no caller value where that wording
//! leaves no slot for one (`InvalidChannelARN`) and names the channel the request asked
//! about where it does (`ChannelNotFound`).
...
//! refusal this service's model declares a
//! shape for travels as that shape, under the status the model gives it;
```

The sentence the model documents for the shape — `smithy_query(query="doc", shape="UnsupportedOperationException")`:
```
{"shape": "UnsupportedOperationException", "documentation": "<p>The operation requested is not supported in this region or account.</p>"}
```
(the same sentence is denormalised in the crate's own OPERATIONS.md: "`UnsupportedOperationException` (HTTP 400) — The operation requested is not supported in this region or account.", and in the handler's generated contract block, put_audit_events.rs:116-117).

The side that breaks the rule — put_audit_events.rs:648-664:
```
        let Some(state) = crate::state::service_state(&*self.engine) else {
            record_access(
                ctx,
                &input.channel_arn,
                "UnsupportedOperationException",
                "no state store for this service",
            );
            return Err(PutAuditEventsErrorModeled::UnsupportedOperationException(
                UnsupportedOperationException {
                    message: Some(
                        "PutAuditEvents is not supported here: this emulator engine holds no \
                         CloudTrail Data state."
                            .to_string(),
                    ),
                },
            )
            .into());
        };
```

The sides that honour it, in the same file — put_audit_events.rs:164-192 and 438-441:
```
/// The model documents the shape as "The specified channel ARN is not a valid channel
/// ARN." ... so that sentence IS this refusal's message
pub const INVALID_CHANNEL_ARN_MESSAGE: &str =
    "The specified channel ARN is not a valid channel ARN.";
...
const CHANNEL_INSUFFICIENT_PERMISSION_MESSAGE: &str =
    "The caller's account ID must be the same as the channel owner's account ID.";
...
const DUPLICATED_AUDIT_EVENT_ID_MESSAGE: &str =
    "Two or more entries in the request have the same event ID.";
...
/// The message of `ChannelUnsupportedSchema`, as the model documents the shape ... stated verbatim.
const CHANNEL_UNSUPPORTED_SCHEMA_MESSAGE: &str = "The schema type of the event is not supported.";
```
and their use at put_audit_events.rs:267, 686, 705, 758, 782 — a repo grep for `message: Some(` in this crate's `src/` returns exactly those five constant-backed sites plus the inline string at 657-660.

What decides reachability — services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs:681-687:
```
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsCloudtraildataCloudtraildataserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsCloudtraildataCloudtraildataserviceState>)
}
```

Test coverage: nothing pins this sentence in either direction. `UnsupportedOperationException` appears in the suite only as a member of the modelled-code catalog — tests/all/channel_arn_refusals.rs:739-746 `const MODELLED_ERROR_CODES: &[&str] = &[... "UnsupportedOperationException"];` — with no row exercising it, and a grep of tests/ for `not supported here` returns no match. By contrast the other shapes' sentences ARE pinned (tests/all/channel_arn_refusals.rs:1533 `every_fault_of_the_insufficient_permission_shape_states_the_models_sentence`, and the `a_fault_the_model_declares_is_answered_under_the_shape_it_declares` table at channel_arn_refusals.rs:784).

## Steps to Reproduce

1. Read services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/ops/put_audit_events.rs:28-39: the handler states that each refusal carries "the sentence the model documents for the error shape".
2. Read put_audit_events.rs:648-664: the `UnsupportedOperationException` this handler returns carries "PutAuditEvents is not supported here: this emulator engine holds no CloudTrail Data state." instead of the model's "The operation requested is not supported in this region or account." (`smithy_query(query="doc", shape="UnsupportedOperationException")`).
3. Compare with put_audit_events.rs:170-171, 186-187, 191-192 and 441: every other modelled refusal of this operation is stated through a constant whose doc quotes the model's sentence, used at put_audit_events.rs:267, 686, 705, 758, 782.
4. Drive the branch: construct `EmulatedService::new(engine)` over an engine type that is not `engine::InMemoryEngine` (state.rs:681-687 downcasts to it, so `service_state` answers `None`), then POST /PutAuditEvents?channelArn=<a well-formed channel ARN> with one valid audit event. Observe 400 `UnsupportedOperationException` whose `message` is the emulator-authored sentence above.
5. grep tests/ for `not supported here`: no match, so no test pins the current wording.
