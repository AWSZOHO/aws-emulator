Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 8dc9bd1a3bbe3c07ad5c1f35c7a200c2a4840b78

# PutOutboundRequestBatch's channel-not-configured check runs ahead of the clientToken lookup, so a repeated batch is answered InvalidInput while the campaign still holds the request under that token

_Filed: 2026-12-13T05:48:36Z_
_Operation: PutOutboundRequestBatch | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8dc9bd1a3bbe3c07ad5c1f35c7a200c2a4840b78`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PutOutboundRequestBatch`'s handler header states the idempotency rule without qualification: a `clientToken` whose request the campaign STILL HAS PENDING is answered with the id it was given then, and the only exception the header names is a token whose request has EXPIRED (an expired request is no longer in the buffer). The store states the same rule at the one place the token is resolved (`take_outbound_request`).

The handler's per-request walk, however, decides "the campaign is not configured for this channel" BEFORE it ever calls `take_outbound_request`, and on that branch it `continue`s with a `FailedRequest` carrying `InvalidInput`. The token is therefore never consulted on that branch. Because `UpdateCampaignChannelSubtypeConfig` is one of the three campaign writers this crate deliberately runs WITHOUT the configuration state gate (it resolves with `campaign_mut` and "writes in every state the store holds one in"), the channel a pending request was accepted for can be de-configured while the campaign is still `Running`. A byte-identical replay of the accepted batch is then reported as a per-request `InvalidInput` failure with no `id`, even though the request is still in the campaign's buffer under that exact `clientToken` and will still be dialled — the emulator both keeps the request and tells the caller its submission was invalid input.

The sibling batch handler does not do this: `PutProfileOutboundRequestBatch` goes straight from the shared `dialable_campaign` resolve into `take_profile_outbound_request`, so its token lookup is never shadowed by a pre-check, and it carries the identical unqualified idempotency sentence in its own header.

## Evidence

The rule the handler states for itself — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/put_outbound_request_batch.rs:23-27:

    //! anything else is taken under a minted `DialRequestId`. The call is idempotent, as
    //! the model's documentation says ("This API is idempotent"): a `clientToken` whose
    //! request the campaign still has pending is answered with the id it was given then,
    //! and stores nothing further — a token whose request has expired holds nothing, since
    //! an expired request is no longer in the campaign's buffer.

The same rule at the one place the token is resolved — src/state.rs:3785-3786:

    /// A `client_token` the campaign has already taken stores nothing and reports
    /// the id it was given then, which is what makes a repeated batch idempotent.

and the lookup itself, inside `take_outbound_request` — src/state.rs:3813-3815:

            if let Some(taken) = stored.outbound_requests.get(client_token) {
                return Some(OutboundRequestOutcome::Taken(taken.id.clone()));
            }

The code that short-circuits ahead of it — src/ops/put_outbound_request_batch.rs:285-297 (the `continue` is reached before `take_outbound_request` at :307):

            let channel_subtype =
                crate::state::requested_channel_subtype(&request.channel_subtype_parameters);
            ...
            if !configured.iter().any(|subtype| subtype == channel_subtype) {
                failed_requests.push(FailedRequest {
                    client_token: Some(request.client_token.clone()),
                    id: None,
                    failure_code: Some("InvalidInput".to_string()),
                });
                continue;
            }

What makes the path reachable while the campaign is `Running` — src/state.rs:3631-3638 (`configurable_campaign`'s own doc):

    /// A writer of the campaign whose own model declares NO
    /// `InvalidCampaignStateException` is not one of those operations and does not come
    /// through here: `UpdateCampaignName`, `UpdateCampaignChannelSubtypeConfig` and
    /// `DeleteCampaignChannelSubtypeConfig` ... each resolves its
    /// campaign with [`Self::campaign_mut`] and writes in every state the store holds one
    /// in.

and that writer doing exactly that — src/ops/update_campaign_channel_subtype_config.rs:239:

        let Some(campaign) = store.campaign_mut(&region, &input.id) else {

The sibling that does NOT shadow its token lookup — src/ops/put_profile_outbound_request_batch.rs:236-252 (the loop body's first statement is the store call) beside its identical claim at :19-22:

    //! optional here, so a request that carries none never expires. The call is idempotent,
    //! as the model's documentation says ("This API is idempotent"): a `clientToken` whose
    //! request the campaign still has pending is answered with the id it was given then,
    //! and stores nothing further.

Test coverage: `tests/all/outbound_batch_is_one_rule.rs` drives both batch operations' shared resolve/state gate and counts the buffer through `pending_outbound_requests`; `tests/all/buffered_requests_keep_what_was_submitted.rs:281` reads a buffered request's `channel_subtype()` back out of the store. Neither suite replays a batch across a `channelSubtypeConfig` change, so this interleaving is pinned in neither direction.

## Steps to Reproduce

1. Boot the emulator with this service mounted; register a Connect instance and onboard it (PUT /v2/connect-instance/{id}/onboarding with {"encryptionConfig":{"enabled":false}}).
2. PUT /v2/campaigns with a channelSubtypeConfig holding BOTH a telephony block and an sms block, then POST /v2/campaigns/{id}/start so the campaign is Running.
3. PUT /v2/campaigns/{id}/outbound-requests with one outboundRequests entry whose clientToken is "tok-1", a future expirationTime and channelSubtypeParameters={"telephony":{...}} — answered 200 with successfulRequests[0].id = <dial id> and failedRequests empty.
4. POST /v2/campaigns/{id}/channel-subtype-config with a channelSubtypeConfig holding the sms block ONLY — answered 200 (this operation models no InvalidCampaignStateException, so it is served while the campaign is Running).
5. Replay step 3 byte for byte (same clientToken "tok-1", same telephony parameters): the response now carries failedRequests[0] = {clientToken: "tok-1", failureCode: "InvalidInput"} with no id, instead of the id the first submission was given.
6. Confirm the request is still buffered under that token: the campaign's `outbound_requests` map still holds "tok-1" with its original DialRequestId (as `tests/all/buffered_requests_keep_what_was_submitted.rs` reads it), so the refusal describes a request the store still has pending.
