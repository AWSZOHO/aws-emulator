Issue-Severity: HIGH
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: 4b1f140e5e56716ae35cc5d06e9a511154a45794

# The 403 ARN-form guard the eight ARN operations run first is unreachable: the framework already refuses those ARNs with 400 ValidationException

_Filed: 2026-12-16T08:47:36Z_
_Operation: DeleteNotificationRule | Class: error-response_

> _Note: this issue was identified against the code base at commit `4b1f140e5e56716ae35cc5d06e9a511154a45794`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Eight handlers (DeleteNotificationRule, DescribeNotificationRule, UpdateNotificationRule, Subscribe, Unsubscribe, TagResource, ListTagsForResource, UntagResource) open with the shared guard `if !st::is_notification_rule_arn(&input.arn) { return Err(not_authorized(&input.arn)); }` and answer HTTP 403 `AccessDeniedException`. `crate::state::is_notification_rule_arn` re-implements, field by field, exactly the `@pattern` the model puts on the `NotificationRuleArn` SHAPE every one of those `Arn` members targets — and the framework enforces that pattern on the deserialized input BEFORE any handler runs, refusing the request with the 400 `ValidationException` this crate words in `src/service/validation.rs`.

So no value that fails `is_notification_rule_arn` can ever reach a handler: the guard is dead code, `crate::state::not_authorized_for` and the `AccessDeniedException` variant each of the eight operations widens in through `extra_errors` can never be emitted, and the service answers a malformed rule ARN with `400 ValidationException` (naming the member and echoing the raw regex) where the crate's own module docs and test suite say it answers `403 AccessDeniedException` over `not_authorized_for(arn)`.

The two halves of the crate contradict each other: `tests/all/error_message_rules.rs` pins that a shape-level `@pattern` on a body string member (`Resource` -> `NotificationRuleResource`) is refused 400 before the handler, while `tests/all/rule_arn_authorization.rs` pins that ten malformed `Arn` forms x eight operations are answered 403 by the handler. `Arn` -> `NotificationRuleArn` carries its pattern in exactly the same position as `Resource` -> `NotificationRuleResource`, so both suites cannot hold.

## Evidence

Model (smithy_query query="shape" shape="NotificationRuleArn,NotificationRuleResource"):
  "NotificationRuleArn": {"type": "string", "pattern": "^arn:aws[^:\\s]*:codestar-notifications:[^:\\s]+:\\d{12}:notificationrule\\/(.*\\S)?$"}
  "NotificationRuleResource": {"type": "string", "pattern": "^arn:aws[^:\\s]*:[^:\\s]*:[^:\\s]*:[0-9]{12}:[^\\s]+$"}
Both patterns sit on the TARGET SHAPE, and both members are plain body strings (UntagResource's `Arn` is an `@httpLabel`, still a member of the validated input struct).

The framework refuses before the handler — vendor/smithy-server-runtime/src/operation.rs:481-484:
  "let violations = aws_smithy_schema_server::constraints::validate(&input, O::INPUT_SCHEMA);
   if !violations.is_empty() {
       return Err(aws_smithy_schema_server::ProtocolError::Invalid(violations));
   }"
and the target shape's pattern really is attached to the member schema — vendor/smithy-macros/src/codegen.rs:646-651 (`extract_constraints` -> `extract_constraints_for_shape(target, model)`) with vendor/smithy-macros/src/codegen.rs:858-864 (`traits.get("smithy.api#pattern") ... c.pattern = Some(pattern.to_string())`).

This crate itself states that the walk runs first — src/service/validation.rs:5-7:
  "The framework walks the modelled input constraints and hands [`Refusal`] to `service.rs` STRUCTURALLY"
and src/service/validation.rs:128-135 turns that refusal into `code: VALIDATION_EXCEPTION` (HTTP 400).

Proof the walk fires for a shape-level pattern on a body string member of THIS service — tests/all/error_message_rules.rs:110-120:
  "Resource": "not-an-arn" => r"1 validation error detected: Value 'not-an-arn' at 'resource' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[^:\s]*:[^:\s]*:[^:\s]*:[0-9]{12}:[^\s]+$"
(asserted with `status == 400` and `error_code == "ValidationException"`, lines 157-167).

The unreachable guard — src/ops/delete_notification_rule.rs:146-148 (identical at describe_notification_rule.rs:170, update_notification_rule.rs:172, subscribe.rs:174, unsubscribe.rs:154, tag_resource.rs:196, list_tags_for_resource.rs:151, untag_resource.rs:197):
  "if !st::is_notification_rule_arn(&input.arn) {
       return Err(not_authorized(&input.arn));
   }"
and the hand-rolled copy of the modelled pattern it calls — src/state.rs:656-707 (`is_notification_rule_arn`: "Whether `arn` names a notification rule of THIS service — the form `NotificationRuleArn` describes (`^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$`) ... The six fields are compared one by one rather than matched with an expression engine").

The contradicting test — tests/all/rule_arn_authorization.rs:115-198: `malformed_forms` ("the resource-type segment is not notificationrule", "another service's namespace", "a partition that is not an aws one", "an empty region", "an account that is not twelve digits", "no resource prefix at all", "not an ARN at all", ...) crossed with `RULE_ARN_OPERATIONS` (lines 72-81, the eight operations above), asserting `status == 403`, `error_code == "AccessDeniedException"` and `message == not_authorized(&value)`. Every one of those values violates `NotificationRuleArn`'s pattern, so the walk refuses them with 400 first.

See also (same framework mechanism, different service): issues/things-that-now-work/20261213T163936Z-mediaconnect-2-causes-rist-destination-endpoint-accepts-an.md — "The refusal is produced by the pre-handler member-pattern check" for an ARN member a handler meant to answer itself.

## Steps to Reproduce

1. Run the crate's own test target: `cargo test -p service-com-amazonaws-codestarnotifications-codestarnotifications-20191015 rule_arn_authorization` — `an_arn_that_names_no_rule_of_this_service_is_not_authorized` asserts 403 for every malformed form.
2. POST /describeNotificationRule with body {"Arn": "not-an-arn"}: the crate intends 403 AccessDeniedException with `You don't have sufficient permissions to perform operations on the following resource: not-an-arn. ...` (src/ops/describe_notification_rule.rs:170-172), but the pre-handler constraint walk (vendor/smithy-server-runtime/src/operation.rs:481) refuses it first with 400 ValidationException `1 validation error detected: Value 'not-an-arn' at 'arn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$`.
3. Repeat with POST /deleteNotificationRule {"Arn": "arn:aws:codepipeline:us-east-1:000000000000:notificationrule/abc"} (another service's namespace) and with POST /untagResource/{the same value}?tagKeys=team: same 400, so `AccessDeniedException` is unreachable on all eight ARN operations.
4. Compare with POST /createNotificationRule carrying "Resource": "not-an-arn" (tests/all/error_message_rules.rs:110-120), which the crate already pins as a 400 pattern refusal raised before the handler — the same member position as `Arn`.
