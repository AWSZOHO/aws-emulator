Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 8c60995c426bc470ec18e125fbabb497758bf23a

# PutProfileOutboundRequestBatch's header lists a per-operation not-found wording that the crate centralizes, contradicting its own body comment

_Filed: 2026-12-16T16:36:38Z_
_Operation: PutProfileOutboundRequestBatch | Class: maintainability_

> _Note: this issue was identified against the code base at commit `8c60995c426bc470ec18e125fbabb497758bf23a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The module header of `put_profile_outbound_request_batch.rs` enumerates exactly how the two batch operations differ, and names the wording of their not-found refusal as one of those differences. They do not differ there: both map `DialRejected::NotFound` through the ONE sentence `DialRejected::message()` returns (`campaign_absent_message(id)`), which is what the same file's own body comment says 190 lines further down ("the two batch operations report an absent campaign alike") and what `state.rs` states for the type ("which both batch operations answer with").

The sibling header in `put_outbound_request_batch.rs` carries the same stale framing ("its own recorded not-found wording"). The claim is not a wording preference: it tells the next maintainer that a per-operation sentence is intended on this arm, which is precisely the drift `DialRejected::message` exists to prevent — the same defect class as the already-fixed `state.rs` refusal-text doc issue (20261125T195547Z, "state.rs's refusal-text docs name the wrong operations for three of the instance-scoped 404 sentences").

Scope of the fix: the two handler module headers only. No response, no sentence and no test changes — `tests/all/outbound_batch_is_one_rule.rs` already drives both operations' 404 through one `not_found_message` function and must keep passing byte for byte.

## Evidence

The claim — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/put_profile_outbound_request_batch.rs:9-12:

    //! `PutOutboundRequestBatch` applies to a dial batch, and both are decided once on the
    //! store (`dialable_campaign`) rather than in either handler; the two differ only in
    //! which buffer they write, in the per-request failure catalog they report through, and
    //! in how each words its not-found refusal.

The same file's body comment, over the code that actually words it — put_profile_outbound_request_batch.rs:197-200:

    // disagree about which campaign reaches out. What is this operation's own is
    // the mapping below to the error variants its model declares; the not-found
    // sentence is the shared one the plane that ACTS on a campaign states, so the two
    // batch operations report an absent campaign alike.

and the code under it hands the shared sentence straight through — put_profile_outbound_request_batch.rs:209-216:

    crate::state::DialRejected::NotFound { .. } => {
        PutProfileOutboundRequestBatchErrorModeled::ResourceNotFoundException(
            ResourceNotFoundException {
                message: rejected.message(),

with the dial batch doing the identical thing — put_outbound_request_batch.rs:251-258:

    crate::state::DialRejected::NotFound { .. } => {
        PutOutboundRequestBatchErrorModeled::ResourceNotFoundException(
            ResourceNotFoundException {
                message: rejected.message(),

The one sentence both get — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:3393-3397 and 3415-3419:

    /// [`Self::message`] carries the sentence the refusal is worded with, so both batch
    /// operations refuse alike while each maps the rejection to the error variant its own
    /// model declares and keeps its own per-request failure catalog. A campaign the region
    /// does not hold is reported absent by the sentence the plane that ACTS on a campaign
    /// states ([`campaign_absent_message`]), which both batch operations answer with.

    pub fn message(&self) -> String {
        match self {
            Self::NotFound { id } => campaign_absent_message(id),

The sibling header carrying the same stale framing — put_outbound_request_batch.rs:9-12:

    //! store's own decision (`dialable_campaign`), shared with
    //! `PutProfileOutboundRequestBatch`, so this handler keeps only the mapping to the error
    //! variants its model declares, its own recorded not-found wording and its own
    //! per-request failure catalog.

Test coverage that must stay unchanged — tests/all/outbound_batch_is_one_rule.rs:16-18, :100, :108 and :113-118:

    //! * an id the request's region holds no campaign under is HTTP 404
    //!   `ResourceNotFoundException` from either operation, with the one sentence the plane
    //!   that ACTS on a campaign states about an absent one, naming the campaign asked for.

        not_found_message: batch_not_found_message,   // PutOutboundRequestBatch
        not_found_message: batch_not_found_message,   // PutProfileOutboundRequestBatch

    /// The not-found sentence both batch operations answer with, which names the campaign
    /// the caller asked for: the one the plane that ACTS on a campaign states, so neither
    /// batch can word it differently from the lifecycle calls beside it.
    fn batch_not_found_message(id: &str) -> String {
        campaign_absent_message(id)
    }

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/put_profile_outbound_request_batch.rs:9-12: the header says the two batch operations "differ only in which buffer they write, in the per-request failure catalog they report through, and in how each words its not-found refusal".
2. Read the same file at :197-200 and :209-216: the not-found arm hands back `rejected.message()` and the comment above it says "the not-found sentence is the shared one ... so the two batch operations report an absent campaign alike".
3. Read src/ops/put_outbound_request_batch.rs:251-258: the dial batch's not-found arm hands back the same `rejected.message()`.
4. Read src/state.rs:3415-3419: `DialRejected::message()` answers `campaign_absent_message(id)` for `NotFound`, with no per-operation branch, and src/state.rs:3393-3397 states it is the sentence "which both batch operations answer with".
5. Conclude that the header's third listed difference does not exist: there is one not-found sentence for both operations, so the header contradicts the code beneath it, the type's own documentation and tests/all/outbound_batch_is_one_rule.rs:113-118.
