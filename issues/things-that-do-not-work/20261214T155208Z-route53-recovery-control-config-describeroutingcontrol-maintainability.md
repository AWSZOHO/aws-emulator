Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: 3138e2aa81d26b57327165a55dcaf70a52fedb6a

# The '<type>/<id> alternation' of a resource ARN's path is hand-parsed three times in state.rs

_Filed: 2026-12-14T15:52:08Z_
_Operation: DescribeRoutingControl | Class: maintainability_

> _Note: this issue was identified against the code base at commit `3138e2aa81d26b57327165a55dcaf70a52fedb6a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

One rule — 'a nested resource is appended to its parent's resource field, so the resource path's segments alternate <type>/<id>' — is implemented three independent times in this crate's own state module, each with its own copy of the same comment: `nested_routing_control_ids` (pattern-matches a fixed four-segment slice), `ResourceKind::of` (splits, checks the segment count is even and no segment is empty, then takes every other segment as the type path) and `noun_for_arn` (splits and takes the last type segment via `step_by(2).last()`). `DescribeRoutingControl`'s handler reaches two of the three in one request — `read_resource_arn_naming(..., &[ResourceKind::RoutingControl])` for the gate and `routing_control_describe_not_found_message` -> `nested_routing_control_ids` for the refusal sentence — so the copies are already divergent in what they accept: `ResourceKind::of` rejects a path with an odd number of segments, an empty segment, or a vendor other than `ARN_SERVICE`, while `noun_for_arn` applies none of those and happily names a kind for `arn:aws:s3::000000000000:cluster/x`. Extracting one segment-pair reader that all three call keeps every response byte-identical (each caller keeps its own mapping and its own fallbacks) and removes the three-way drift risk.

## Evidence

Copy 1 — src/state.rs:1202-1213:
```
fn nested_routing_control_ids(arn: &str) -> Option<(&str, &str)> {
    let parsed = ::service_common::arn::parse(arn)?;
    // A nested resource is appended to its parent's resource field, so the segments
    // alternate `<type>/<id>`: a routing control's ARN carries its control panel's type
    // and id, then its own.
    let segments: Vec<&str> = parsed.resource.split('/').collect();
    let ["controlpanel", control_panel_id, "routingcontrol", routing_control_id] =
        segments.as_slice()
```
Copy 2 — src/state.rs:1311-1325:
```
        let parsed = ::service_common::arn::parse(arn)?;
        if parsed.vendor != ARN_SERVICE {
            return None;
        }
        // A nested resource is appended to its parent's resource field, so the segments
        // alternate `<type>/<id>`: every id names something, so none of them is empty.
        let segments: Vec<&str> = parsed.resource.split('/').collect();
        if !segments.len().is_multiple_of(2) || segments.iter().any(|segment| segment.is_empty()) {
            return None;
        }
        let types: Vec<&str> = segments.iter().step_by(2).copied().collect();
```
Copy 3 — src/state.rs:1693-1698:
```
    let Some(parsed) = ::service_common::arn::parse(arn) else {
        return RESOURCE_NOUN;
    };
    // A nested resource is appended to its parent's resource field, so the segments
    // alternate `<type>/<id>` and the kind is the LAST type segment.
    let kind = parsed.resource.split('/').step_by(2).last().unwrap_or_default();
```
Both copies reached by one handler: src/ops/describe_routing_control.rs:160-170 (`read_resource_arn_naming(..., &[crate::state::ResourceKind::RoutingControl])`) and :186-189 (`crate::state::routing_control_describe_not_found_message(&input.routing_control_arn)`).

Existing tests that must keep passing unchanged: tests/all/not_found_message.rs (the per-operation 404 sentences, including the routing control's nested-id wording), tests/all/rejection_error_classes.rs:1082-1110 (the malformed-ARN rows: 'no fields at all', 'an empty partition', 'an empty vendor', 'an empty resource'), tests/all/recovery_control_lifecycle.rs:2197 ('an empty vendor'), and tests/all/resource_tags.rs / resource_policy.rs (the kind-agnostic nouns `noun_for_arn` produces).

## Steps to Reproduce

1. Open services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/state.rs and read nested_routing_control_ids (line 1202), ResourceKind::of (line 1310) and noun_for_arn (line 1692).
2. Observe each one re-derives the same `<type>/<id>` alternation from `::service_common::arn::parse(..).resource.split('/')`, with the same comment restated three times and three different tolerances for a malformed path.
3. Observe src/ops/describe_routing_control.rs reaches two of the three in a single request (the kind gate at :160 and the 404 sentence at :186), so a change to one copy silently leaves the other behind.
