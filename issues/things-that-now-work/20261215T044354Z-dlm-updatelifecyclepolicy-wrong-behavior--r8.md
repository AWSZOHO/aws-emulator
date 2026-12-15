Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: 26fd861b1dee283b2ea257bd1bd4c1b10781e598

# An update that states PolicyDetails wipes a MultiAvailabilityZone policy's stored CrossRegionCopyConfiguration, CopyTags and Exclusions, which the code's own comment says it cannot touch

_Filed: 2026-12-15T04:43:54Z_
_Operation: UpdateLifecyclePolicy | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `26fd861b1dee283b2ea257bd1bd4c1b10781e598`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateLifecyclePolicy`'s `PolicyDetails` branch applies the replacement configuration through `LifecyclePolicyRecord::replace_either_place_configuration`, which resets EVERY member of the either-place set on the record — `copy_tags`, `exclusions`, `cross_region_copy_configuration`, `cross_region_copy_targets`, `create_interval`, `retain_interval`, `extend_deletion` — to whatever the replacement structure stated, i.e. to `None`/empty when it states none.

The comment directly above that call justifies the reset by asserting that only a DEFAULT policy holds those members: "A policy that is not a default policy holds none of those members and may state none (refused above), so for one of those this moves nothing and replaces nothing."

That assertion is false for one kind of policy this crate supports. A MultiAvailabilityZone policy is NOT a default policy (the crate derives `default_policy = false` for it) yet it does hold three of those members on the record: `copy_tags` and `exclusions` (the two members of the `[Default policies only]` set whose own sentence names the class beside the default ones) and `cross_region_copy_configuration` (the member the class alone takes). The crate states this itself in `effective_policy_details`. A create of such a policy must state them at the request-body level, because the structure is refused for a MAZ create; an update of one may state a replacement structure "like any other", and for such a policy that structure is required to state NOTHING at all (`omitted_configuration_members` returns an empty vec for `PolicyKind::Custom { multi_availability_zone: true }`).

So `PATCH /policies/{PolicyId}` with a `PolicyDetails` structure that says nothing about cross-Region copying silently deletes the MultiAvailabilityZone policy's stored `CrossRegionCopyConfiguration` (and its `CopyTags` and `Exclusions`) from the record, and every later `GetLifecyclePolicy` reports a policy that copies nowhere — a caller-configured setting lost by a request that asked for no change to it, through the very code path whose comment says such a request "moves nothing and replaces nothing" for a policy of this kind.

## Evidence

The write and the comment that is wrong about it — services/service-com-amazonaws-dlm-dlm-20180112/src/ops/update_lifecycle_policy.rs:536-561:
```
            // policy", so it replaces that configuration WHOLESALE: the members
            // it states take effect and the ones it omits go back to their
            // documented defaults, except the resource type an update cannot
            // change. A policy that is not a default policy holds none of those
            // members and may state none (refused above), so for one of those
            // this moves nothing and replaces nothing.
...
            let configuration =
                crate::state::EitherPlaceConfiguration::taken_from_policy_details(&mut details);
            policy.replace_either_place_configuration(configuration);
            policy.policy_details = Some(details);
```

What that call does to every member of the set — src/state.rs:1277-1291:
```
    pub fn replace_either_place_configuration(
        &mut self,
        mut configuration: EitherPlaceConfiguration,
    ) {
        let record = self;
        macro_rules! replace_member {
            ($member:ident, kept) => {
                record.$member = configuration.$member.take();
            };
            ($member:ident, list) => {
                record.$member = configuration.$member.take().unwrap_or_default();
            };
        }
        either_place_configuration_members!(replace_member);
    }
```
with the member list at src/state.rs:1046-1056 naming `copy_tags`, `cross_region_copy_configuration` and `exclusions` among them.

The SAME crate stating that a policy which is not a default policy DOES hold those three — src/state.rs:1124-1131 (`effective_policy_details`'s own doc):
```
    /// A CUSTOM policy therefore reports its stored structure, plus the members
    /// of that set a policy which is not a default policy can hold: a
    /// MultiAvailabilityZone policy's `CrossRegionCopyConfiguration`, and the
    /// members of the `[Default policies only]` set whose own sentence names
    /// that class beside the default ones — its `CopyTags` and its `Exclusions`
    /// ([`DefaultPolicyOnlyParameters::MULTI_AVAILABILITY_ZONE_ADMITTED`]) —
    /// which such a request may state at the request-body level
    /// too, so the one stored copy is reported from the record here as well.
```
and the admission set it points at — src/state.rs:2014-2022:
```
    pub const MULTI_AVAILABILITY_ZONE_ADMITTED: Self = Self {
        resource_type: true,
        create_interval: false,
        retain_interval: false,
        copy_tags: true,
        cross_region_copy_targets: false,
        extend_deletion: false,
        exclusions: true,
    };
```

Proof the branch is reachable for such a policy — src/state/policy_class_configuration.rs:62-65:
```
/// The sentence is `CreateLifecyclePolicy`'s own: `UpdateLifecyclePolicyRequest$
/// PolicyDetails` carries no such paragraph ("The configuration of the lifecycle
/// policy. You cannot update the policy type or the resource type"), so an update
/// of a policy of the class states a replacement structure like any other.
```
(and `policy_details_structure_violation` is called only from `src/ops/create_lifecycle_policy.rs:250`, never from the update handler).

Proof such a replacement may state nothing — src/state.rs:2979-2981:
```
        PolicyKind::Custom {
            multi_availability_zone: true,
        } => return Vec::new(),
```

None of the refusals the update runs ahead of the write catches it: `DefaultPolicyOnlyRequest::violation` only refuses the set when `!self.default_policy` AND the request STATES one of them (src/state.rs:2221-2230); `MultiAvailabilityZoneOnlyRequest::violation` refuses only a configuration stated in both places or for a non-MAZ policy (src/state/policy_class_configuration.rs:99-126); `custom_policy_only_violation` returns `None` outright for a policy that is not a default policy (src/state.rs:2678-2680).

Test coverage: tests/all/policy_class.rs and tests/all/policy_class_states_its_parameters_in_the_request_body.rs exercise the CREATE path for the class; tests/all/update_replacement_policy_kind.rs and tests/all/default_policy_configuration_one_place_each.rs cover the replacement semantics for DEFAULT policies only — no test drives an update that states a `PolicyDetails` structure against a MultiAvailabilityZone policy, so nothing pins today's wipe.

## Steps to Reproduce

1. POST /policies (signed for us-east-1) with a valid ExecutionRoleArn, Description, State: "ENABLED", PolicyClass: "MULTI_AVAILABILITY_ZONE_POLICY", CopyTags: true and CrossRegionCopyConfiguration: {"CopyInterval": {"Interval": 1, "IntervalUnit": "HOURS"}, "Destinations": [{"TargetRegion": "us-west-2"}]} — note the PolicyId.
2. GET /policies/{PolicyId} — observe Policy.PolicyDetails reporting CopyTags true and the CrossRegionCopyConfiguration with its us-west-2 destination.
3. PATCH /policies/{PolicyId} with body {"Description": "renamed", "PolicyDetails": {}} — a replacement structure that says nothing about cross-Region copying. Observe HTTP 200 (the structure is accepted: policy_details_structure_violation is never called on this path, and omitted_configuration_members requires nothing of a MultiAvailabilityZone policy).
4. GET /policies/{PolicyId} again — observe that CrossRegionCopyConfiguration, CopyTags and Exclusions are gone from the reported PolicyDetails, although the request named none of them, while the handler comment at update_lifecycle_policy.rs:536-539 asserts that for a policy that is not a default policy this "moves nothing and replaces nothing".
5. For contrast, repeat steps 1-4 against a DEFAULT policy (DefaultPolicy: "VOLUME"), where the wholesale reset is the documented behaviour the comment describes.
