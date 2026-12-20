Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__dynamodb__ecs.same-bounds-change-is-parameterised-by-namespace-not-special-cased
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 89e7ae535ab64a06c01b32aac3343303780c75dc

# application-autoscaling__dynamodb__ecs: the namespace-parameterised same-bounds RegisterScalableTarget scenario still reaches no verdict — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `89e7ae535ab64a06c01b32aac3343303780c75dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterScalableTarget

## Description
Cause 1 of 1 — the same-bounds registration change is never shown to be parameterised by namespace.
AWS: RegisterScalableTarget applies the same MinCapacity/MaxCapacity rules in every namespace — a registration that sets Min equal to Max, or re-registers an existing target with unchanged bounds, is handled identically for a dynamodb table target and an ecs service target, with no namespace special-casing, and the registered bounds read back from DescribeScalableTargets in both (recorded behavior).
Emulator: the check's process outlived its 60 s budget and was killed, so neither namespace leg reaches a verdict and the parameterised behavior cannot be observed.
Why: a client registering identical bounds cannot tell whether the service accepted, clamped or refused them, and code polling the registered target after the call never completes.
Fix: the RegisterScalableTarget handler's bounds handling shared across namespaces, and whichever dependency in the dynamodb or ecs leg does not settle. The open issue 20261216T201249Z-application-autoscaling-dynamodb-ecs-the-namespace-parameterised-same--r2.md describes the same scenario and is still open; this replay confirms it remains failing on the same check.
Traces: the failing check below.

## Evidence
Error: the check timed out: its process outlived its 60s budget and was killed — no verdict. Expected both the dynamodb and ecs legs of the same-bounds registration to complete and read back identically shaped results.

## Steps to Reproduce
Replay check application-autoscaling__dynamodb__ecs.same-bounds-change-is-parameterised-by-namespace-not-special-cased.
