Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: ff69e1d639a7a019e1ae6e0bd3930e01bb4ca636

# The target-admission rule judges a MultiAvailabilityZone policy against NO target, although every other derivation in the crate reports VOLUME for one

_Filed: 2026-12-13T05:04:03Z_
_Operation: UpdateLifecyclePolicy | Class: validation_

> _Note: this issue was identified against the code base at commit `ff69e1d639a7a019e1ae6e0bd3930e01bb4ca636`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`WrittenConfiguration::targets()` — the fact the "[... that target instances only]" / "[... that target volumes only]" admission table is judged against — reads the target from only two places: the resolved kind of DEFAULT policy (`default_policy_resource_type`) and a custom configuration's `PolicyDetails$ResourceTypes`. A policy of the MULTI_AVAILABILITY_ZONE_POLICY class has neither: the record stores no `default_policy_type` for one, and its replacement configuration need not state `ResourceTypes`. So `targets()` returns an EMPTY list and `target_resource_type_violation()` returns `None` without judging anything.

That contradicts the crate's own single derivation of a policy's target, which `targets()`' own doc comment says it follows: `LifecyclePolicyRecord::target_resource_types()` reports `VOLUME` for a MultiAvailabilityZone policy (via `holds_resource_type()`/`resource_type()`), and the sibling immutability rule in the same module tree reads the target through exactly that method. The model sentence both of those apply is `PolicyDetails$ResourceType`: "[MultiAvailabilityZone policies only] For MultiAvailabilityZone policies, this value is always VOLUME."

Consequence: an `UpdateLifecyclePolicy` whose replacement `PolicyDetails` carries a member the table admits for INSTANCE targets only — `Schedule$VariableTags`, `CreateRule$Scripts`, `Parameters$ExcludeBootVolume`, `Parameters$ExcludeDataVolumeTags` — is ACCEPTED for a MultiAvailabilityZone policy and reported by the next read, although the very same configuration on any other VOLUME-targeting policy is refused with `InvalidRequestException` "The following parameter(s) are invalid for Resource Type {VOLUME}: VariableTags". The policy is left holding, and every read reporting, a configuration the crate's own admission table says its target admits nowhere. (Only the update path is reachable: a create of such a policy may state no `PolicyDetails` at all, and the only body-level member the table judges is `Exclusions`, whose two restricted members are the VOLUME ones.)

## Evidence

The rule that skips the class — services/service-com-amazonaws-dlm-dlm-20180112/src/state/target_resource_type.rs:206-225:
```
    /// Every resource type the policy this request writes targets: the one kind
    /// of default policy it is, else the types its configuration's
    /// `ResourceTypes` names. The two are ALTERNATIVES, by the kind of policy —
    /// the same reading a stored policy's target is reported by
    /// ([`super::LifecyclePolicyRecord::target_resource_types`]).
    fn targets(&self) -> Vec<&str> {
        if let Some(resource_type) = self.default_policy_resource_type {
            return vec![resource_type];
        }
        self.judged_details()
            .and_then(|details| details.resource_types.as_deref())
            .map(|types| types.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }
```
The reading it claims to follow — src/state.rs:1458-1461 and 1387-1389 and 1374-1375:
```
    pub fn target_resource_types(&self) -> Vec<String> {
        if self.holds_resource_type() {
            return self.resource_type().map(str::to_string).into_iter().collect();
        }
```
```
    pub fn holds_resource_type(&self) -> bool {
        self.default_policy || self.multi_availability_zone()
    }
```
```
        self.multi_availability_zone()
            .then_some(MULTI_AVAILABILITY_ZONE_RESOURCE_TYPE)
```
The sibling rule that DOES read it that way — src/state.rs:2393-2399 (`immutable_member_changed`), which is why a MultiAvailabilityZone update stating `ResourceTypes: [INSTANCE]` IS refused:
```
    if let Some(stated) = details.resource_types.as_ref() {
        // `ResourceTypeValuesList` is `@length(min: 1, max: 1)`, so the member
        // states exactly one type and the lists are compared as they stand.
        let stored = policy.target_resource_types();
```
The shared struct's own promise — src/state/configuration_members.rs:62-71:
```
    /// The facts the dimensions are judged on are the policy's OWN — what it
    /// targets and what it manages, neither of which an update may change — so
    /// a request stating no replacement structure is judged against the
    /// configuration the policy keeps, exactly as the stored policy's own reads
    /// read it ([`super::LifecyclePolicyRecord::target_resource_types`],
```
The model sentence (smithy_query doc, PolicyDetails$ResourceType): "[MultiAvailabilityZone policies only] For MultiAvailabilityZone policies, this value is always VOLUME." The table entry it defeats — src/state/target_resource_type.rs:138-143:
```
    RestrictedMember {
        name: "VariableTags",
        admitted: INSTANCES_ONLY,
```
Test coverage: tests/all/policy_configuration_validation.rs:1349-1362 pins the refusal for a VOLUME-targeting custom policy ("The following parameter(s) are invalid for Resource Type {VOLUME}: VariableTags"). tests/all/update_judges_the_stored_target.rs:21-25 and :495-544 state the opposite premise ("A policy that states no target has none for a member to be judged against ... which is the state of a policy of the MultiAvailabilityZone class"), but its rows exercise only `ExcludeBootVolumes` and `ExcludeVolumeTypes` (tests/all/update_judges_the_stored_target.rs:71-81), both `VOLUMES_ONLY`, so its assertions stay satisfied once a MultiAvailabilityZone policy is judged as targeting VOLUME — only its prose premise, which the quoted model sentence contradicts, changes. tests/all/multi_availability_zone_resource_type.rs:17-19 already quotes that sentence and :501-557 pins that such a policy holds VOLUME.

## Steps to Reproduce

1. POST /policies (signed for us-east-1) with {"ExecutionRoleArn": "arn:aws:iam::000000000000:role/AWSDataLifecycleManagerDefaultRole", "Description": "maz", "State": "ENABLED", "PolicyClass": "MULTI_AVAILABILITY_ZONE_POLICY"} -> 200, note PolicyId
2. GET /policies/{PolicyId} -> Policy.PolicyDetails.ResourceType is "VOLUME" (the value the class fixes)
3. PATCH /policies/{PolicyId} with {"PolicyDetails": {"PolicyLanguage": "SIMPLIFIED", "Schedules": [{"Name": "daily", "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"}, "RetainRule": {"Count": 7}, "VariableTags": [{"Key": "instance-id", "Value": "$(instance-id)"}]}]}} -> 200 (accepted)
4. GET /policies/{PolicyId} -> Policy.PolicyDetails.Schedules[0].VariableTags is reported on a policy whose ResourceType is VOLUME
5. Contrast: create a custom policy with PolicyDetails {"PolicyType": "EBS_SNAPSHOT_MANAGEMENT", "ResourceTypes": ["VOLUME"], "TargetTags": [...], "Schedules": [the same schedule]} -> 400 InvalidRequestException "The following parameter(s) are invalid for Resource Type {VOLUME}: VariableTags"
