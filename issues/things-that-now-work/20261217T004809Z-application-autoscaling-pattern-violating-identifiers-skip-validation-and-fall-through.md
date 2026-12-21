Issue-Source: trace-sweep-divergence
Issue-Trace: application-autoscaling-delete-scaling-policy-name-and-resource-character-pattern-edges
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-autoscaling-delete-scaling-policy-name-and-resource-character-pattern-edges scaling-policy-delete-name-character-grammar aas-forecast-request-pattern-edges application-autoscaling-delete-scheduled-action-pattern-edge application-autoscaling-deregister-target-resource-id-control-character applicationautoscaling-scaling-policy-name-and-resource-id-character-edges register-scalable-target-character-pattern-edges register-scalable-target-length-edges
Issue-Shape-Id: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Key: application-autoscaling|DeleteScalingPolicy|4xx->4xx|$.__type
Issue-Key: application-autoscaling|DeleteScalingPolicy|4xx->4xx|$.message
Issue-Key: application-autoscaling|GetPredictiveScalingForecast|4xx->4xx|$.message
Issue-Key: application-autoscaling|DeleteScheduledAction|4xx->4xx|$.__type
Issue-Key: application-autoscaling|DeleteScheduledAction|4xx->4xx|$.message
Issue-Key: application-autoscaling|DeregisterScalableTarget|4xx->4xx|$.__type
Issue-Key: application-autoscaling|PutScalingPolicy|4xx->4xx|$.__type
Issue-Key: application-autoscaling|PutScalingPolicy|4xx->4xx|$.message
Issue-Key: application-autoscaling|RegisterScalableTarget|4xx->4xx|$.Message
Issue-Key: application-autoscaling|RegisterScalableTarget|4xx->4xx|$.message
Issue-Related: 20261217T004809Z-application-autoscaling-validationexception-body-omits-the-constraint-message-for-enum.md
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# Pattern-violating identifiers skip validation and fall through to resource lookup

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteScalingPolicy

## Description
Ten net-new causes, all one shared fault: when a request member violates its modelled @pattern, Application Auto Scaling rejects the request up front with __type ValidationException and the AWS constraint message, while the emulator does no pattern check at all — it carries the malformed value into the resource lookup and reports whatever that lookup concluded (ObjectNotFoundException, or a ValidationException whose text is a not-found sentence). The HTTP status is 400 in both, so the divergence is the error CODE and the message.

The required message is the AWS framework template: "1 validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <the member's pattern>". When the offending value contains an unprintable character AWS omits the value and emits "1 validation error detected: Value at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Fixed text is everything outside the brackets; the variable parts are the member name and the pattern (from the model) and, when printable, the rejected value from the request. The probe names and ids in the recordings only fill the template.

Pattern citations (Smithy): ResourceIdMaxLen1600 @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$ (used by ResourceId, RoleARN and DeleteScalingPolicy.PolicyName), PolicyName @pattern ^\p{Print}+$, ScheduledActionName @pattern excluding \u0000-\u001f/\u007f-\u009f/:/|. Every affected op models ValidationException @httpError 400 alongside ObjectNotFoundException, so the two are distinct outcomes a client branches on.

Cause 1 of 10: DeleteScalingPolicy with a PolicyName containing a control character. AWS: ValidationException, message "1 validation error detected: Value at 'policyName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*". Emulator: __type ObjectNotFoundException with "No scaling policy found for service namespace: <ns>, resource ID: <id>, scalable dimension: <dim>, policy name: <name>". Why: a client distinguishing "you sent a malformed name" from "the policy is gone" takes the wrong branch — and a delete that AWS refuses is reported as idempotent-missing. Fix: DeleteScalingPolicy's input validation, which must run before the state lookup. Traces: application-autoscaling-delete-scaling-policy-name-and-resource-character-pattern-edges#task#2 (cluster of 2, also scaling-policy-delete-name-character-grammar#task#5).

Cause 2 of 10: GetPredictiveScalingForecast with a PolicyName containing a tab. AWS: ValidationException, "1 validation error detected: Value '<policyName>' at 'policyName' failed to satisfy constraint: Member must satisfy regular expression pattern: \p{Print}+". Emulator: 400 but message "No predictive scaling policy with the name <policyName> found. Verify the policy name and try again." Why: the caller is told the policy does not exist when AWS says the name is unacceptable. Fix: GetPredictiveScalingForecast's input validation. Traces: aas-forecast-request-pattern-edges#task#3.

Cause 3 of 10: DeleteScalingPolicy with a ResourceId ending in \uffff. AWS: ValidationException with the pattern template at 'resourceId'. Emulator: ObjectNotFoundException "No scaling policy found for service namespace: ...". Fix: DeleteScalingPolicy's input validation. Traces: application-autoscaling-delete-scaling-policy-name-and-resource-character-pattern-edges#task#5.

Cause 4 of 10: DeleteScheduledAction with a ScheduledActionName containing an unprintable character. AWS: ValidationException, "1 validation error detected: Value at 'scheduledActionName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\u007B\u007D-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*". Emulator: ObjectNotFoundException "No scalable target registered for service namespace: <ns>, resource ID: <id>, scalable dimension: <dim>". Fix: DeleteScheduledAction's input validation. Traces: application-autoscaling-delete-scheduled-action-pattern-edge#task#2 (cluster of 2).

Cause 5 of 10: DeleteScheduledAction with a ResourceId containing a control character. AWS: ValidationException with the pattern template at 'resourceId'. Emulator: ObjectNotFoundException "No scalable target registered for service namespace: ...". Fix: DeleteScheduledAction's input validation. Traces: application-autoscaling-delete-scheduled-action-pattern-edge#task#4.

Cause 6 of 10: DeregisterScalableTarget with a ResourceId containing a control character. AWS: ValidationException with the pattern template at 'resourceId'. Emulator: ObjectNotFoundException "No scalable target found for service namespace: <ns>, resource ID: <id>, scalable dimension: <dim>". Fix: DeregisterScalableTarget's input validation. Traces: application-autoscaling-deregister-target-resource-id-control-character#task#1.

Cause 7 of 10: PutScalingPolicy with a PolicyName violating ^\p{Print}+$. AWS: ValidationException, "1 validation error detected: Value at 'policyName' failed to satisfy constraint: Member must satisfy regular expression pattern: \p{Print}+". Emulator: ObjectNotFoundException "No scalable target registered for service namespace: ...". Fix: PutScalingPolicy's input validation. Traces: applicationautoscaling-scaling-policy-name-and-resource-id-character-edges#task#1.

Cause 8 of 10: PutScalingPolicy with a ResourceId containing a control character. AWS: ValidationException with the pattern template at 'resourceId'. Emulator: ObjectNotFoundException. Fix: PutScalingPolicy's input validation. Traces: applicationautoscaling-scaling-policy-name-and-resource-id-character-edges#task#3.

Cause 9 of 10: RegisterScalableTarget with a ResourceId containing a control character. AWS: ValidationException with the pattern template at 'resourceId'. Emulator: 400 whose message is "DynamoDB table does not exist: <resourceId>" — the emulator skipped the pattern check and went straight to the backing-resource existence check. Why: a client sees a backing-resource problem it cannot fix instead of a request it must correct. Fix: RegisterScalableTarget's input validation, ordered before the backing-resource existence check. Traces: register-scalable-target-character-pattern-edges#task#1 (cluster of 6, also register-scalable-target-length-edges).

Cause 10 of 10: RegisterScalableTarget with a RoleARN violating ResourceIdMaxLen1600's pattern. AWS: ValidationException, "1 validation error detected: Value at 'roleARN' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*". Emulator: "DynamoDB table does not exist: <resourceId>" — RoleARN is never inspected. Fix: RegisterScalableTarget's input validation. Traces: register-scalable-target-character-pattern-edges#task#6.

## Evidence
Representative (cause 1): fixture application-autoscaling-delete-scaling-policy-name-and-resource-character-pattern-edges step task#2, DeleteScalingPolicy. Expected HTTP 400, $.__type = 'ValidationException', $.message = "1 validation error detected: Value at 'policyName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*". Actual HTTP 400, $.__type = 'ObjectNotFoundException', $.message = 'No scaling policy found for service namespace: ecs, resource ID: <resourceId>, scalable dimension: ecs:service:DesiredCount, policy name: <policyName>'. Divergence key service=application-autoscaling|DeleteScalingPolicy|status=400->400|keys=$.__type,$.message.

Across the ten causes the pattern is identical: expected __type ValidationException with the "...failed to satisfy constraint: Member must satisfy regular expression pattern: ..." message; actual is either __type ObjectNotFoundException with a "No scaling policy found for ..." / "No scalable target registered for ..." / "No scalable target found for ..." sentence (causes 1,3,4,5,6,7,8), or a 400 whose message is a not-found sentence about the policy (cause 2) or the backing DynamoDB table — "DynamoDB table does not exist: <resourceId>" (causes 9,10). In every case the malformed member was never inspected.

In the fixed/variable split: "1 validation error detected: Value ", " at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: " is fixed text; the member name ('policyName', 'resourceId', 'scheduledActionName', 'roleARN') and the pattern come from the model, and the quoted value comes from the request and is omitted entirely when it is not printable. Model citations: ResourceIdMaxLen1600 @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$; PolicyName @pattern ^\p{Print}+$ @length 1..256; ScheduledActionName @pattern; DeleteScalingPolicy/PutScalingPolicy errors = {ConcurrentUpdateException, InternalServiceException, ObjectNotFoundException, ValidationException}; RegisterScalableTarget errors = {ConcurrentUpdateException, InternalServiceException, LimitExceededException, ValidationException} (no ObjectNotFoundException at all).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the corpus (replay_wire_corpus).
2. Cause 1: call DeleteScalingPolicy with a PolicyName containing an unprintable character (fixture application-autoscaling-delete-scaling-policy-name-and-resource-character-pattern-edges, step task#2). Observe __type ObjectNotFoundException with a 'No scaling policy found for ...' message instead of ValidationException with the regular-expression-pattern message.
3. Repeat per cause at its fixture#step: aas-forecast-request-pattern-edges#task#3 (PolicyName with a tab), application-autoscaling-delete-scaling-policy-name-and-resource-character-pattern-edges#task#5 (ResourceId with \uffff), application-autoscaling-delete-scheduled-action-pattern-edge#task#2 and #task#4, application-autoscaling-deregister-target-resource-id-control-character#task#1, applicationautoscaling-scaling-policy-name-and-resource-id-character-edges#task#1 and #task#3, register-scalable-target-character-pattern-edges#task#1 (ResourceId) and #task#6 (RoleARN).
4. Each returns 400 with a lookup-derived error code and sentence rather than the modelled ValidationException pattern message.
