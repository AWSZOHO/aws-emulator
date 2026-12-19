Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: c3854fd526f8c4276ebbe709dc922a6d256cfadd

# PutRecommendationPreferences stores a resource-level preference for an instance that is part of an Auto Scaling group

_Filed: 2026-12-19T18:23:02Z_
_Operation: PutRecommendationPreferences | Class: validation_

> _Note: this issue was identified against the code base at commit `c3854fd526f8c4276ebbe709dc922a6d256cfadd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PutRecommendationPreferences$scope` documents TWO prohibitions in the same note. The handler enforces the first (an `AutoScalingGroup` preference may only be written at a `ResourceArn` scope) and silently accepts the second: a `ResourceArn`-scoped `Ec2Instance` preference whose value is the ARN of an instance that is a MEMBER of an Auto Scaling group. The record is stored and then resolved for that instance — `GetEffectiveRecommendationPreferences` reports it as the effective preference, and every recommendation reader prices the instance under it — so the emulator creates and honours a resource-level preference the model says cannot be created.

The handler's own comment quotes the very sentence that states the rule, but uses it only to justify the ARN-must-match-the-resource-type check; nothing in `request_rejection` or `handle` asks whether the named instance belongs to a group, even though this crate already reads exactly that membership from the Auto Scaling store for its group analysis.

## Evidence

Smithy, `PutRecommendationPreferences$scope` (smithy_query query="doc" shape="PutRecommendationPreferencesRequest" member="scope"):
  "You also cannot create recommendation preferences at the resource level for instances that are part of an Auto Scaling group. You can create recommendation preferences at the resource level only for standalone instances."

The handler enforces only the FIRST half of that note — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/put_recommendation_preferences.rs:375-379:
```
    if input.resource_type == crate::state::RESOURCE_TYPE_AUTO_SCALING_GROUP
        && scope_name != Some(crate::state::SCOPE_RESOURCE_ARN)
    {
        return Some(crate::state::AUTO_SCALING_GROUP_SCOPE_MESSAGE.to_string());
    }
```
and quotes the second half while using it for a different rule — put_recommendation_preferences.rs:439-447:
```
    // group Amazon Resource Name (ARN)", and an instance preference at this level is for an
    // instance ("You can create recommendation preferences at the resource level only for
    // standalone instances"). So the ARN has to name a resource of the `resourceType` the
    // request names
```
The only `ResourceArn` test that follows is the resource-TYPE match — put_recommendation_preferences.rs:454-463:
```
    if scope_name == Some(crate::state::SCOPE_RESOURCE_ARN) {
        let named = ... .and_then(crate::state::parse_resource_arn);
        if named.is_some_and(|named| named.resource_type != input.resource_type) {
            return Some(crate::state::RESOURCE_ARN_SCOPE_RESOURCE_TYPE_MESSAGE.to_string());
        }
    }
```
No membership test exists anywhere in `handle` (lines 211-324) or `request_rejection` (lines 362-558).

The membership the rule needs is already read by this crate — src/state/auto_scaling_inventory.rs:181-227:
```
    /// The instances that count towards the group's capacity, by id: the ones whose published
    ...
                .active_instances()
                ...
                .map(|instance| instance.instance_id.clone())
```

Test coverage: tests/all/reported_defaults_and_preference_validation.rs:978-1005 pins only the resource-TYPE match (`"an instance at its own instance ARN" ... true`) using `i-0123456789abcdef0`, which the harness places in no group; the harness's group members are `i-0a1b2c3d4e5f60001..3` (tests/all/harness.rs:2881-2897), so no existing test pins acceptance for an ASG-member instance.

## Steps to Reproduce

1. Register an Auto Scaling group holding instance `i-0a1b2c3d4e5f60001` (the harness already does: tests/all/harness.rs:2897).
2. UpdateEnrollmentStatus {status: Active} and wait for the analysis to become due.
3. PutRecommendationPreferences {resourceType: "Ec2Instance", scope: {name: "ResourceArn", value: "arn:aws:ec2:us-east-1:<account>:instance/i-0a1b2c3d4e5f60001"}, lookBackPeriod: "DAYS_93"}.
4. Observe HTTP 200 and no refusal, although the model says a resource-level preference may be created "only for standalone instances".
5. GetEffectiveRecommendationPreferences {resourceArn: the same instance ARN} and observe lookBackPeriod DAYS_93 — the forbidden record is in force for an instance that is part of an Auto Scaling group.
