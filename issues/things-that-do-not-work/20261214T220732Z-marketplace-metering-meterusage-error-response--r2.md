Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: e80da108b9e23d77c3c60f86b64a0c3c76ab1bca

# A ClientToken retry is compared with its Timestamp rounded down to the hour, in the one regime the model says the Timestamp is not rounded — so a re-stamped retry replays 200 instead of IdempotencyConflictException

_Filed: 2026-12-14T22:07:32Z_
_Operation: MeterUsage | Class: error-response_

> _Note: this issue was identified against the code base at commit `e80da108b9e23d77c3c60f86b64a0c3c76ab1bca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MeterUsage` compares a reused `ClientToken` against `meter_usage_fingerprint`, which hashes `hour_bucket(timestamp_secs)` rather than the reported instant. That fingerprint is computed and compared ONLY on the path that carries a `ClientToken` (`state.idempotency`), i.e. exactly the regime for which the model states that the `Timestamp` is NOT rounded down to the hour. The consequence is that a retry presenting the same `ClientToken` with a DIFFERENT `Timestamp` parameter — any other second of the same wall-clock hour — is treated as the same request: the handler returns HTTP 200 with the record id stored for the first report, instead of the `IdempotencyConflictException` (HTTP 409) that `MeterUsageRequest$ClientToken` documents for a retry "with different parameters", and the usage reported at the new instant is never recorded.

The crate justifies the rounding by citing "For requests that are identical after the Timestamp is rounded down, the API is idempotent and returns the metering record ID" — but that sentence belongs to the OTHER regime, the non-AgentCore bullet that applies when no `ClientToken` is sent and where the hour index (`state.dedup_index`) is what de-duplicates. The bullet that governs the `ClientToken` regime says the opposite about the same parameter. So the handler imports regime A's normalisation into regime B's comparison, which is the one place the model rules it out.

The handler's own module doc recognises both regimes and even quotes the contradicting sentence ("The Timestamp request parameter is not rounded down to the hour and is not used for duplicate validation") before asserting that the hour "remains the only form a reported instant is COMPARED in" — the assertion this finding is about.

## Evidence

Smithy, the regime the `ClientToken` selects — `smithy_query(query="doc", shape="MeterUsage")`:
"For **Amazon Bedrock AgentCore Runtime** deployments, you can report usage multiple times per hour for the same dimension. You do not need to aggregate metering records by the hour. You must include an idempotency token in the `ClientToken` request parameter. ... **The `Timestamp` request parameter is not rounded down to the hour and is not used for duplicate validation.** Requests with duplicate `Timestamps` are aggregated as long as the `ClientToken` is unique."

Smithy, what a retry that changes a parameter is owed — `smithy_query(query="doc", shape="MeterUsageRequest", member="ClientToken")`:
"Passing the same value to a later call to an operation requires that you also pass the same value for all other parameters. ... If you retry the operation with the same `ClientToken`, but with different parameters, the retry fails with an `IdempotencyConflictException` error."

The comparison rounds that parameter down — services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state.rs:596-612:
```
pub fn meter_usage_fingerprint(
    product_code: &str,
    dimension: &str,
    timestamp_secs: i64,
    quantity: Quantity,
    allocations: &[UsageAllocation],
) -> u64 {
    let mut hasher = DefaultHasher::new();
    product_code.hash(&mut hasher);
    dimension.hash(&mut hasher);
    hour_bucket(timestamp_secs).hash(&mut hasher);
```
and its doc cites the OTHER regime's sentence as the reason — src/state.rs:583-587:
```
/// * the reported instant counts as the hour it falls in ([`hour_bucket`]) — "For
///   requests that are identical after the Timestamp is rounded down, the API is
///   idempotent and returns the metering record ID" is the model's one statement of what
///   makes two of this operation's requests identical, and the raw second it arrived as
///   is compared by no rule the operation states;
```

That fingerprint is used ONLY where a `ClientToken` is present — src/ops/meter_usage.rs:402-427:
```
        let fingerprint = crate::state::meter_usage_fingerprint(
            &input.product_code,
            &input.usage_dimension,
            timestamp_secs,
            quantity,
            &allocations,
        );
        if let Some(entry) = input
            .client_token
            .as_deref()
            .and_then(|token| state.idempotency.get(token))
        {
            if entry.request_fingerprint != fingerprint {
                return Err(MeterUsageErrorModeled::IdempotencyConflictException(
...
            return Ok(MeterUsageOutput {
                metering_record_id: Some(entry.metering_record_id.clone()),
            });
```

The handler quotes the contradicting sentence itself before overriding it — src/ops/meter_usage.rs:17-24:
```
//!   * WITH one, that token is the whole of the duplicate validation: "The Timestamp
//!     request parameter is not rounded down to the hour and is not used for duplicate
//!     validation. Requests with duplicate Timestamps are aggregated as long as the
//!     ClientToken is unique." ... It remains the only form a reported instant is
//!     COMPARED in, because identity between a token's request and a retry of it is what
//!     the operation states it to be (see the `ClientToken` bullet below).
```

Test coverage: the lenient answer is pinned, with that same reason, by tests/all/metering_loop/client_token_regimes.rs:302-309 (`case: "the instant re-stamped later in the hour it reported"`, `patch: json!({"Timestamp": hour_start + 3_000})`, `conflicts: false`), :310-326 (re-stamped at the first and last second of the hour, `conflicts: false`) and :550-555 (`"another instant in the same hour"`, `"replays"`). No test exercises a re-stamped retry against the `ClientToken` bullet's own requirement that "all other parameters" be the same value.

## Steps to Reproduce

1. Seed the engine as tests/all/metering_loop.rs::seeded does (product PRODUCT published with dimension "Users", the caller account entitled).
2. POST / with `X-Amz-Target: AWSMPMeteringService.MeterUsage`, presenting a security token, body {"ProductCode": "<PRODUCT>", "UsageDimension": "Users", "UsageQuantity": 10, "Timestamp": <hour_start + 120>, "ClientToken": "3f9ab1c4-0000-4000-8000-000000000000"} — observe HTTP 200 with MeteringRecordId R1 and one record in the ledger.
3. Retry with the SAME ClientToken but a different Timestamp parameter in the same hour: {"ProductCode": "<PRODUCT>", "UsageDimension": "Users", "UsageQuantity": 10, "Timestamp": <hour_start + 3000>, "ClientToken": "3f9ab1c4-0000-4000-8000-000000000000"}.
4. Observe HTTP 200 replaying R1 and still one stored record, although the retry passed a different value for the `Timestamp` parameter — `MeterUsageRequest$ClientToken` documents HTTP 409 `IdempotencyConflictException` for that retry, and the operation doc states that in the `ClientToken` regime the `Timestamp` "is not rounded down to the hour".
5. Confirm the rounding is what decided it: repeat step 3 with <hour_start + 3600> (one second past the hour) and observe the 409 the same change inside the hour did not produce.
