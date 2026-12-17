Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-delete-permission-policy-all-space-arn-invalid-arn-refusal
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-delete-permission-policy-all-space-arn-invalid-arn-refusal wafv2-permission-policy-delete-arn-length-bound wafv2-delete-ip-set-id-length-bound wafv2-get-permission-policy-resource-arn-blank-pattern wafv2-get-rule-group-malformed-arn-same-refusal-at-any-length wafv2-untag-resource-arn-length-edge
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|DeletePermissionPolicy|4xx->4xx|$.Field
Issue-Key: wafv2|DeletePermissionPolicy|4xx->4xx|$.Parameter
Issue-Key: wafv2|DeletePermissionPolicy|4xx->4xx|$.Reason
Issue-Key: wafv2|DeletePermissionPolicy|4xx->4xx|$.__type
Issue-Key: wafv2|DeletePermissionPolicy|4xx->4xx|$.message
Issue-Key: wafv2|DeleteIPSet|4xx->4xx|$.Field
Issue-Key: wafv2|DeleteIPSet|4xx->4xx|$.Reason
Issue-Key: wafv2|DeleteIPSet|4xx->4xx|$.__type
Issue-Key: wafv2|DeleteIPSet|4xx->4xx|$.message
Issue-Key: wafv2|GetPermissionPolicy|4xx->4xx|$.Field
Issue-Key: wafv2|GetPermissionPolicy|4xx->4xx|$.Parameter
Issue-Key: wafv2|GetPermissionPolicy|4xx->4xx|$.Reason
Issue-Key: wafv2|GetPermissionPolicy|4xx->4xx|$.__type
Issue-Key: wafv2|GetPermissionPolicy|4xx->4xx|$.message
Issue-Key: wafv2|GetRuleGroup|4xx->4xx|$.Field
Issue-Key: wafv2|GetRuleGroup|4xx->4xx|$.Parameter
Issue-Key: wafv2|GetRuleGroup|4xx->4xx|$.Reason
Issue-Key: wafv2|GetRuleGroup|4xx->4xx|$.__type
Issue-Key: wafv2|GetRuleGroup|4xx->4xx|$.message
Issue-Key: wafv2|UntagResource|4xx->4xx|$.Field
Issue-Key: wafv2|UntagResource|4xx->4xx|$.Parameter
Issue-Key: wafv2|UntagResource|4xx->4xx|$.Reason
Issue-Key: wafv2|UntagResource|4xx->4xx|$.__type
Issue-Key: wafv2|UntagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 4969611d00509e0d46df4a54fb24b5fd96939771

# Malformed resource ARNs are refused as ValidationException instead of WAFInvalidParameterException RESOURCE_ARN

> _Note: this issue was identified against the code base at commit `4969611d00509e0d46df4a54fb24b5fd96939771`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeletePermissionPolicy

## Description
Five causes, one per operation, all the same fault: WAF answers a request whose resource identifier is unusable with the MODELLED error `WAFInvalidParameterException`, carrying the structured members a client branches on (`Field`, `Reason`, `Parameter`) and a message composed from them. The emulator instead lets the request-boundary validator refuse it as `ValidationException` with a constraint clause, so the error code, the error members and the message are all different. The status (400) is the only thing that agrees.

Message template for this class: `Error reason: <Reason>, field: <Field>, parameter: <Parameter>`, with `__type` `WAFInvalidParameterException` and the three members also present on the body. Fixed text: `Error reason: `, `, field: `, `, parameter: `, and — for a malformed ARN — the `Reason` sentence "The ARN isn't valid. A valid ARN begins with arn: and includes other information separated by colons or slashes." and the `Field` value `RESOURCE_ARN` (a member of `ParameterExceptionField`). Variable: `<Parameter>` is the offending identifier exactly as the request sent it, or the literal `null` when the request carried none. Smithy: `WAFInvalidParameterException` members `message`/`Field` (`ParameterExceptionField`, which includes `RESOURCE_ARN`)/`Parameter`/`Reason`, documented "Your request references an ARN that is malformed, or corresponds to a resource with which a web ACL can't be associated"; the exception is bound to each of the operations below.

Cause 1 of 5: DeletePermissionPolicy with an all-blank `ResourceArn`.
AWS: 400 `WAFInvalidParameterException`, `Field` `RESOURCE_ARN`, `Parameter` the blank string the request sent, `Reason` the malformed-ARN sentence, message composed as above.
Emulator: 400 `ValidationException` with "1 validation error detected: Value '<blanks>' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: .*\\S.*" and no `Field`/`Reason`/`Parameter`.
Why: a client that catches `WAFInvalidParameterException` (and switches on `Field`) does not catch this at all — it surfaces as an unmodelled validation failure — so retry/compensation logic keyed to the modelled error never runs.
Fix: the operation's identifier validation — refuse the ARN in the handler's reference check (the `identifier_refusals` component of this service's state) ahead of the boundary's `@pattern` check, as the other ARN refusals already do.
Traces: wafv2-delete-permission-policy-all-space-arn-invalid-arn-refusal#task#3 (cluster also covers wafv2-permission-policy-delete-arn-length-bound#task#1 and #task#2).

Cause 2 of 5: GetPermissionPolicy with an all-blank `ResourceArn`.
AWS: as cause 1 — `WAFInvalidParameterException` / `RESOURCE_ARN` / malformed-ARN `Reason` / `Parameter` the blank string.
Emulator: `ValidationException` with the `.*\\S.*` pattern clause at `resourceArn`.
Why: as cause 1.
Fix: as cause 1.
Traces: wafv2-get-permission-policy-resource-arn-blank-pattern#task#3.

Cause 3 of 5: GetRuleGroup with an ARN shorter than the modelled minimum (`arn:aws:wafv2:::rrr`).
AWS: `WAFInvalidParameterException`, `Field` `RESOURCE_ARN`, `Parameter` the ARN sent, `Reason` the malformed-ARN sentence — the refusal is the SAME at any length, i.e. WAF judges the ARN's form, not its length.
Emulator: `ValidationException` "1 validation error detected: Value 'arn:aws:wafv2:::rrr' at 'aRN' failed to satisfy constraint: Member must have length greater than or equal to 20".
Why: as cause 1, plus the clause misattributes the problem to length, so a caller that lengthens the ARN still fails.
Fix: as cause 1.
Traces: wafv2-get-rule-group-malformed-arn-same-refusal-at-any-length#task#3 (cluster also covers #task#6).

Cause 4 of 5: UntagResource with a malformed `ResourceARN` at the length edge.
AWS: `WAFInvalidParameterException`, `Field` `RESOURCE_ARN`, `Parameter` the ARN sent, `Reason` the malformed-ARN sentence.
Emulator: `ValidationException` with a length/pattern clause and none of the three members.
Why: as cause 1.
Fix: as cause 1.
Traces: wafv2-untag-resource-arn-length-edge#task#2.

Cause 5 of 5: DeleteIPSet with an empty `Id`.
AWS: a request that leaves out the information the call cannot be made without is refused 400 `WAFInvalidParameterException` with `Field` `RESOURCE_ARN`, `Reason` the malformed-ARN sentence and `Parameter` `null` — WAF resolves the IP set reference before it validates the member's form.
Emulator: 400 `ValidationException` "2 validation errors detected: Value '' at 'id' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$; Value '' at 'id' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: as cause 1.
Fix: as cause 1 — order the reference resolution ahead of the boundary check for this operation.
Traces: wafv2-delete-ip-set-id-length-bound#task#2.

## Evidence
Every cluster diverges on `$.__type` (expected `WAFInvalidParameterException`, got `ValidationException`), on `$.message`, and on the missing `$.Field` / `$.Reason` / `$.Parameter` members.
Cause 1 — expected message "Error reason: The ARN isn't valid. A valid ARN begins with arn: and includes other information separated by colons or slashes., field: RESOURCE_ARN, parameter:                         "; actual "1 validation error detected: Value '                        ' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: .*\\S.*".
Cause 3 — expected the same `Error reason: …, field: RESOURCE_ARN, parameter: arn:aws:wafv2:::rrr`; actual "1 validation error detected: Value 'arn:aws:wafv2:::rrr' at 'aRN' failed to satisfy constraint: Member must have length greater than or equal to 20".
Cause 5 — expected `Field` RESOURCE_ARN, `Parameter` null, `Reason` the malformed-ARN sentence; actual a two-clause ValidationException on 'id'.
Status is 400 in both for all five.

## Steps to Reproduce
1. Call DeletePermissionPolicy with ResourceArn set to a run of spaces (wafv2-delete-permission-policy-all-space-arn-invalid-arn-refusal#task#3). Expect 400 WAFInvalidParameterException with Field RESOURCE_ARN; observe 400 ValidationException.
2. Same input to GetPermissionPolicy (wafv2-get-permission-policy-resource-arn-blank-pattern#task#3).
3. Call GetRuleGroup with ARN 'arn:aws:wafv2:::rrr' (wafv2-get-rule-group-malformed-arn-same-refusal-at-any-length#task#3), and again with a same-shaped but longer malformed ARN (#task#6): WAF gives the identical refusal both times.
4. Call UntagResource with a malformed ResourceARN at the length edge (wafv2-untag-resource-arn-length-edge#task#2).
5. Call DeleteIPSet with Name/Scope valid and Id empty (wafv2-delete-ip-set-id-length-bound#task#2).
6. In each case inspect `__type`, `Field`, `Reason`, `Parameter` and `message`.
