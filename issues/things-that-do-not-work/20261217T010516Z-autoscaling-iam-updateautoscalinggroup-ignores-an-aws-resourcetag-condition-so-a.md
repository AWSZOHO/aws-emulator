Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__iam.tag-scoped-update-of-a-group-tagged-outside-the-scope-rejected
Issue-Key: autoscaling__iam.tag-scoped-update-of-a-group-tagged-outside-the-scope-rejected|_while_denied#13|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# UpdateAutoScalingGroup ignores an aws:ResourceTag condition, so a group tagged outside the policy scope is never refused

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAutoScalingGroup

## Description
Cause 1 of 1: Auto Scaling does not evaluate resource-tag conditions when authorizing a group mutation.
AWS: when a caller's identity policy allows autoscaling:UpdateAutoScalingGroup only under a condition such as `StringEquals: {"aws:ResourceTag/<key>": "<value>"}`, an UpdateAutoScalingGroup against a group whose tags do not satisfy the condition is refused with HTTP 403 and error code AccessDenied, message of the form `User: <caller-arn> is not authorized to perform: autoscaling:UpdateAutoScalingGroup on resource: <group-arn> because no identity-based policy allows the autoscaling:UpdateAutoScalingGroup action` (fixed text as quoted; <caller-arn> is the signing session and <group-arn> is the requested group). Smithy (autoscaling): UpdateAutoScalingGroup models no authorization-specific error, so the refusal arrives as the service-common AccessDenied — recorded behavior only for the wording.
Emulator: no refusal is ever produced. The check polls for the denial and its process is killed by the suite budget (`Error: Check timed out after 60.0s`), i.e. the tag-scoped grant is inert and the mutation is accepted.
Why: a tag-based guardrail (ABAC) over Auto Scaling groups gives no protection at all on the emulator; code and tests that depend on tag-scoped least privilege behave differently against AWS.
Fix: the authorization step of the autoscaling UpdateAutoScalingGroup handler, which must populate the request context with the target group's resource tags and evaluate the caller's conditions before mutating state.
Traces: autoscaling__iam.tag-scoped-update-of-a-group-tagged-outside-the-scope-rejected.

## Evidence
Expected (AWS): HTTP 403 with error code `AccessDenied` and a message naming the caller session, the action `autoscaling:UpdateAutoScalingGroup` and the group ARN.
Actual (emulator): no refusal at all — the check never leaves its wait for a denial and the suite reports `Error: Check timed out after 60.0s`.

## Steps to Reproduce
1. Create two Auto Scaling groups, one tagged with the key/value the policy condition names and one tagged with a different value.
2. Create a role whose inline policy allows autoscaling:UpdateAutoScalingGroup only when `aws:ResourceTag/<key>` equals the in-scope value; assume it.
3. As that session call UpdateAutoScalingGroup on the out-of-scope group.
4. Observe that the call is served instead of refused with 403 AccessDenied.
