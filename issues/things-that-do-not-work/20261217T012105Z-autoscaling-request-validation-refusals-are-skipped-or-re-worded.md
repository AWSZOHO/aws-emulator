Issue-Source: trace-sweep-divergence
Issue-Trace: asg-describe-policies-policy-type-character-range
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: asg-describe-policies-policy-type-character-range asg-enable-metrics-granularity-length-bound attach-instances-instance-id-character-range autoscaling-describe-groups-tag-value-filter-character-range
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|DescribePolicies|4xx->2xx|$.ErrorResponse
Issue-Key: autoscaling|DescribePolicies|4xx->2xx|status
Issue-Key: autoscaling|EnableMetricsCollection|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|AttachInstances|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|DescribeAutoScalingGroups|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: 010d2af7ae1110510c581d4d84df721f692c88cb

# Request validation refusals are skipped or re-worded on four Auto Scaling query paths

> _Note: this issue was identified against the code base at commit `010d2af7ae1110510c581d4d84df721f692c88cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePolicies

## Description
Four net-new wire divergences, all in the autoscaling query-protocol input-validation layer: one input that AWS refuses is accepted outright, and three refusals carry the emulator's own prose instead of AWS's message for that error class. They are bundled because they share one root cause family (the request-validation stage of the autoscaling front end runs after, or instead of, the modeled member constraint checks, and emits hand-written text). A fixer must close all FOUR before submitting.

Cause 1 of 4 — DescribePolicies does not validate PolicyTypes member characters (fixture asg-describe-policies-policy-type-character-range, step task#7).
AWS: Smithy: DescribePolicies.PolicyTypes -> PolicyTypes, member XmlStringMaxLen64 @length 1..64 @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$. A PolicyTypes entry that carries a character outside that range is refused, per the recording, with HTTP 400 and ErrorResponse.Error {Type: Sender, Code: ValidationError}, message "Invalid policy type while describing policies: <policyType>" — fixed text "Invalid policy type while describing policies: " followed by the offending PolicyTypes value taken verbatim from the request (in the recording the value is the string "SimpleScaling" plus one out-of-range character).
Emulator: answers HTTP 200 with a normal PoliciesType body and no ErrorResponse at all — the expected $.ErrorResponse subtree is entirely missing.
Why: a client that sends a corrupted or mis-encoded policy-type filter gets a silent empty/unfiltered success instead of a ValidationError, so the bad filter is never surfaced; SDK error handling and any retry/repair path for malformed input is never exercised, and the caller reads the response as an authoritative answer about which policies exist.
Fix: the DescribePolicies handler's input validation in the autoscaling service crate — the PolicyTypes member constraint check must run before the describe executes and must raise the Sender/ValidationError above.
Traces: asg-describe-policies-policy-type-character-range#task#7 (expected 400, got 200).

Cause 2 of 4 — EnableMetricsCollection reports the enum error instead of the length error for an over-long Granularity (fixture asg-enable-metrics-granularity-length-bound, step task#6).
AWS: Smithy models EnableMetricsCollection.Granularity as required XmlStringMaxLen255; the recorded behavior shows the service applying a tighter length bound to this member and, crucially, applying the length check BEFORE the valid-value check. Recorded behavior only: HTTP 400, Code ValidationError, message "1 validation error detected: Value '<granularity>' at 'granularity' failed to satisfy constraint: Member must have length less than or equal to 63" — fixed text is the standard "N validation error(s) detected: Value '...' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <limit>" frame; the quoted value is the Granularity from the request, the member path is 'granularity', and the limit is the service's bound (63 in the recording).
Emulator: HTTP 400 with the right code but the message "Valid metrics granularity type is: [1Minute]." — it skips the length constraint and answers with its valid-value message.
Why: the client is told its granularity is an unrecognised value when the actual fault is that the string is too long, so a caller that trims/validates on the reported fault fixes the wrong thing; validation ordering (constraint checks before business enumeration) is part of the contract clients parse.
Fix: EnableMetricsCollection's input validation — run the Granularity length/charset constraint before the granularity enumeration check and emit the standard validation-error frame.
Traces: asg-enable-metrics-granularity-length-bound#task#6 (message value_mismatch, status 400 both sides).

Cause 3 of 4 — AttachInstances re-words the invalid-instance-id refusal (fixture attach-instances-instance-id-character-range, step task#9).
AWS: Smithy: AttachInstances.InstanceIds -> InstanceIds, member XmlStringMaxLen19 @length 1..19 @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$. For an instance id that is syntactically unacceptable the recording shows HTTP 400, Code ValidationError, message "Invalid Instance ID(s): [<id>] specified" — fixed text "Invalid Instance ID(s): [" ... "] specified", with the bracketed content being the offending instance id(s) from the request (the recording's id ends in a tab character; the id itself is a request value, not part of the template).
Emulator: HTTP 400 with the same code but the message "Instance [<id>] is invalid." — different fixed text, singular, and with a trailing period AWS does not use.
Why: clients and tooling match on this message text to distinguish a malformed id from a not-found or wrong-state instance; the re-worded form breaks that match and makes the emulator's refusal unrecognisable to code written against AWS.
Fix: the AttachInstances handler's instance-id validation / error serialization.
Traces: attach-instances-instance-id-character-range#task#9 (message value_mismatch, status 400 both sides).

Cause 4 of 4 — DescribeAutoScalingGroups reports the wrong member path and un-nested constraint for a filter-value pattern violation (fixture autoscaling-describe-groups-tag-value-filter-character-range, steps task#1 and task#2).
AWS: Smithy: DescribeAutoScalingGroups.Filters -> Filters, Filter.Values -> Values, member XmlString @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$. A filter value containing an out-of-range character is refused with HTTP 400, Code ValidationError, and the message "1 validation error detected: Value at 'filters.<n>.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy regular expression pattern: <pattern>]" — the reported path stops at the LIST member ('filters.<n>.member.values', with <n> the 1-based index of the offending filter) and the element-level rule is NESTED inside "Member must satisfy constraint: [ ... ]".
Emulator: HTTP 400, same code, but the message "1 validation error detected: Value at 'filters.1.member.values.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" — it descends to the individual element ('...values.<i>.member') and omits the "Member must satisfy constraint: [...]" wrapper. The pattern text itself matches; only the path depth and the wrapper differ. The <n>/<i> indices are request-derived values, not part of the fixed text.
Why: the member path in a validation error is what a client uses to point the user at the offending field; reporting a deeper path than AWS does (and dropping the nested-constraint wrapper) means any consumer that parses or asserts on that path disagrees with the real service for every list-of-list constraint violation.
Fix: the shared constraint-violation message builder used by the autoscaling query front end — collapse nested list-member violations to the list member's path and wrap the inner rule in "Member must satisfy constraint: [ ... ]".
Traces: autoscaling-describe-groups-tag-value-filter-character-range#task#1 and #task#2 (message value_mismatch, status 400 both sides).

Not covered by any open issue: 20261209T103655Z-autoscaling-autoscalinggroupname-charset-check-missing-on-notification-standby-and.md concerns the autoScalingGroupName charset check on the notification/standby/refresh paths, and the 20261217T004809Z application-autoscaling validation-message issues are a different service; neither owns these four replay keys (the replay report reports no owner for them).

## Evidence
Replay of trace set simparity-wire-aws-v1 (209 fixtures, 2324 steps, 34 mismatched) — four clusters with no stub_path and no owned_by:

1) asg-describe-policies-policy-type-character-range#task#7 — DescribePolicies — expected status 400, actual 200. detail: "status: expected 400, got 200 / $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'ValidationError', 'Message': 'Invalid policy type while describing policies: SimpleScaling<out-of-range char>'}, 'RequestId': '<shaped-not-asserted>'}, got None)".

2) asg-enable-metrics-granularity-length-bound#task#6 — EnableMetricsCollection — 400 vs 400. detail: "$.ErrorResponse.Error.Message: value_mismatch (expected \"1 validation error detected: Value '1Minutemmmm...' at 'granularity' failed to satisfy constraint: Member must have length less than or equal to 63\", got 'Valid metrics granularity type is: [1Minute].')".

3) attach-instances-instance-id-character-range#task#9 — AttachInstances — 400 vs 400. detail: "$.ErrorResponse.Error.Message: value_mismatch (expected 'Invalid Instance ID(s): [i-0a1b2c3d4e5f6a7\\t] specified', got 'Instance [i-0a1b2c3d4e5f6a7\\t] is invalid.')".

4) autoscaling-describe-groups-tag-value-filter-character-range#task#1 (also #task#2) — DescribeAutoScalingGroups — 400 vs 400. detail: "$.ErrorResponse.Error.Message: value_mismatch (expected \"1 validation error detected: Value at 'filters.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*]\", got \"1 validation error detected: Value at 'filters.1.member.values.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*\")".

Model facts used (services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/smithy-model/com-amazonaws-autoscaling-autoscaling-2011-01-01.json): PolicyTypes.member -> XmlStringMaxLen64 @length 1..64 + @pattern; InstanceIds.member -> XmlStringMaxLen19 @length 1..19 + @pattern; Filter.Values -> Values, member XmlString @pattern; EnableMetricsCollection.Granularity required, XmlStringMaxLen255 (the 63 bound and the check ordering are recorded behavior only).

## Steps to Reproduce
Replay the simparity-wire-aws-v1 corpus against the emulator, or exercise each path directly against the autoscaling endpoint:
1. Cause 1: CreateAutoScalingGroup, then DescribePolicies with PolicyTypes.member.1 set to a policy-type string containing a character outside [\u0020-\uD7FF\uE000-\uFFFD...] (e.g. "SimpleScaling" + U+FFFD). Expect 400 Sender/ValidationError "Invalid policy type while describing policies: <value>"; observe 200 with a normal PoliciesType body. (fixture asg-describe-policies-policy-type-character-range step task#7)
2. Cause 2: EnableMetricsCollection on an existing group with Granularity set to a 64-character string beginning "1Minute". Expect 400 ValidationError "1 validation error detected: Value '<granularity>' at 'granularity' failed to satisfy constraint: Member must have length less than or equal to 63"; observe "Valid metrics granularity type is: [1Minute]." (fixture asg-enable-metrics-granularity-length-bound step task#6)
3. Cause 3: AttachInstances on an existing group with InstanceIds.member.1 = an instance id containing a tab character. Expect 400 ValidationError "Invalid Instance ID(s): [<id>] specified"; observe "Instance [<id>] is invalid." (fixture attach-instances-instance-id-character-range step task#9)
4. Cause 4: DescribeAutoScalingGroups with Filters.member.1.Name=tag-value and Filters.member.1.Values.member.1 containing an out-of-range character. Expect the validation message to name 'filters.1.member.values' and wrap the rule as "Member must satisfy constraint: [Member must satisfy regular expression pattern: ...]"; observe the path 'filters.1.member.values.1.member' and the unwrapped rule. (fixture autoscaling-describe-groups-tag-value-filter-character-range steps task#1, task#2)
