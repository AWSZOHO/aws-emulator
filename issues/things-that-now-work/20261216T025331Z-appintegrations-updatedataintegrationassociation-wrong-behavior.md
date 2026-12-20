Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: ce267a6245f8f09104169a5a60c9d4508582589b

# UpdateDataIntegrationAssociation advances last_modified_time for an update that changes nothing, contradicting the field's own doc and the rule its sibling updates state

_Filed: 2026-12-16T02:53:31Z_
_Operation: UpdateDataIntegrationAssociation | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `ce267a6245f8f09104169a5a60c9d4508582589b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The association record's `last_modified_time` is documented in this crate's state module as the time its `ExecutionConfiguration` was last CHANGED. The handler does not compare the incoming `ExecutionConfiguration` with the stored one: it assigns the member and then bumps `last_modified_time` unconditionally on every request, including one that re-sends byte-for-byte the configuration already stored. Two other update handlers of the same crate state and implement the opposite rule ("The resource's own clock moves only when the resource did: a request that changes nothing is accepted and leaves the record, timestamp included, as it was") and compute a `changed` flag before touching the clock — `UpdateApplication` even does it for nested configuration shapes, through the crate's own `SameValue` trait. So the fourth update path of the crate disagrees with the field's documentation and with the rule the other paths state for the identical no-op case.

The shared `SameValue` trait that `UpdateApplication` uses for exactly this purpose has no impl for `ExecutionConfiguration`/`OnDemandConfiguration`/`ScheduleConfiguration`, which is why this handler has nothing to compare with — the fix belongs beside the existing impls in `src/state.rs`.

## Evidence

The field's own documentation — `src/state.rs:574-579` (`DataIntegrationAssociationRecord`):

    /// When this record was created, and when its `ExecutionConfiguration` was last
    /// changed by `UpdateDataIntegrationAssociation`. No output of this service models a
    /// timestamp, so neither is reported; they are part of the record rather than of one
    /// operation's response.
    pub created_time: SystemTime,
    pub last_modified_time: SystemTime,

The handler that bumps it for every call, changed or not — `src/ops/update_data_integration_association.rs:213-216`:

        // `ExecutionConfiguration` is required on this request, so the update REPLACES
        // the stored one whole rather than merging into it.
        record.execution_configuration = Some(input.execution_configuration);
        record.last_modified_time = ::std::time::SystemTime::now();

The rule the sibling updates state and implement — `src/ops/update_data_integration.rs:208-212`:

        // The resource's own clock moves only when the resource did: a request that
        // changes nothing is accepted and leaves the record, timestamp included, as it was.
        if changed {
            record.last_modified_time = ::std::time::SystemTime::now();
        }

and `src/ops/update_application.rs:299-309`, which reaches the same decision for NESTED configuration shapes through the crate's shared comparison trait (`src/ops/update_application.rs:96-99`: "The member-by-member comparison the modelled configuration shapes are compared with … whether a member actually changed is what decides whether this resource's clock moves"):

        // The resource's own clock moves only when the resource did: a request that
        // re-sends what is already stored, or carries no updatable member at all, is
        // accepted and leaves the record, timestamp included, as it was.
        if changed {
            record.last_modified_time = ::std::time::SystemTime::now();

The `SameValue` impls in `src/state.rs:332-383` cover `ApplicationSourceConfig`, `ExternalUrlConfig`, `Subscription`, `Publication`, `ApplicationConfig`, `ContactHandling`, `IframeConfig` and `AuthConfig` — and no `ExecutionConfiguration`.

Test coverage: no test in the crate mentions `last_modified_time` at all (`grep -r last_modified_time tests/` → no matches), so nothing pins the current behaviour.

## Steps to Reproduce

1. POST /dataIntegrations/{id}/associations with an ExecutionConfiguration of {"ExecutionMode":"ON_DEMAND","OnDemandConfiguration":{"StartTime":"1700000000000"}} — HTTP 200, the association is stored with created_time == last_modified_time.
2. PATCH /dataIntegrations/{id}/associations/{associationId} with the IDENTICAL ExecutionConfiguration body.
3. Inspect the stored DataIntegrationAssociationRecord: last_modified_time has advanced even though its ExecutionConfiguration did not change, contradicting src/state.rs:574-575 ("when its ExecutionConfiguration was last changed").
4. Do the same no-op PATCH against /dataIntegrations/{Identifier} and /applications/{Arn}: both leave last_modified_time untouched, per the rule those handlers state.
