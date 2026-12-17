Issue-Source: trace-sweep-divergence
Issue-Trace: application-autoscaling-scalable-target-resource-id-filter-element-length-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-autoscaling-scalable-target-resource-id-filter-element-length-bounds application-autoscaling-scaling-policy-name-filter-element-length-bounds scheduled-action-name-filter-member-length-bound predictive-load-metric-resource-label-length-bound predictive-metric-pair-resource-label-length-bound
Issue-Shape-Id: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Key: application-autoscaling|PutScalingPolicy|4xx->2xx|$.Message
Issue-Key: application-autoscaling|PutScalingPolicy|4xx->2xx|$.__type
Issue-Key: application-autoscaling|PutScalingPolicy|4xx->2xx|status
Issue-Key: application-autoscaling|DescribeScalingPolicies|2xx->2xx|$.ScalingPolicies[*]
Issue-Related: 20261217T004809Z-application-autoscaling-describe-and-list-operations-never-validate-resourceid-or.md
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# List-member constraint messages and the predictive ResourceLabel bound are wrong

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeScalableTargets

## Description
Five net-new causes. Causes 1-3 share one fault: when an ELEMENT of a list-valued filter violates its member constraints, the emulator emits a single-constraint validation message instead of AWS's composite list-member form. Causes 4-5 share a second: PutScalingPolicy does not enforce the ResourceLabel bound on a predictive scaling metric specification, so an over-long label is accepted and the resulting policy becomes visible.

For a list member AWS reports the whole constraint set at once: "1 validation error detected: Value '[<the list rendered with its elements comma-separated inside square brackets>]' at '<memberName>' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1600, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*]". The fixed text is the whole "1 validation error detected: Value ... failed to satisfy constraint: Member must satisfy constraint: [...]" frame including the three bracketed sub-constraints; the variable parts are the rendered list value and the member name from the request, and the limits/pattern from the model. Smithy: ResourceIdsMaxLen1600 is a list (@length 0..50) whose member targets ResourceIdMaxLen1600 (@length min 1 max 1600, @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$); DescribeScalableTargets.ResourceIds, DescribeScalingPolicies.PolicyNames and DescribeScheduledActions.ScheduledActionNames all target it.

Cause 1 of 5: DescribeScalableTargets with an over-long element in ResourceIds. AWS: the composite list-member message above, at 'resourceIds'. Emulator: 400 with a message that begins '1 validation error detected' but is not the composite form — it reports only one constraint rather than the three-element set, so it never names the pattern or the lower bound. Why: a client (or a human) reading the message is told only part of why the element was refused, and tooling that matches on the composite form does not match. Fix: the validation-message serializer for list members, shared by these Describe handlers. Traces: application-autoscaling-scalable-target-resource-id-filter-element-length-bounds#task#2 (cluster of 2).

Cause 2 of 5: DescribeScalingPolicies with an over-long element in PolicyNames. AWS: the same composite message at 'policyNames'. Emulator: the same non-composite single-constraint text. Fix: same serializer, reached from DescribeScalingPolicies. Traces: application-autoscaling-scaling-policy-name-filter-element-length-bounds#task#2 (cluster of 2).

Cause 3 of 5: DescribeScheduledActions with an over-long element in ScheduledActionNames. AWS: the same composite message at 'scheduledActionNames'. Emulator: the same non-composite text. Fix: same serializer, reached from DescribeScheduledActions. Traces: scheduled-action-name-filter-member-length-bound#task#7.

Cause 4 of 5: PutScalingPolicy with a PredictiveScalingPolicyConfiguration whose PredefinedLoadMetricSpecification.ResourceLabel (and likewise the metric-pair specification's) exceeds its bound. AWS: HTTP 400, __type ValidationException, message "Target group <targetGroupPortion of the resource label> is not attached to resource <resourceId>" — fixed text "Target group " / " is not attached to resource ", with the target-group portion taken from the submitted ResourceLabel and the resource id taken from the request. Smithy: ResourceLabel @length min 1 max 1023. Emulator: HTTP 200 — the policy is created. Why: a client that depends on AWS refusing an unattached/over-long resource label gets a policy that AWS would never have created, and its subsequent forecasting behaviour is built on input AWS rejects. Fix: PutScalingPolicy's validation of the predictive scaling metric specifications. Traces: predictive-load-metric-resource-label-length-bound#task#8 (cluster of 2, also predictive-metric-pair-resource-label-length-bound#task#8).

Cause 5 of 5: the follow-on read. Because cause 4 created the policy, the next DescribeScalingPolicies returns it. AWS: the recording shows HTTP 200 with NO entry in ScalingPolicies, because the PutScalingPolicy that would have created it was refused. Emulator: HTTP 200 with a ScalingPolicies[0] entry carrying the rejected PredictiveScalingPolicyConfiguration (its PolicyName, PolicyType PredictiveScaling, the over-long ResourceLabel and Mode ForecastOnly). Why: the emulator's state diverges from AWS's for the rest of the session, so any client listing policies sees a policy AWS does not have. Fix: once PutScalingPolicy rejects the label (cause 4) nothing is written to state; this cause is listed separately so the fixer re-replays the read step too, and so that the listing is confirmed empty rather than merely unchanged. Traces: predictive-load-metric-resource-label-length-bound#task#9 (cluster of 2, also predictive-metric-pair-resource-label-length-bound#task#9).

## Evidence
Representative (cause 1): fixture application-autoscaling-scalable-target-resource-id-filter-element-length-bounds step task#2, DescribeScalableTargets. Expected HTTP 400 with $.message = "1 validation error detected: Value '[<element of 1600+ chars>]' at 'resourceIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1600, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*]". Actual HTTP 400 with a $.message that starts "1 validati..." but is not that composite text (replay verdict: value_mismatch on $.message). Divergence key service=application-autoscaling|DescribeScalableTargets|status=400->400|keys=$.message.

Cause 2: application-autoscaling-scaling-policy-name-filter-element-length-bounds#task#2, DescribeScalingPolicies, same composite message expected at 'policyNames', same value_mismatch on $.message.
Cause 3: scheduled-action-name-filter-member-length-bound#task#7, DescribeScheduledActions, same composite message expected at 'scheduledActionNames', same value_mismatch on $.message.

Cause 4: predictive-load-metric-resource-label-length-bound#task#8, PutScalingPolicy. Expected HTTP 400, $.__type = 'ValidationException', $.Message = 'Target group <targetgroup/...> is not attached to resource <service/.../...>'. Actual HTTP 200 with __type and Message absent. Divergence key service=application-autoscaling|PutScalingPolicy|status=400->200|keys=$.Message,$.__type,status.

Cause 5: predictive-load-metric-resource-label-length-bound#task#9, DescribeScalingPolicies. Expected 200 with no ScalingPolicies entry; actual 200 with $.ScalingPolicies[0] present (replay detail: "$.ScalingPolicies[0]: extra (expected None, got {...'PolicyType': 'PredictiveScaling', 'PredictiveScalingPolicyConfiguration': {...'ResourceLabel': 'app/.../targetgroup/...'...}, 'Mode': 'ForecastOnly'})"). Divergence key service=application-autoscaling|DescribeScalingPolicies|status=200->200|keys=$.ScalingPolicies[0]. The PolicyARN, ids and CreationTime in that body are per-run values, not requirements — the requirement is that the entry not exist.

Model citations: ResourceIdsMaxLen1600 list @length 0..50 with member ResourceIdMaxLen1600 @length 1..1600 @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$; ResourceLabel @length min 1 max 1023; PutScalingPolicy errors include ValidationException and FailedResourceAccessException (both @httpError 400).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the corpus (replay_wire_corpus).
2. Cause 1: call DescribeScalableTargets with a ResourceIds list containing an element longer than 1600 characters (fixture application-autoscaling-scalable-target-resource-id-filter-element-length-bounds, step task#2). The 400's message is a single-constraint sentence, not the "Member must satisfy constraint: [Member must have length less than or equal to 1600, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ...]" composite.
3. Causes 2 and 3: the same with DescribeScalingPolicies.PolicyNames (application-autoscaling-scaling-policy-name-filter-element-length-bounds#task#2) and DescribeScheduledActions.ScheduledActionNames (scheduled-action-name-filter-member-length-bound#task#7).
4. Cause 4: register an ECS scalable target, then call PutScalingPolicy with PolicyType PredictiveScaling and a PredefinedLoadMetricSpecification whose ResourceLabel exceeds its bound (fixture predictive-load-metric-resource-label-length-bound, step task#8; the metric-pair twin is predictive-metric-pair-resource-label-length-bound#task#8). Observe HTTP 200 instead of 400 ValidationException 'Target group ... is not attached to resource ...'.
5. Cause 5: immediately call DescribeScalingPolicies for that target (step task#9). The policy created in step 4 is listed, where AWS lists none.
