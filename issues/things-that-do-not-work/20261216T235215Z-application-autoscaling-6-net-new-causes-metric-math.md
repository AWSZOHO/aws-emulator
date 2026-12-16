Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling.metric-math-policy-without-exactly-one-returned-query-rejected application-autoscaling.scaling-policy-listing-caps-each-page-at-ten-policies application-autoscaling.scheduled-action-listing-serves-page-sizes-outside-one-to-fifty application-autoscaling.scheduled-action-listing-shorter-than-the-target-ends-without-a-page-token application-autoscaling.spot-fleet-registration-floor-raises-the-request-target-capacity application-autoscaling.tag-key-or-value-over-its-length-limit-rejected
Issue-Shape-Id: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Key: application-auto-scaling|PutScalingPolicy|NotImplemented
Issue-Key: application-autoscaling.scaling-policy-listing-caps-each-page-at-ten-policies|run#18|AssertionError|assert len(first["ScalingPolicies"]) == 10 and token, (
Issue-Key: application-auto-scaling|DescribeScheduledActions|ValidationException
Issue-Key: application-autoscaling.scheduled-action-listing-shorter-than-the-target-ends-without-a-page-token|run#12|AssertionError|assert not page.get("NextToken"), (
Issue-Key: application-autoscaling.spot-fleet-registration-floor-raises-the-request-target-capacity|_poll#23|Timeout|time.sleep(delay)
Issue-Key: application-autoscaling.tag-key-or-value-over-its-length-limit-rejected|run#14|AssertionError|assert over_key == (
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Commit: 89e7ae535ab64a06c01b32aac3343303780c75dc

# application-autoscaling: 6 net-new causes — metric-math target tracking is a NotImplemented stub, DescribeScalingPolicies does not cap a page at ten, DescribeScheduledActions both over-validates MaxResults and tokens a short page, the spot-fleet registration floor reaches no verdict, and the tag-length refusal uses emulator wording

> _Note: this issue was identified against the code base at commit `89e7ae535ab64a06c01b32aac3343303780c75dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
Six distinct root causes in the application-autoscaling control plane, all grounded in failing behavioral checks. Each must be closed before this issue is submitted.

Cause 1 of 6 — PutScalingPolicy refuses every metric-math target-tracking policy as an unimplemented scaffold (check: application-autoscaling.metric-math-policy-without-exactly-one-returned-query-rejected).
AWS: PutScalingPolicy accepts a TargetTrackingScalingPolicyConfiguration whose CustomizedMetricSpecification carries a Metrics list (CloudWatch metric-math queries), mints the policy's two alarms (High/Low) over those same queries with Period 60, and refuses a Metrics list that does not have exactly one ReturnData=true element with HTTP 400 FailedResourceAccessException and the message "Unable to create alarms for scaling policy <PolicyName> due to reason: Exactly one element of the metrics list should return data." — fixed text, with <PolicyName> taken from the request; CloudWatch may append a trailing " (Service: ...)" request detail that is not part of the requirement. Smithy: PutScalingPolicy errors include FailedResourceAccessException (client, httpError 400) and ValidationException; its input member TargetTrackingScalingPolicyConfiguration carries CustomizedMetricSpecification.
Emulator: every such call answers HTTP 501-class NotImplemented — "operation PutScalingPolicy with a CustomizedMetricSpecification metric math query is scaffolded but not implemented in this emulator" — so neither the accepted path nor the refusal exists.
Why: a client cannot create a metric-math target-tracking policy at all, and a client that relies on the FailedResourceAccessException refusal to validate its query set sees an unknown error class instead.
Fix: the PutScalingPolicy handler — the metric-math branch of its CustomizedMetricSpecification validation and alarm minting.

Cause 2 of 6 — DescribeScalingPolicies does not cap a page at ten policies (check: application-autoscaling.scaling-policy-listing-caps-each-page-at-ten-policies).
AWS: with 11 policies on one scalable target, a listing with no MaxResults returns exactly 10 ScalingPolicies plus a NextToken, and the continuation returns the remaining 1 with no token; MaxResults=50 is also served as 10 plus a token, because the service caps a scaling-policy page at ten regardless of the requested size (recorded behavior only — Smithy: DescribeScalingPolicies is @paginated(items=ScalingPolicies, pageSize=MaxResults) and MaxResults is a plain integer with no @range).
Emulator: the default page held all 11 policies with NextToken absent.
Why: a client that sizes its work on the service's page cap, or that tests NextToken presence to know more results exist, gets one over-large page and never exercises continuation; paginator-driven code silently behaves differently than against AWS.
Fix: the DescribeScalingPolicies handler's pagination (page-size clamp and NextToken emission).

Cause 3 of 6 — DescribeScheduledActions refuses a MaxResults outside 1..50 that AWS serves (check: application-autoscaling.scheduled-action-listing-serves-page-sizes-outside-one-to-fifty).
AWS: DescribeScheduledActions serves MaxResults=51 exactly like 50 (every scheduled action of the target, no NextToken) and MaxResults=0 as an empty page with no NextToken — the documented 1-to-50 range is not enforced on the wire. Smithy: DescribeScheduledActions.MaxResults targets MaxResults, a plain integer with NO @range constraint, so no validation refusal is modeled for it.
Emulator: HTTP 400 ValidationException "Value '51' at 'maxResults' failed to satisfy constraint: Member must be between 1 and 50" (the '51' is the request's value; the rest is the emulator's generic range template).
Why: a client passing a page size above 50 (or 0) gets its listing refused where AWS answers it, so a working paging loop errors out.
Fix: the DescribeScheduledActions input validation — drop the unmodeled MaxResults range check.

Cause 4 of 6 — DescribeScheduledActions returns a NextToken on a page shorter than the stored set (check: application-autoscaling.scheduled-action-listing-shorter-than-the-target-ends-without-a-page-token).
AWS: with 4 scheduled actions registered, MaxResults=1 returns exactly 1 distinct action and NO NextToken, and MaxResults=3 returns 3 with no token — a truncated DescribeScheduledActions page ends the listing (recorded behavior only; the model binds NextToken but the service does not emit one here).
Emulator: MaxResults=1 over 4 actions carried a NextToken.
Why: a client paginating scheduled actions keeps following a token AWS never hands out, re-reading or looping where AWS stops after one page.
Fix: the DescribeScheduledActions handler's NextToken emission.

Cause 5 of 6 — the Spot Fleet registration-floor scenario reaches no verdict (check: application-autoscaling.spot-fleet-registration-floor-raises-the-request-target-capacity).
AWS: registering ResourceId spot-fleet-request/<SpotFleetRequestId> in the ec2 namespace on dimension ec2:spot-fleet-request:TargetCapacity with a MinCapacity above the request's current TargetCapacity raises that request's TargetCapacity to the floor, and records exactly one Successful scaling activity whose Cause is "minimum capacity was set to <MinCapacity>" and whose Description is "Setting target capacity to <MinCapacity>." — fixed text with <MinCapacity> taken from the registration (recorded behavior).
Emulator: the check is killed at its budget ("Check timed out after 60.0s") with no verdict — the scenario never settles, so the floor enforcement and its activity are never observable.
Why: a client registering a Spot Fleet target never sees its fleet raised to the registered floor, and the registration activity it polls for never appears.
Fix: the ec2 spot-fleet-request branch of RegisterScalableTarget's floor enforcement and the scaling-activity recording behind it, plus whichever call in the scenario does not settle.

Cause 6 of 6 — the over-length tag key/value refusal message is emulator-authored (check: application-autoscaling.tag-key-or-value-over-its-length-limit-rejected).
AWS: TagResource with a 129-character key is refused HTTP 400 ValidationException with "1 validation error detected: Value '{<key>=<value>}' at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]", and a 257-character value with "1 validation error detected: Value '{<key>=<value>}' at 'tags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0]". Everything outside the angle brackets is fixed text; <key>=<value> is the rejected map entry rendered from the request. Smithy: TagMap key -> TagKey @length min 1 max 128, value -> TagValue @length min 0 max 256; error ValidationException (client, httpError 400).
Emulator: ValidationException with "Value '<key>' at 'tags' failed to satisfy constraint: Member must have length between 1 and 128, inclusive" — it drops the "1 validation error detected: " prefix, renders only the bare key instead of the {key=value} map entry, and substitutes a generic "between N and M, inclusive" template for AWS's "Map keys must satisfy constraint: [...]" / "Map value must satisfy constraint: [...]" list. This is the same refusal-wording family as the already-fixed 20261031T230626Z-application-autoscaling-6-client-error-refusal-messages-use.md, which did not cover the TagResource tag-length class.
Why: a client that matches on AWS's validation wording (or counts the detected errors) does not recognise the refusal.
Fix: the TagResource validation's ValidationException message rendering for map key/value length violations.

## Evidence
Cause 1: botocore ClientError (NotImplemented) "operation PutScalingPolicy with a CustomizedMetricSpecification metric math query is scaffolded but not implemented in this emulator"; expected ('FailedResourceAccessException', 'Unable to create alarms for scaling policy <name> due to reason: Exactly one element of the metrics list should return data.', 400) for the no-returned-query and two-returned-query cases, and acceptance with 2 alarms for the valid one.
Cause 2: AssertionError "the default page held 11 policies with NextToken absent; eleven policies page as ten plus a token"; expected 10 + NextToken, then 1 with no token.
Cause 3: botocore ValidationException "An error occurred (ValidationException) when calling the DescribeScheduledActions operation: Value '51' at 'maxResults' failed to satisfy constraint: Member must be between 1 and 50"; expected the three registered actions listed with no NextToken.
Cause 4: AssertionError "MaxResults=1 over 4 actions carried a NextToken; a short page ends the listing"; expected 1 action and no token.
Cause 5: "Check timed out after 60.0s" — no verdict; expected the fleet's TargetCapacity raised 0 -> 1 and activities == [('minimum capacity was set to 1', 'Setting target capacity to 1.')].
Cause 6: AssertionError "a 129-character tag key was refused with ('ValidationException', \"Value 'kkk…k' at 'tags' failed to satisfy constraint: Member must have length between 1 and 128, inclusive\")"; expected the "1 validation error detected: Value '{<key>=v}' at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]" wording.

## Steps to Reproduce
Replay the behavioral suite checks listed in trace_ids against the emulator. Individually: (1) register an ecs scalable target and PutScalingPolicy a TargetTracking policy whose CustomizedMetricSpecification uses a Metrics list; (2) put 11 StepScaling policies on one target and call DescribeScalingPolicies with no MaxResults and with MaxResults=50; (3) put 3 scheduled actions on a dynamodb target and call DescribeScheduledActions with MaxResults=51 and MaxResults=0; (4) put 4 scheduled actions and call DescribeScheduledActions with MaxResults=1 and MaxResults=3; (5) RequestSpotFleet with TargetCapacity 0, register spot-fleet-request/<id> on ec2:spot-fleet-request:TargetCapacity with MinCapacity=1, then read the request's TargetCapacity and DescribeScalingActivities; (6) TagResource a registered target ARN with a 129-character key, then with a 257-character value.
