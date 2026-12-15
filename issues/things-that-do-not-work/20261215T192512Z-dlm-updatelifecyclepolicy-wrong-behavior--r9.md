Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: c248139db2dd83c9a291f672ee48a5ba348b872e

# An update of a MultiAvailabilityZone policy invents PolicyDetails.ResourceLocations = ["CLOUD"], a member no request ever stated

_Filed: 2026-12-15T19:25:12Z_
_Operation: UpdateLifecyclePolicy | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c248139db2dd83c9a291f672ee48a5ba348b872e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

When `UpdateLifecyclePolicy` is given a replacement `PolicyDetails` for a policy of the MultiAvailabilityZone class, the handler runs the stored configuration through `crate::state::materialized_policy_details(policy_details, kind)` with `kind = PolicyKind::Custom { multi_availability_zone: true }`. That materialization fills in `ResourceLocations` whenever the replacement states none, by asking `materialized_resource_location(&details)` which `ResourceLocationValues` member allows every creation destination the configuration's schedules state.

A MultiAvailabilityZone policy's replacement structure is complete stating NOTHING (`omitted_configuration_members` returns an empty list for that kind, so `PolicyDetails: {}` is accepted), and such a policy carries no `Schedules` at all — `CreateLifecyclePolicyRequest$PolicyDetails` rules the structure out at create, so the record is created with `policy_details: None`. With no schedules there are no stated destinations, and `materialized_resource_location`'s `destinations.iter().all(...)` is then vacuously true for the FIRST row of the table, so it answers `CLOUD` instead of `None`.

The result is a stored and reported configuration member the caller never stated and that the same policy's own earlier read did not report: `GetLifecyclePolicy` reports no `ResourceLocations` right after the create, and reports `ResourceLocations: ["CLOUD"]` after an update whose body asked for nothing of the kind (e.g. `{"Description": "renamed", "PolicyDetails": {}}`). That contradicts both places the crate states the rule for this exact filler: `materialized_resource_location`'s own doc says that where nothing is stated for the pairing "the service invents none", and `materialized_policy_details`' doc says a member for which nothing states a value "keep[s] exactly what the request stated, because inventing one would be fabrication" — the discipline the crate does hold to for an event-based policy, whose read is pinned as getting "nothing invented for it".

The classless-custom and default/event-based paths cannot reach this: a classless custom replacement is refused without `Schedules`, a default policy returns before the fill-in, and an event-based configuration returns at `configures_event_based_policy`. The MultiAvailabilityZone replacement is the one configuration that reaches the fill-in with an empty destination list.

## Evidence

The write path that materializes a MultiAvailabilityZone replacement — `services/service-com-amazonaws-dlm-dlm-20180112/src/ops/update_lifecycle_policy.rs:569-584`:
```
            let stated_resource_type = policy_details.resource_type.clone();
            let kind = policy.replacement_configuration_kind(stated_resource_type.as_deref());
            let replaces_the_configuration =
                kind.configuration_structure_holds_either_place_members();
            let mut details = crate::state::materialized_policy_details(policy_details, kind);
...
            policy.policy_details = Some(details);
```

The unconditional fill-in it reaches — `src/state.rs:946-949`:
```
    if details.resource_locations.is_none() {
        details.resource_locations =
            materialized_resource_location(&details).map(|location| vec![location.to_string()]);
    }
```

The vacuous match that answers `CLOUD` for a configuration with no schedules — `src/state/creation_destination.rs:189-204`:
```
pub fn materialized_resource_location(details: &PolicyDetails) -> Option<&'static str> {
    let destinations: Vec<&str> = details
        .schedules
        .iter()
        .flatten()
        .filter_map(|schedule| schedule.create_rule.as_ref()?.location.as_deref())
        .collect();
    ALLOWED_DESTINATIONS
        .iter()
        .find(|location| {
            destinations
                .iter()
                .all(|destination| location.allowed.contains(destination))
        })
        .map(|location| location.stated)
}
```
(`ALLOWED_DESTINATIONS[0].stated == CLOUD_LOCATION`, `src/state/creation_destination.rs:104-110`, and `all` over an empty `destinations` is true.)

The rule that same function's doc states — `src/state/creation_destination.rs:185-188`:
```
/// nor for one stating a destination no bullet speaks about: the service invents none, leaving a stored configuration
/// that states nothing for the pairing to be read off rather than one its own
/// rules refuse.
```

And the rule the materialization's own doc states — `src/state.rs:866-877`:
```
/// What is NOT stamped: a member for which neither the model, the documentation
/// nor a recorded read states a value this API's own responses carry ...
/// They keep exactly what the request stated, because inventing one would be fabrication.
```

Why such a replacement reaches the fill-in with no schedules — `src/state.rs:3056-3058`:
```
        PolicyKind::Custom {
            multi_availability_zone: true,
        } => return Vec::new(),
```

Test coverage: `tests/all/update_replacement_structure_and_body_level_parameters.rs:353` creates the subject with `body["PolicyClass"] = json!(MULTI_AVAILABILITY_ZONE_POLICY)` and row `:227` patches it with `update: json!({"Description": "renamed", "PolicyDetails": {}})`; the assertions at `:375-382` only read `/PolicyDetails/CopyTags`, `/Exclusions` and `/CrossRegionCopyConfiguration`, so the invented `ResourceLocations` is unpinned and a fix leaves every assertion in that file unchanged. The sibling discipline IS pinned for the other kind that invents nothing — `tests/all/policy_read_projection.rs:704-711`: "An event-based policy gets nothing invented for it" / `assert_eq!(at(read.policy(), "/PolicyDetails/ResourceLocations"), Value::Null, ...)`.

## Steps to Reproduce

1. POST /policies (SigV4-signed for dlm) with a valid ExecutionRoleArn, Description, State and `"PolicyClass": "MULTI_AVAILABILITY_ZONE_POLICY"` and NO PolicyDetails (the model rules the structure out for the class); note the PolicyId
2. GET /policies/{PolicyId} and observe `Policy.PolicyDetails` carries no `ResourceLocations`
3. PATCH /policies/{PolicyId} with body `{"Description": "renamed", "PolicyDetails": {}}` — accepted with HTTP 200, because a replacement structure for a policy of that class is complete stating nothing (src/state.rs:3056-3058)
4. GET /policies/{PolicyId} again and observe `Policy.PolicyDetails.ResourceLocations == ["CLOUD"]` — a configuration member no request ever stated and that the read in step 2 did not report, contradicting src/state/creation_destination.rs:185-188 ("the service invents none") and src/state.rs:866-877 ("inventing one would be fabrication")
