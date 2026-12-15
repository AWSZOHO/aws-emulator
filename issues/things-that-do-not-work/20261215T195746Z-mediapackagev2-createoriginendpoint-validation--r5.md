Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: 7a00c922e84daa8c1488fc4d4ad88df042b6bcf6

# A DASH manifest's UtcTiming, PeriodTriggers and MinUpdatePeriodSeconds are stored unvalidated, although the model names a ValidationExceptionType for each combination

_Filed: 2026-12-15T19:57:46Z_
_Operation: CreateOriginEndpoint | Class: validation_

> _Note: this issue was identified against the code base at commit `7a00c922e84daa8c1488fc4d4ad88df042b6bcf6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::manifest_dash` is the crate's declared home for "What a submitted DASH manifest configuration is judged against before an origin endpoint is stored with it", and it implements two members of that class (`DvbSettings` against the manifest's profile list, `AvailabilityStartTimeConfiguration` against the granularity and range its doc states). Three further DASH members named by the SAME model enum are not judged at all — they are copied verbatim from the request into the stored record:

1. `UtcTiming`. `DashUtcTimingMode` admits `HTTP_HEAD | HTTP_ISO | HTTP_XSDATE | UTC_DIRECT`, and the model declares `DIRECT_MODE_WITH_TIMING_SOURCE` and `TIMING_SOURCE_MISSING` — the two ways a mode and a `TimingSource` can disagree. The crate raises neither: a manifest with `TimingMode=UTC_DIRECT` plus a `TimingSource`, and one with `TimingMode=HTTP_ISO` and no `TimingSource`, are both stored and reported back.

2. `PeriodTriggers`. `DashPeriodTrigger` admits `AVAILS | DRM_KEY_ROTATION | SOURCE_CHANGES | SOURCE_DISRUPTIONS | NONE`, and the model declares `PERIOD_TRIGGERS_NONE_SPECIFIED_WITH_ADDITIONAL_VALUES` — a list naming `NONE` together with another trigger. The crate stores `["NONE","AVAILS"]` unchanged.

3. `MinUpdatePeriodSeconds`. The model declares `UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION`, i.e. the member is judged against the endpoint's segment target duration. The crate already materialises that duration once per write and judges another per-manifest member against it (`start_tag_time_offset_violation(materialized_segment_duration_seconds(...), ...)`), and judges a filter's time delay against the window the same write materialises — but `MinUpdatePeriodSeconds` is never compared with anything, so a DASH manifest asking a player to refetch every 1 s on an endpoint whose segments are 30 s long is accepted.

None of these four discriminators appears anywhere in the crate outside the generated list of the enum's wire values, so the endpoint is stored with a DASH configuration the service it emulates declares a refusal for, and every later read reports it back.

## Evidence

Smithy, `smithy_query(query="shape", shape="ValidationExceptionType")` — the enum declares, among its values: "PERIOD_TRIGGERS_NONE_SPECIFIED_WITH_ADDITIONAL_VALUES", "UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION", "DIRECT_MODE_WITH_TIMING_SOURCE", "TIMING_SOURCE_MISSING".

Smithy, `DashUtcTimingMode`: {"type": "enum", "values": ["HTTP_HEAD", "HTTP_ISO", "HTTP_XSDATE", "UTC_DIRECT"]} — so `UTC_DIRECT` is the "DIRECT" mode the first discriminator names, and the HTTP_* modes are the ones a `TimingSource` can be missing for.

Smithy, `DashPeriodTrigger`: {"type": "enum", "values": ["AVAILS", "DRM_KEY_ROTATION", "SOURCE_CHANGES", "SOURCE_DISRUPTIONS", "NONE"]}, and `CreateDashManifestConfiguration$PeriodTriggers` doc: "Leave this value empty to indicate that the manifest is contained all in one period."

The handler side — a verbatim passthrough, services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state.rs:3245,3249,3252 inside `stored_dash_manifest`:
```
        min_update_period_seconds: submitted.min_update_period_seconds,
...
        period_triggers: submitted.period_triggers,
...
        utc_timing: submitted.utc_timing,
```

The sibling rules of the SAME class, in the module whose own header says it owns them — services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state/manifest_dash.rs:3-15: "//! What a submitted DASH manifest configuration is judged against before an origin endpoint //! is stored with it: the members that only a DVB-DASH manifest carries against the //! manifest's own profile list, and the fixed `availabilityStartTime` against the //! granularity and the range that member's own doc states. ... so //! both are the handler's to read, and the model names a `ValidationExceptionType` for the //! first. Both writers of an endpoint's manifest set (`CreateOriginEndpoint` and //! `UpdateOriginEndpoint`) read this one reading".

Those siblings are invoked, and nothing else is — services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/ops/create_origin_endpoint.rs:450-459:
```
        let submitted_dash = crate::state::submitted_dash_manifests(input.dash_manifests.as_deref());
        if let Some(rejection) = crate::state::dash_dvb_profile_violation(&submitted_dash) {
            return Err(CreateOriginEndpointErrorModeled::ValidationException(rejection).into());
        }
        if let Some(rejection) = crate::state::dash_availability_start_time_violation(
            crate::state::now(),
            &submitted_dash,
        ) {
            return Err(CreateOriginEndpointErrorModeled::ValidationException(rejection).into());
        }
```

The crate already judges a per-manifest member against the segment duration THIS write materialises — services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/ops/create_origin_endpoint.rs:588-593:
```
        if let Some(rejection) = crate::state::start_tag_time_offset_violation(
            crate::state::materialized_segment_duration_seconds(input.segment.as_ref()),
            &submitted_start_tags,
        ) {
```
and state.rs:2286-2289 states that is the ONE reading of that duration: "/// The ONE reading of that duration: [`materialized_segment`] stores it, and the rules /// that judge a submitted member against the duration the SAME write materialises /// ([`start_tag_time_offset_violation`]) read it from here, so a refused value and a /// stored one can never disagree about what the endpoint's segment duration is." `MinUpdatePeriodSeconds` is the member that reading is never applied to.

Absence proof: `grep -n 'PERIOD_TRIGGERS_NONE_SPECIFIED_WITH_ADDITIONAL_VALUES|UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION|DIRECT_MODE_WITH_TIMING_SOURCE|TIMING_SOURCE_MISSING'` over `src/` matches only services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/ops/types/shared_types.rs:592 (`VALIDATION_EXCEPTION_TYPE_VALUES`, the generated list of the enum's wire values) — no refusal constructs any of them.

Test coverage: tests/all/dash_manifest_dvb_and_availability.rs and tests/all/dash_availability_start_time.rs pin the two DASH rules that ARE implemented; no test in tests/all/ pins `UtcTiming`, `PeriodTriggers` or `MinUpdatePeriodSeconds`, and no comment in the crate states a reason for leaving them unjudged.

## Steps to Reproduce

1. CreateChannelGroup g; CreateChannel g/c with InputType=CMAF.
2. CreateOriginEndpoint g/c/e with ContainerType=CMAF and DashManifests=[{ManifestName:"dash", UtcTiming:{TimingMode:"UTC_DIRECT", TimingSource:"https://example.com/time"}}] — accepted 200 and stored, although the model declares DIRECT_MODE_WITH_TIMING_SOURCE for a direct mode carrying a timing source.
3. CreateOriginEndpoint g/c/e2 with DashManifests=[{ManifestName:"dash", UtcTiming:{TimingMode:"HTTP_ISO"}}] (no TimingSource) — accepted 200, although the model declares TIMING_SOURCE_MISSING.
4. CreateOriginEndpoint g/c/e3 with DashManifests=[{ManifestName:"dash", PeriodTriggers:["NONE","AVAILS"]}] — accepted 200 and reported back verbatim, although the model declares PERIOD_TRIGGERS_NONE_SPECIFIED_WITH_ADDITIONAL_VALUES.
5. CreateOriginEndpoint g/c/e4 with Segment={SegmentDurationSeconds:30} and DashManifests=[{ManifestName:"dash", MinUpdatePeriodSeconds:1}] — accepted 200, although the model declares UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION.
6. GetOriginEndpoint on each: every one of the four configurations is reported back exactly as submitted.
