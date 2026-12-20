Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 333dca340d439d1f92a18d46972993dd69b52624

# The configuration state-gate's membership rule is stated as "an operation is state-gated exactly where its own model declares that error", which is false for the six action operations that declare InvalidCampaignStateException and never answer it

_Filed: 2026-12-20T09:24:41Z_
_Operation: StartCampaign | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `333dca340d439d1f92a18d46972993dd69b52624`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CampaignState::accepts_configuration_change` is the predicate behind this crate's one configuration-state gate, and its doc states the gate's MEMBERSHIP rule in general terms: "Which operations this gate judges is a question about the MODEL — an operation is state-gated exactly where its own model declares that error". The test file that exists to hold that membership rule repeats the same generalisation: "Whether a given writer of a campaign is judged by that gate is a fact of the writer's OWN model: an operation refuses a terminal campaign with `InvalidCampaignStateException` exactly where its model declares that error".

Both sentences are false for SIX operations of this service. `StartCampaign`, `PauseCampaign`, `ResumeCampaign`, `StopCampaign`, `PutOutboundRequestBatch` and `PutProfileOutboundRequestBatch` each declare `InvalidCampaignStateException` in their own model, each judges a campaign against the clock-derived state, and each refuses a TERMINAL campaign — `Stopped`, `Completed` — with `ConflictException` and never with `InvalidCampaignStateException`. They do not come through `configurable_campaign` at all: the lifecycle four go through `act_on_campaign` and the two batches through `dialable_campaign`, and the crate deliberately words both refusals with `campaign_invalid_state_message`, whose own doc says it is answered "at HTTP 409 under the modelled `ConflictException`".

The gate's own entry point states the rule CORRECTLY and narrowly — "the configuration WRITERS whose own model declares `InvalidCampaignStateException`", naming the nine of them — so the drifted copies are the two generalised ones above, and the crate again holds two statements of one membership rule that disagree. This is the second drift of this exact doc: the already-fixed issue `20261206T005052Z-connectcampaignsv2-updatecampaignchannelsubtypeconfig-maintainability` corrected the previous version of this same sentence ("every campaign-configuration operation … and does NOT declare for `UpdateCampaignName`, the one update"), and the replacement dropped the "configuration writer" qualifier that made the rule true.

The hazard is concrete and is the one that fix was written to prevent, only in the other direction: a reader who takes the sentence at face value sees six operations whose model declares `InvalidCampaignStateException`, concludes they are judged by this gate, and routes them through `configurable_campaign` — which would make `StartCampaign` answer a terminal campaign with `InvalidCampaignStateException { state }` instead of the `ConflictException` the crate records for it. There is no wire-visible divergence today — the handlers do the right thing and the refusals are pinned (`campaign_lifecycle_is_one_rule.rs` for all four actions, `outbound_batch_is_one_rule.rs` for both batches) — which is why this is LOW. The fix is doc-only: state the membership as the gate's own entry point already does (the configuration writers, nine of them), and say that the lifecycle actions and the two dial batches are judged by `act_on_campaign` / `dialable_campaign` and answer `ConflictException`. No handler, response or existing assertion changes.

This is NOT the open issue `20261220T040405Z-connectcampaignsv2-updatecampaignschedule-wrong-behavior`: that one is about the ROW SET and refusal sentence of the census in `tests/all/campaign_schedule_completion.rs`; this one is about the membership RULE stated in `src/state.rs`'s `accepts_configuration_change` and in `tests/all/configuration_state_gate_membership.rs`, neither of which that issue cites.

## Evidence

The generalised rule — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:1364-1375 (doc of `accepts_configuration_change`, defined at :1383):

```
    /// Whether a campaign in this state still takes a change to its configuration
    /// (the flow it is associated with, its source, its schedule, its limits).
    ///
    /// A campaign in a TERMINAL state ([`Self::is_terminal`]) will never run again, so
    /// its configuration can no longer affect anything: the change is refused there with
    /// `InvalidCampaignStateException`. Which operations this gate judges is a question
    /// about the MODEL — an operation is state-gated exactly where its own model declares
    /// that error — and it is answered once, by the enumeration on
    /// [`ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State::configurable_campaign`],
    /// the gate's only entry point, rather than restated here as a second list that could
    /// drift from it. Every state whose run the lifecycle can still move takes the
    /// change.
```

The same generalisation in the file that owns the membership rule — tests/all/configuration_state_gate_membership.rs:7-15:

```
//! A campaign in a state the lifecycle moves nothing out of takes no further
//! configuration change, and the one place that rule lives is this service's store
//! (`configurable_campaign`, which asks `CampaignState::accepts_configuration_change`).
//! Whether a given writer of a campaign is judged by that gate is a fact of the writer's
//! OWN model: an operation refuses a terminal campaign with
//! `InvalidCampaignStateException` exactly where its model declares that error, and a
//! writer whose model declares only `ConflictException` and `ResourceNotFoundException`
//! resolves its campaign without the gate and writes in every state the store holds one
//! in.
```

The model, which declares that error for all six action operations — `smithy_query(query="operation", operation="StartCampaign")` over the crate's smithy-model, mirrored in OPERATIONS.md:216 (`StartCampaign`), :170 (`PauseCampaign`), :209 (`ResumeCampaign`), :231 (`StopCampaign`), :194 (`PutOutboundRequestBatch`), :202 (`PutProfileOutboundRequestBatch`):

```
- **Errors:** `AccessDeniedException (HTTP 403)`, `ConflictException (HTTP 409)`, `InternalServerException (HTTP 500)`, `InvalidCampaignStateException (HTTP 409)`, `ResourceNotFoundException (HTTP 404)`, `ThrottlingException (HTTP 429)`, `ValidationException (HTTP 400)`
```

and `InvalidCampaignStateException` is the error the rule names — `smithy_query(query="shape", shape="InvalidCampaignStateException")`: `{"httpError": 409, "members": {"state": {"target": "CampaignState", "required": true}, ...}, "doc": "The request could not be processed because of conflict in the current state of the campaign."}`.

The code the rule describes wrongly — src/ops/start_campaign.rs:192-226 (the gate it actually uses, and the error it actually answers):

```
        let region = crate::state::request_region(ctx);
        let moved = state.lock().act_on_campaign(
...
                crate::state::LifecycleRejected::IllegalAction { .. } => {
                    StartCampaignErrorModeled::ConflictException(ConflictException {
                        message: rejected.message(),
                        x_amz_error_type: None,
                    })
                }
```

the same for the dial batch — src/ops/put_outbound_request_batch.rs:262-275:

```
                    crate::state::DialRejected::NotDialable { .. } => {
                        // A campaign whose state takes no outbound requests is a
                        // conflict with the current state of the resource, so the
                        // refusal is the `ConflictException` this operation's model
                        // declares, worded by the shared state-gate sentence — the
                        // same one the lifecycle calls answer with.
                        PutOutboundRequestBatchErrorModeled::ConflictException(
```

and the crate's own statement that this is deliberate — src/state.rs:2378-2391 (doc of `campaign_invalid_state_message`):

```
/// ([`CampaignState::after`]) or a batch of outbound requests
/// ([`CampaignState::takes_outbound_requests`]) — at HTTP 409 under the modelled
/// `ConflictException`.
```

The gate's own entry point, which states the membership CORRECTLY and so is the side the fix must follow — src/state.rs:3774-3778 and :3791-3798:

```
    /// The one place the configuration-change rule of this service lives, so the
    /// configuration writers whose own model declares `InvalidCampaignStateException` —
    /// `UpdateCampaignSource`, `UpdateCampaignSchedule`,
    /// `UpdateCampaignFlowAssociation`, the communication-limits, communication-time
    /// and entry-limits updates and their deletions — cannot disagree about it: the id is
```
```
    /// A writer of the campaign whose own model declares NO
    /// `InvalidCampaignStateException` is not one of those operations and does not come
    /// through here: `UpdateCampaignName`, `UpdateCampaignChannelSubtypeConfig` and
    /// `DeleteCampaignChannelSubtypeConfig` each declare only `ConflictException` and
    /// `ResourceNotFoundException` beside the service-common errors, so each resolves its
    /// campaign with [`Self::campaign_mut`] and writes in every state the store holds one
    /// in. The model is what decides the membership of this list, not whether an
    /// operation's name reads like a configuration change.
```

Test coverage that pins the CODE side (so the fix is doc-only) — tests/all/campaign_lifecycle_is_one_rule.rs:201-220, driving every one of the four actions from every state including the terminal `Stopped` and the clock's `Completed`:

```
                None => {
                    assert_eq!(
                        status, 409,
                        "case {case:?}: expected HTTP 409, got {status} {body}"
                    );
                    assert!(
                        error_code(&body).ends_with("ConflictException"),
                        "case {case:?}: expected ConflictException, got {}",
                        error_code(&body)
                    );
```

and tests/all/configuration_state_gate_membership.rs:278-289, whose own rows only ever assert `InvalidCampaignStateException` for the three CONFIGURATION writers in its table — never for an action operation, confirming the header's generalisation is the drifted copy.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:1368-1373: "Which operations this gate judges is a question about the MODEL — an operation is state-gated exactly where its own model declares that error".
2. Read tests/all/configuration_state_gate_membership.rs:10-15 for the same generalisation: "an operation refuses a terminal campaign with `InvalidCampaignStateException` exactly where its model declares that error".
3. Run `smithy_query(query="operation", operation="StartCampaign,PauseCampaign,ResumeCampaign,StopCampaign,PutOutboundRequestBatch,PutProfileOutboundRequestBatch")` over the crate's smithy-model: every one of the six declares `InvalidCampaignStateException` (HTTP 409).
4. Run `grep -n 'configurable_campaign(' src/ops/*.rs`: none of those six handlers appears — the lifecycle four call `act_on_campaign` (start_campaign.rs:193, pause_campaign.rs:193, resume_campaign.rs:198, stop_campaign.rs:195) and the two batches call `dialable_campaign` (put_outbound_request_batch.rs:242, put_profile_outbound_request_batch.rs:202). So the gate does not judge six of the operations whose model declares the error.
5. Read src/ops/start_campaign.rs:221-226 and src/ops/put_outbound_request_batch.rs:262-275: each answers `ConflictException` for a state refusal, never `InvalidCampaignStateException`.
6. Read src/state.rs:2378-2391: the crate states that a refusal of a campaign ACTION is answered "at HTTP 409 under the modelled `ConflictException`", so the behaviour is deliberate and the doc sentences are the drifted side.
7. Read src/state.rs:3774-3778 and :3791-3798: the gate's only entry point scopes the same rule to "the configuration writers whose own model declares `InvalidCampaignStateException`" and names nine of them, contradicting the unqualified sentence in step 1.
8. Run `cargo test -p service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2 campaign_lifecycle_is_one_rule`: it passes and asserts `ConflictException` (tests/all/campaign_lifecycle_is_one_rule.rs:206-210) for every action refused from a terminal state, confirming correcting the two sentences changes no response and no test.
