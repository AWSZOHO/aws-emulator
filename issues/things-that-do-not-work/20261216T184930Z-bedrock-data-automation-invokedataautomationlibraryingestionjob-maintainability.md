Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: 8b8c3b2c0b63e2e3c92cdfb0a88ec4900116f85f

# The "does the object store hold this written location's bucket" question is implemented twice in this crate

_Filed: 2026-12-16T18:49:30Z_
_Operation: InvokeDataAutomationLibraryIngestionJob | Class: maintainability_

> _Note: this issue was identified against the code base at commit `8b8c3b2c0b63e2e3c92cdfb0a88ec4900116f85f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate asks one question — whether Amazon S3 holds the bucket of an `s3://` location a job WRITES into — in two places. `crate::state::s3_location::location_is_absent` delegates it to `::service_common::s3_uri::bucket_is_absent`, which its own doc calls "the tree's one reading of it" (and which goes through `service_common::s3_client::bucket_is_absent_over`, "so the two cannot disagree about which answer means the bucket is not there"); `InvokeBlueprintOptimizationAsync` asks it that way. `crate::state::ingestion_locations` hand-rolls the same question for the ingestion submission's `outputConfiguration.s3Uri`: its own `bucket_of` URI split, its own `head_bucket()` call, and its own `bucket_reported_absent` classifier over `HeadBucketError::is_not_found`.

That is the same rule in two copies inside one crate, and the two classify an S3 answer differently (`is_not_found` on the typed error versus `s3_object_read::answered_refusal(..) == Absent`), so they can drift on which answers ground a refusal. The ingestion module's own header already points at the single home for the READ half (`super::s3_location::object_is_absent`) while the WRITE half bypasses `super::s3_location::location_is_absent`, which sits in the same crate and answers exactly it.

The fix is a substitution — `SubmittedLocation::Written(s3_uri) => super::s3_location::location_is_absent(callback, region, s3_uri).await` — which leaves every response unchanged: the member carries the modelled `S3Uri` `@pattern`, so the `bucket_of(..) == None` branch the two spell differently is unreachable from the wire, and the region handed in is already a region label (`crate::state::request_region`).

## Evidence

The single home, in this crate — `services/service-com-amazonaws-bedrockdataautomation-amazonbedrockkeystonebuildtimeservice/src/state/s3_location.rs:68-79`:
```
/// Whether the PLACE `s3_uri` names is one nothing holds — what a member the job WRITES
/// asks of its location, since the object under it is not there yet, so its bucket is what
/// has to be.
pub async fn location_is_absent(... s3_uri: &str) -> bool {
    ::service_common::s3_uri::bucket_is_absent(callback, region, s3_uri).await
}
```
and `services/common/src/s3_client.rs:73-93`:
```
/// [`bucket_is_absent`] for a caller that holds the in-process transport ITSELF ... — the `s3://` URI form ([`crate::s3_uri::bucket_is_absent`]) among them,
/// so the two cannot disagree about which answer means the bucket is not there.
pub async fn bucket_is_absent_over(...) -> bool {
```

The second copy — `src/state/ingestion_locations.rs:104-107` and `:122-173`:
```
            SubmittedLocation::Written(s3_uri) => match bucket_of(s3_uri) {
                Some(bucket) => bucket_absent(callback, region, bucket).await,
                None => false,
            },
...
pub fn bucket_of(s3_uri: &str) -> Option<&str> {
    let rest = s3_uri.trim().strip_prefix("s3://")?;
...
async fn bucket_absent(callback: &EmbeddedEmulator, region: &str, bucket: &str) -> bool {
    let answer = ::service_common::s3_client::s3_client(callback, region)
        .head_bucket()
...
        Err(error) if bucket_reported_absent(&error) => true,
...
fn bucket_reported_absent(...) -> bool {
    error.as_service_error().is_some_and(::aws_sdk_s3::operation::head_bucket::HeadBucketError::is_not_found)
```
while the same module's header already routes the READ half through the single home — `src/state/ingestion_locations.rs:30-31`:
```
//! value reaches it only as a bucket name. The read member's is the tree's one reading of
//! whether an object is there ([`super::s3_location::object_is_absent`]), over that same hop.
```

Test coverage that must stay green and unchanged: `tests/all/ingestion_submission_consistency.rs:319` (`a_submission_is_accepted_only_for_locations_the_object_store_holds`), `:434` (`nothing_is_refused_when_no_object_store_answers`), `:480` (`naming_no_input_source_keeps_its_own_sentence`), `:522` (`a_refused_submission_consumes_no_idempotency_token`), and `tests/all/s3_uri_validation.rs:450`/`:523` for the optimization side that already uses the single home.

## Steps to Reproduce

1. Read `src/state/s3_location.rs:68-79`: the write-location question is delegated to `service_common::s3_uri::bucket_is_absent`, the tree's one reading.
2. Read `src/state/ingestion_locations.rs:104-173`: the same question for `outputConfiguration.s3Uri` is re-implemented with a local `bucket_of`, a local `head_bucket()` call and a local `bucket_reported_absent` classifier.
3. Note the two classify an S3 failure by different rules (`HeadBucketError::is_not_found` vs `s3_object_read::answered_refusal(..) == Absent`), so a change to one does not reach the other.
