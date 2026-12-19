Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sts.lambda-layer-boto3-shadows-the-runtime-sdk-and-reaches-sts-by-default
Issue-Key: lambda__sts.lambda-layer-boto3-shadows-the-runtime-sdk-and-reaches-sts-by-default|_invoke#8|Timeout|response = lam.invoke(FunctionName=name, Payload=json.dumps(event).encode())
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 986b7f2d6e7f25f95f946bb08dce5f295d31bd82

# lambda__sts: the boto3-layer-shadowing check never completes — the scenario hangs and is cut off at its 60 s budget with no AWS call result

> _Note: this issue was identified against the code base at commit `986b7f2d6e7f25f95f946bb08dce5f295d31bd82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: the in-function-SDK scenario that attaches a boto3 layer over the runtime's bundled SDK and calls STS from the handler never reaches a verdict — the check is cut off at its 60 second budget.

AWS: recorded behavior only. The check has no AWS-call assertion to cite because it never got far enough to make one; the recording it replays completes within the budget, publishing a layer containing boto3, creating a function that imports it, and invoking the function so the layered boto3 shadows the runtime SDK and reaches STS on the default endpoint. The requirement is only that the sequence completes — layer publish, function create, invoke, STS answer — within the same budget the recording did.

Emulator: the replay reports only 'Check timed out after 60.0s'. No status, error code or message was produced, so which step hangs is not attributable from the replay output alone; the most likely candidates are the PublishLayerVersion/CreateFunction wait for the function to become Active, or the invoke itself not returning.

Why: a client doing the ordinary thing — shipping its own boto3 in a layer so the handler uses a pinned SDK version — gets a call that does not return rather than a result or a refusal, and nothing tells it why.

Fix: whichever of the layer-attach, function-activation or invoke paths does not complete for a function whose layer shadows the runtime SDK; instrument the invoke path for this scenario so it either answers or refuses within the budget.

Note for the fixer: the only evidence here is a budget timeout, so confirm first that the hang is the emulator's and not the replay runner's before treating it as a defect — if the step that hangs turns out to be the runner's own setup rather than an emulator call, close this as not-a-defect rather than patching around it.

## Evidence
Failing check lambda__sts.lambda-layer-boto3-shadows-the-runtime-sdk-and-reaches-sts-by-default
Expected: the scenario completes — a layer carrying boto3 is published, a function importing it is created and becomes Active, the invoke returns, and the handler's STS call answers on the default endpoint.
Actual, verbatim from the replay report: 'Error: Check timed out after 60.0s' — no HTTP status, no error code and no error message were recorded, and no assertion inside the check was reached.

## Steps to Reproduce
1. Publish a Lambda layer whose contents include a boto3 distribution.
2. Create a Python function that attaches that layer and whose handler imports boto3 and calls sts:GetCallerIdentity against the default endpoint.
3. Wait for the function to reach State=Active and invoke it.
4. Observe the sequence does not complete within 60 s; nothing answers and nothing is refused.
