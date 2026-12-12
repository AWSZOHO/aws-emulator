Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: 3ee6fcb2a85c4a9fc8c1c0eadc5cc0aa55dd2114

# The "stated in both places" refusal calls a MultiAvailabilityZone policy "a default policy", although the crate names that kind of policy "MultiAvailabilityZone" in every other refusal it words

_Filed: 2026-12-12T11:49:24Z_
_Operation: UpdateLifecyclePolicy | Class: error-response_

> _Note: this issue was identified against the code base at commit `3ee6fcb2a85c4a9fc8c1c0eadc5cc0aa55dd2114`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`configuration_stated_twice` builds the "either in the request body, or in the PolicyDetails request structure, but not both" refusal with the kind of policy HARDCODED into the prose as "a default policy". That wording is correct for the only kind of policy the quoted model sentence is about, and the function's own doc says so ("The `InvalidRequestException` for a DEFAULT policy request ...").

But the same constructor is also the refusal for a MultiAvailabilityZone policy, on two paths, and a MultiAvailabilityZone policy is NOT a default policy — a fact the crate states repeatedly and enforces everywhere else:

1. `MultiAvailabilityZoneOnlyRequest::violation` calls it when a request states `CrossRegionCopyConfiguration` in the request body AND inside `PolicyDetails` for a policy of the class (`src/state/policy_class_configuration.rs:123-125`).
2. `DefaultPolicyOnlyRequest::violation` calls it for the members of the `[Default policies only]` set that a MultiAvailabilityZone policy DOES admit — `CopyTags` and `Exclusions`, per `MULTI_AVAILABILITY_ZONE_ADMITTED` — when such a request states one of them in both places. The `!self.default_policy` branch above does not fire for those members (`admitted_nowhere` subtracts them), so control reaches the duplicate check with `default_policy == false` (`src/state.rs:2069-2078`).

Both paths are reachable on `UpdateLifecyclePolicy` only: a MultiAvailabilityZone CREATE carrying a `PolicyDetails` structure at all is refused earlier by `policy_details_structure_violation`, so the structure half of "both places" exists only on the update. The caller of a MultiAvailabilityZone update therefore gets HTTP 400 `InvalidRequestException` whose `Message` opens "a default policy specifies CopyTags either in the request body or in PolicyDetails, but not both" for a policy the same service reports with `DefaultPolicy: false`, and which every OTHER refusal about it names "MultiAvailabilityZone" (`parameters_supported_for_one_kind_only` / `parameters_not_supported_for_kind` with `MULTI_AVAILABILITY_ZONE_POLICY_KIND`). The crate even keeps a dedicated accessor for naming the kind in a refusal, `PolicyKind::kind_name`, whose stated purpose is that "one kind of policy is called one thing by every refusal this service words" — and this refusal path does not use it.

No response code, status or structured member changes; only the prose names the wrong kind of policy, so a client reading the message is told its MultiAvailabilityZone policy is a default policy.

## Evidence

SIDE A — the hardcoded kind in the message, and the doc that scopes it to a DEFAULT policy:
services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:2148-2169
```
/// The `InvalidRequestException` for a DEFAULT policy request that states its
/// configuration in the request body AND as a `PolicyDetails` structure.
///
/// `CreateLifecyclePolicy` documents the two as alternatives: "If you create a
/// default policy, you can specify the request parameters either in the request
/// body, or in the PolicyDetails request structure, but not both." ...
pub fn configuration_stated_twice(body_parameters: &[String]) -> InvalidRequestException {
    let mut parameters = vec![POLICY_DETAILS_MEMBER.to_string()];
    parameters.extend(body_parameters.iter().cloned());
    parameters_cannot_be_combined(
        format!(
            "a default policy specifies {} either in the request body or in \
             {POLICY_DETAILS_MEMBER}, but not both",
            body_parameters.join(", ")
        ),
        parameters,
    )
}
```

SIDE B.1 — the MultiAvailabilityZone call site:
services/service-com-amazonaws-dlm-dlm-20180112/src/state/policy_class_configuration.rs:120-125
```
        // Stated in both places: the alternative-places rule, named by the body
        // member the caller used, exactly as the `[Default policies only]`
        // parameters state it.
        (self.body && in_details).then(|| {
            configuration_stated_twice(&[CROSS_REGION_COPY_CONFIGURATION_MEMBER.to_string()])
        })
```

SIDE B.2 — the second call site, reached with `default_policy == false` for the two members a MultiAvailabilityZone policy admits:
services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:2069-2078
```
    pub fn violation(&self) -> Option<InvalidRequestException> {
        if !self.default_policy {
            let refused = self.stated_names();
            if !refused.is_empty() {
                return Some(default_policy_only_parameters_refused(&refused));
            }
        }
        let duplicated = self.duplicated_body_names();
        (!duplicated.is_empty()).then(|| configuration_stated_twice(&duplicated))
    }
```
with services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:2108-2116 (`CopyTags`/`Exclusions` are subtracted, so the first branch does not fire for them):
```
    fn admitted_nowhere(
        &self,
        stated: DefaultPolicyOnlyParameters,
    ) -> DefaultPolicyOnlyParameters {
        if self.multi_availability_zone {
            return stated.without(&DefaultPolicyOnlyParameters::MULTI_AVAILABILITY_ZONE_ADMITTED);
        }
        stated
    }
```
and the update handler that passes a MultiAvailabilityZone policy into it with `default_policy: policy.default_policy` (false for one): services/service-com-amazonaws-dlm-dlm-20180112/src/ops/update_lifecycle_policy.rs:267-275
```
        if let Some(refusal) = (crate::state::DefaultPolicyOnlyRequest {
            default_policy: policy.default_policy,
            body: input.default_policy_only_body_parameters(),
            details: input.policy_details.as_ref(),
            // The class of the policy ADDRESSED: an update declares no
            // `PolicyClass` member, so the class is the one the create fixed.
            multi_availability_zone: crate::state::multi_availability_zone_policy(
                policy.policy_class.as_deref(),
            ),
```

THE RULE THE CRATE BREAKS — a MultiAvailabilityZone policy is not a default policy, and the crate keeps one name for it in refusals:
services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:599-613
```
    /// How a refusal NAMES this kind of policy, in the vocabulary the kind-only
    /// parameter refusals already use ([`DEFAULT_POLICY_KIND`],
    /// [`CUSTOM_POLICY_KIND`]) plus the name the class's own documentation gives
    /// the policy it creates ("Creates a MultiAvailabilityZone policy"), so one
    /// kind of policy is called one thing by every refusal this service words.
    pub fn kind_name(&self) -> &'static str {
        match *self {
            PolicyKind::Default { .. } => DEFAULT_POLICY_KIND,
            PolicyKind::Custom {
                multi_availability_zone: true,
            } => MULTI_AVAILABILITY_ZONE_POLICY_KIND,
```
services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:2444-2452
```
/// How a refusal names the kind of policy the class creates: ...
const MULTI_AVAILABILITY_ZONE_POLICY_KIND: &str = "MultiAvailabilityZone";
```
services/service-com-amazonaws-dlm-dlm-20180112/src/ops/create_lifecycle_policy.rs:218-222
```
        // Which kind of policy this request creates, as the two facts that
        // together decide it: the class it states is what makes the policy a
        // MultiAvailabilityZone policy, and a MultiAvailabilityZone policy is
        // not a default policy (`LifecyclePolicy$DefaultPolicy` reports "`false`
        // - the policy is a custom policy or a MultiAvailabilityZone policy").
```
MODEL, the same fact — `smithy_query(query="shape", shape="LifecyclePolicy")`, member `DefaultPolicy`: "`false` - the policy is a custom policy or a MultiAvailabilityZone policy."

TEST COVERAGE — nothing pins this message for a policy of the class. The only grep hit for the prose in the whole crate is the constructor itself (`src/state.rs:2163`); `tests/all/policy_class.rs` exercises `CrossRegionCopyConfiguration` in both places on the CREATE only (:609-615, where the refusal names `PolicyDetails` through `policy_details_structure_violation`) and its update rows state the member in the request body alone (:554-576), and `tests/all/policy_class_states_its_parameters_in_the_request_body.rs` has no "both places" row at all.

## Steps to Reproduce

1. POST /policies signed for us-east-1 with {"ExecutionRoleArn": "arn:aws:iam::<emulator account>:role/AWSDataLifecycleManagerDefaultRole", "Description": "maz subject", "State": "ENABLED", "PolicyClass": "MULTI_AVAILABILITY_ZONE_POLICY", "CrossRegionCopyConfiguration": {"CopyInterval": {"Interval": 1, "IntervalUnit": "HOURS"}, "Destinations": [{"TargetRegion": "us-west-2"}]}} — observe HTTP 200 and note the PolicyId
2. GET /policies/{PolicyId} — observe "DefaultPolicy": false and "PolicyClass": "MULTI_AVAILABILITY_ZONE_POLICY", i.e. the service itself reports this policy as not a default policy
3. PATCH /policies/{PolicyId} stating CopyTags in BOTH places: {"CopyTags": true, "PolicyDetails": {"PolicyLanguage": "SIMPLIFIED", "PolicyType": "EBS_SNAPSHOT_MANAGEMENT", "CopyTags": false}}
4. Observe HTTP 400 InvalidRequestException whose Message reads "a default policy specifies CopyTags either in the request body or in PolicyDetails, but not both" — the refusal calls a MultiAvailabilityZone policy a default policy
5. Repeat with CrossRegionCopyConfiguration in both places (body + PolicyDetails) to reach the second call site (src/state/policy_class_configuration.rs:123-125) and observe the same "a default policy specifies CrossRegionCopyConfiguration ..." wording
6. For contrast, PATCH the same policy with PolicyDetails.CreateInterval (a member the class does NOT admit) and observe the sibling refusal naming the kind correctly: "The parameter PolicyDetails.CreateInterval is supported for default policies only." — and the class-only refusals that name it "MultiAvailabilityZone" (src/state.rs:2406-2433)
