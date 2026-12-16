Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 1f5ab4e59a8989d7dbac808e1536533b7e40f3d3

# The domain-registry lookup runs before the clientToken idempotency index, so an identical retry is refused NoSuchDomainException instead of being replayed (and a changed-domain repeat is refused NoSuchDomainException instead of ConflictException)

_Filed: 2026-12-16T07:45:10Z_
_Operation: StartDomainExport | Class: error-response_

> _Note: this issue was identified against the code base at commit `1f5ab4e59a8989d7dbac808e1536533b7e40f3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartDomainExport` resolves `domainName` against the account's domain registry (`store.has_domain`) BEFORE it consults the idempotency index (`store.export_for_client_token`). Two documented outcomes of the `clientToken` contract are therefore preempted by a `NoSuchDomainException`:

1. An IDENTICAL retry inside the 8-hour window, made after the exported domain was removed by the 2009-04-15 `DeleteDomain` this same endpoint serves, never reaches the replay branch: `has_domain` is already false, so the retry answers 400 `NoSuchDomainException` where the first, identical call answered 200 with an `exportArn`. The model states that "multiple identical calls have the same effect as one single call" for the window's whole duration; here the second identical call has a completely different effect.

2. A repeat with the same token and a CHANGED `domainName` that the registry does not hold answers `NoSuchDomainException` rather than the `ConflictException` the member's own documentation names for "the same client token but a change in other parameters within the 8-hour idempotency window".

The handler's own comment immediately above the idempotency block promises exactly the behaviour the earlier lookup makes unreachable. The crate deliberately supports exports outliving their domain (`knows_domain`, `delete_domain`, `tests/all/exports_outlive_their_domain.rs`), so the state in step 1 is one the crate explicitly models — the record the replay would answer from is still stored and still reported by `GetExport`/`ListExports`, only the replay path cannot be reached.

## Evidence

MODEL (smithy_query(query="doc",shape="StartDomainExportRequest",member="clientToken")):
> "Providing a ClientToken makes the call to StartDomainExport API idempotent, meaning that multiple identical calls have the same effect as one single call. A client token is valid for 8 hours after the first request that uses it is completed. ... If you submit a request with the same client token but a change in other parameters within the 8-hour idempotency window, a ConflictException will be returned."

HANDLER — the registry lookup that runs FIRST, services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/start_domain_export.rs:284-294:
```
            if !store.has_domain(&input.domain_name) {
                audit(ctx, "refused-no-such-domain", None);
                return Err(StartDomainExportErrorModeled::NoSuchDomainException(
                    NoSuchDomainException {
                        message: crate::state::refusal_message::no_such_resource(
                            crate::state::refusal_message::DOMAIN_RESOURCE,
                        ),
                    },
                )
                .into());
            }
```
THE IDEMPOTENCY BLOCK IT PREEMPTS, same file:305-333 — its own comment states the rule the code above breaks:
```
            // Idempotency: inside the token's 8-hour window the same token names the same
            // export. Identical parameters replay that export's own `exportArn` and
            // `requestedAt`; changed parameters are the `ConflictException` the member's
            // documentation describes.
            if let Some(existing) = store.export_for_client_token(&client_token, now) {
```
THE STATE THE CRATE ITSELF CREATES — services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/simpledb_domains.rs:281-289:
```
    /// The domain and its items are ALL this removes: an export is a resource of its
    /// own, so the records of the exports that domain was exported by stay exactly as
    /// they were and keep being reported ...
    pub fn delete_domain(&mut self, domain_name: &str) -> bool {
        self.domains.remove(domain_name).is_some()
    }
```
and services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api/domains.rs:55-58: "The domain and its items are all that goes: the export records that name it are a separate resource and stay reportable ... while a further `StartDomainExport` of it is refused."

TEST COVERAGE — the replay test never deletes the domain between the two calls, services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/domain_export_lifecycle.rs:504-511:
```
async fn a_repeat_with_the_same_client_token_is_idempotent() {
    let router = emulator_with_domains(&start_case_domains());
    for (index, case) in start_cases().into_iter().enumerate() {
        let token = format!("token-{index}");
        let first = ok_call(&router, "StartDomainExport", &case.body(Some(&token))).await;
        let second = ok_call(&router, "StartDomainExport", &case.body(Some(&token))).await;
```
and the conflict test only ever names domains the registry holds, same file:547:
```
    let router = emulator_with_domains(&["conflicts", "other-domain"]);
```
so neither case in this issue is pinned by any test.

(Distinct from the open issue 20261207T043133Z-simpledbv2-startdomainexport-wrong-behavior, which is about `record_export_failure` being stamped without a status guard after the S3 write.)

## Steps to Reproduce

1. Start the emulator and create a SimpleDB domain on the sdb endpoint: POST / with `Action=CreateDomain&Version=2009-04-15&DomainName=orders`.
2. POST /v2/StartDomainExport with `{"clientToken":"tok-1","domainName":"orders","s3Bucket":"exports-bucket"}` — observe 200 with an `exportArn` and `requestedAt`.
3. Delete the domain: POST / with `Action=DeleteDomain&Version=2009-04-15&DomainName=orders`.
4. Confirm the export record is still there: POST /v2/ListExports with `{}` (the summary for `orders` is still reported) and POST /v2/GetExport with the ARN from step 2.
5. Re-send the EXACT request from step 2 (same `clientToken`, same parameters, well inside the 8-hour window).
6. Observe 400 `NoSuchDomainException` instead of the replay of step 2's `exportArn`/`requestedAt`, although the model says multiple identical calls have the same effect as one single call.
7. Second symptom: with only `conflicts` in the registry, POST /v2/StartDomainExport with `{"clientToken":"tok-2","domainName":"conflicts","s3Bucket":"b1"}`, then repeat with the same `clientToken` but `"domainName":"never-created"`; observe 400 `NoSuchDomainException` instead of the documented `ConflictException`.
