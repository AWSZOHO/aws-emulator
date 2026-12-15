Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 41cd5b64a3e103946c3c63158f1a826c28cd9d46

# A MeterUsage retry whose ClientToken the ledger forgot is metered a SECOND time, contradicting the store's own stated eviction fallback

_Filed: 2026-12-13T06:27:03Z_
_Operation: MeterUsage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `41cd5b64a3e103946c3c63158f1a826c28cd9d46`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MeterUsage` has two de-duplication paths over one ledger: the `ClientToken` ledger (`state.idempotency`) and the hour index (`state.dedup_index`). The crate documents what happens when the token ledger forgets a token — the store's own comment on the token cap states that the retry is "metered afresh, which the de-duplication index still answers with the already-stored record id", i.e. the hour index is the fallback that keeps one hour's usage from being metered twice.

The handler makes that fallback unreachable. The hour index is consulted ONLY when the request carries no `ClientToken` at all: `let already_metered = if input.client_token.is_some() { None } else { state.dedup_entry(..) }`. So a request carrying a token the ledger no longer holds (because `BoundedMap::record` evicted it as the oldest of `MAX_IDEMPOTENCY_TOKENS` entries) takes the `None` branch, mints a fresh `MeteringRecordId` and appends a SECOND `MeteringRecord` for the same (product, customer, dimension, hour, quantity) usage — exactly the double-metering the quoted comment says the index prevents. Nothing in the crate reconciles the two statements: either the comment describes a fallback the handler must take, or the comment is describing behaviour that does not exist, and the ledger silently holds two records for one reported usage.

The ledger is the thing both metering operations compute their answers from (`BatchMeterUsage` de-duplicates against the same index), so the duplicate record is observable afterwards: the hour's index entry is overwritten by the second record, so a later token-less report of the ORIGINAL quantity replays the second record's id instead of the first's.

## Evidence

The crate states the fallback — services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state.rs:276-283:
```
/// The most `ClientToken` -> record entries this emulator remembers.
///
/// CHOSEN, not cited. Tokens are caller-supplied (`ClientToken`, len 1..64), so this
/// map is caller-driven growth holding no resource of its own; past this many live
/// entries the oldest is evicted. An evicted token is indistinguishable from one
/// whose idempotency window has passed: the next call carrying it is metered afresh,
/// which the de-duplication index still answers with the already-stored record id.
pub const MAX_IDEMPOTENCY_TOKENS: usize = 1024;
```

The handler makes that index unreachable for ANY call carrying a token — src/ops/meter_usage.rs:444-458:
```
        let already_metered = if input.client_token.is_some() {
            None
        } else {
            state
                .dedup_entry(
                    &input.product_code,
                    "",
                    caller,
                    &input.usage_dimension,
                    timestamp_secs,
                )
                .cloned()
        };
```
and the `None` arm writes a new record rather than replaying one — src/ops/meter_usage.rs:472-489:
```
            None => {
                let metering_record_id = state.mint_metering_record_id();
                state.record_usage(crate::state::MeteringRecord {
                    metering_record_id: metering_record_id.clone(),
                    ...
```

The eviction that reaches this state is real and already exercised — src/state.rs:328-337 (`BoundedMap::record`: `while self.oldest_first.len() > CAP { ... self.by_key.remove(&evicted) }`), pinned by tests/all/metering_loop.rs:394-413:
```
    for index in 0..=MAX_IDEMPOTENCY_TOKENS {
        ...
    assert!(
        state.idempotency.get("token-00000000").is_none(),
        "case oldest token: past the cap the oldest entry is evicted"
    );
```

Test coverage of the consequence: none. `caller_driven_stores_are_bounded` (tests/all/metering_loop.rs:388) asserts only that the entry is gone, never what the next call carrying that token answers; `a_reused_client_token_is_judged_against_the_usage_it_stands_for` (tests/all/metering_loop/client_token_regimes.rs:270) only retries tokens that are still remembered; `a_report_carrying_no_client_token_is_still_one_per_hour` (client_token_regimes.rs:215) exercises the index only for requests that carry NO token, which is the one path the handler still routes to it.

## Steps to Reproduce

1. Seed the engine as tests/all/metering_loop.rs::seeded does (a published product with dimension "Users" and the caller account entitled).
2. POST / with X-Amz-Target: AWSMPMeteringService.MeterUsage, presenting a security token, body {"ProductCode": "<PRODUCT>", "UsageDimension": "Users", "UsageQuantity": 9, "Timestamp": <an instant inside the six-hour window>, "ClientToken": "token-A"}. Observe HTTP 200 and MeteringRecordId R1; ledger_len == 1.
3. Make the token ledger forget "token-A" the way src/state.rs:328-337 does: record MAX_IDEMPOTENCY_TOKENS further distinct tokens (over HTTP, or directly through state.idempotency.record as tests/all/metering_loop.rs:394-403 does).
4. Retry the IDENTICAL request from step 2, same "token-A", same product, dimension, timestamp and quantity.
5. Observe HTTP 200 with a NEW MeteringRecordId R2 != R1 and ledger_len == 2: the same reported usage is now metered twice, where src/state.rs:281-282 states "the de-duplication index still answers with the already-stored record id". src/ops/meter_usage.rs:444-446 is why the index was never consulted.
6. Confirm the index was repointed rather than preserved: send the same report with NO ClientToken at all — it now replays R2, the record written by the forgotten-token retry, instead of R1.
