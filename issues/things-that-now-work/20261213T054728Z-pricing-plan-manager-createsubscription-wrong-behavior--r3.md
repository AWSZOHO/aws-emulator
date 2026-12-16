Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: cbb0afbef1293081d7e93d7919d48d03f8517c28

# A clientToken replay of CreateSubscription answers with the subscription as it stands NOW instead of the original response

_Filed: 2026-12-13T05:47:28Z_
_Operation: CreateSubscription | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `cbb0afbef1293081d7e93d7919d48d03f8517c28`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model states what a replayed `clientToken` on `CreateSubscription` is answered with: the ORIGINAL response. The handler instead re-reads the stored record and answers with the subscription as the store holds it at replay time, together with that record's current `ETag`. So after the minted subscription has moved on — an `UpdateSubscription` that changed the tier, an association/disassociation that changed `resourceArns`, a scheduled downgrade the clock applied — a verbatim retry of the minting request is served 200 with a DIFFERENT body and a different `eTag` than the call it retries, which is the one thing the member's doc says does not happen.

This crate already implements the other reading for every CHANGING operation: `mutation_idempotency` stores the answer (`AnsweredMutation.answered`, "the subscription as that call answered it — the answer a retry earns") and replays that, so a retry of `UpdateSubscription`/`CancelSubscription`/… is answered with what the first call produced. Only the create path stores the request without the answer (`MintedToken { arn, request }`) and therefore has nothing of the original response left to hand back.

## Evidence

Model (smithy_query doc, CreateSubscriptionInput$clientToken): "A unique, case-sensitive identifier that you provide to ensure that the request is handled only once. If you send the same request with the same client token, the API returns the original response without creating a duplicate subscription."

Handler, services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/ops/create_subscription.rs:435-440:
```
        // The subscription as the store holds it NOW: that is the subscription the token
        // minted, and its `ETag` is the one the caller's next call has to carry.
        crate::state::TokenReplay::Original(record) => Some(Ok(CreateSubscriptionOutput {
            subscription: record.to_subscription(),
            e_tag: record.etag(),
        })),
```

The same choice is restated in src/state/subscription_identity.rs:116-119: "it is answered with the subscription that token minted, as the store holds it now — the caller gets the subscription and the `ETag` it would read today, and no second subscription."

The sibling path in the SAME crate does the opposite, and names the difference explicitly — src/state/mutation_idempotency.rs:31-36: "Unlike a `CreateSubscription` replay, which answers with the subscription the token minted as the store holds it NOW ([`super::subscription_identity`]), a replayed change is answered with the record as the call that made it ANSWERED". Its store keeps the answer, src/state/mutation_idempotency.rs:120-125: "pub answered: SubscriptionRecord" / "The subscription as that call answered it — the answer a retry earns." The create store keeps only the request, src/state/subscription_identity.rs:104-110: "pub struct MintedToken { pub arn: String, pub request: MintedRequest }".

Test coverage pins the current behaviour (and is the reproduction): tests/all/client_token_request_identity.rs:142-165 reads the moved subscription back and then asserts `replay.body == current` and `replay.require_etag(label) == current_etag` — i.e. the replay answers today's state, not the response the minting call produced. Its rows include "an upgrade applied at once", "a resource associated" and "a scheduled downgrade the clock applied" (tests/all/client_token_request_identity.rs:87-123).

## Steps to Reproduce

1. CreateSubscription planFamily=CloudFront planTier=PRO resourceArns=[<distribution>, <web ACL>] approvalMode=IMMEDIATE clientToken=t-1 — note the response body and the ETag header.
2. UpdateSubscription arn=<minted arn> planTier=PREMIUM If-Match=<that ETag> — the tier moves and the revision/ETag advances.
3. Re-send the byte-identical CreateSubscription request from step 1 (same clientToken t-1).
4. Observed: 200 whose `subscription.planTier` is PREMIUM and whose ETag is the post-update one — src/ops/create_subscription.rs:437-439 reads the record as it stands now.
5. Modelled: "the API returns the original response" — the body and ETag the step-1 call produced, which is what the crate's own `AnsweredMutation` stores for every other operation carrying the member.
