Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 613bf6cc2f7fa9bfc0b7728a7085ee8d8d1904ef

# A SendDataIntegrationEvent clientToken never expires, so a token replayed long past the 8 hours its own member documents still replays the first event instead of recording a new one

_Filed: 2026-12-16T07:00:47Z_
_Operation: SendDataIntegrationEvent | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `613bf6cc2f7fa9bfc0b7728a7085ee8d8d1904ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SendDataIntegrationEvent$clientToken` documents a LIFETIME for the token: it "is active for 8 hours, and within its lifetime, it ensures the request completes only once upon retry with same client token". The handler implements the "only once" half and ignores the "for 8 hours" half: it stores `(instanceId, clientToken) -> eventKey` in `store.event_idempotency` with no instant beside it, and the lookup on a later send is a bare map hit with no clock involved. Nothing in the crate ever expires such an entry — the only removal is `drop_instance_events`, i.e. the instance going away — so a send carrying a token first used days earlier is still answered with the FIRST event's `eventId` and records no second event, although by the member's own text that token stopped being active after 8 hours and the retry should have been taken as a fresh send.

The crate already has the machinery for exactly this shape of rule: `materialize_due_transitions` is the crate's single site for "the transition the clock owed at `now`", and it carries three due transitions (instance activation, instance removal, flow-run settlement), each driven off a stored due-instant on the record. A token lifetime is the same kind of clock-owed fact, and it is the one documented span of this service that nothing in the crate materialises. No comment, constant or test in this crate states a reason for keeping a token active forever: a repo-wide search for the span finds the number only in the generated model-contract header of this very handler.

Symptom for a client: a caller that reuses a token value (for example a fixed token in a scripted retry wrapper) past the documented window silently gets the old `eventId` back and its new payload is dropped, with a 200 claiming the send succeeded.

## Evidence

The model sentence, quoted by the handler's own generated contract header, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/send_data_integration_event.rs:79-82:
```
//! * `clientToken` (ClientToken, len 33..126, @idempotencyToken) — The idempotent client
//!   token. The token is active for 8 hours, and within its lifetime, it ensures the request
//!   completes only once upon retry with same client token. If omitted, the AWS SDK generates
//!   a unique value so that AWS SDK can safely retry the request upon network errors.
```
(the same sentence from `smithy_query(query="doc", shape="SendDataIntegrationEventRequest", member="clientToken")`).

The replay, with no clock consulted, src/ops/send_data_integration_event.rs:271-289:
```
        // A replayed `clientToken` answers with the event the first call recorded: the
        // operation is `@idempotent` and its token is an `@idempotencyToken`, so a retry
        // must not record a second event. ...
        if let Some(token) = input.client_token.as_deref() {
            if let Some(recorded) = store
                .event_idempotency
                .get(&crate::state::event_idempotency_key(
                    &input.instance_id,
                    token,
                ))
                .and_then(|key| store.events.get(key))
            {
                return Ok(SendDataIntegrationEventOutput {
                    event_id: recorded.event_id.clone(),
                });
            }
        }
```
and the write, which stores no instant, src/ops/send_data_integration_event.rs:415-420:
```
        if let Some(token) = input.client_token {
            store.event_idempotency.insert(
                crate::state::event_idempotency_key(&input.instance_id, &token),
                key,
            );
        }
```

The table itself, which records only the mapping, src/state.rs:1783-1794 — "`(instanceId, clientToken)` -> the event that token recorded, so a replayed `SendDataIntegrationEvent` ... answers with the event the first call recorded instead of recording a second one" — with `pub event_idempotency: HashMap<EventIdempotencyKey, DataIntegrationEventKey>` and no due-instant member.

The only removal, src/state.rs:2229-2236 (`drop_instance_events`):
```
        // The idempotency tokens that named this instance's events go with them, so a
        // replayed send cannot be answered with an event the store no longer holds.
        self.event_idempotency
            .retain(|(instance, _), _| instance != instance_id);
```

The crate's own site for clock-owed transitions, which does NOT include this one, src/state.rs:1824-1848: "Materialise every state transition the clock already owes at `now`. ... Three transitions are owed: `Initializing` -> `Active` ...; the REMOVAL of an instance whose deletion was accepted ...; the SETTLEMENT of a flow run that is still in progress ...".

Nothing in the crate justifies the divergence: `grep -n "8 hours|token is active|IDEMPOTENCY_TOKEN_LIFETIME"` over the whole crate matches only send_data_integration_event.rs:80 (the doc above) and the model JSON. Test coverage: `tests/all/data_integration_event_sends.rs:18` pins only that "the operation is `@idempotent` with an `@idempotencyToken`, so a replayed" token replays; `tests/all/flow_dataset_load_runs.rs:537` pins that a replay begins no further flow run. No test exercises a token past any lifetime, so nothing pins the current unlimited validity.

## Steps to Reproduce

1. POST /api/instance, then poll GET /api/instance/{instanceId} until `state` is `Active`.
2. POST /api-data/data-integration/instance/{instanceId}/data-integration-events with {"eventType":"scn.data.forecast","eventGroupId":"g1","data":"{\"a\":1}","clientToken":"<33+ character token>"} — 200, note the returned `eventId`.
3. Advance the emulator's clock (or wait) past the 8 hours the `clientToken` member documents as the token's active lifetime.
4. POST the same URI again with the SAME `clientToken` and a different `data` payload — the response is still the first call's `eventId`, GET /api-data/data-integration/instance/{instanceId}/data-integration-events still reports exactly one event, and the second payload was dropped, although the token the request presented had stopped being active.
