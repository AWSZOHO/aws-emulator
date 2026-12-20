Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sts.lambda-layer-boto3-shadows-the-runtime-sdk-and-reaches-sts-by-default
Issue-Key: lambda__sts.lambda-layer-boto3-shadows-the-runtime-sdk-and-reaches-sts-by-default|_invoke#8|Timeout|response = lam.invoke(FunctionName=name, Payload=json.dumps(event).encode())
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: e124e678cad51bffe60ed16971de3996aef13069

# lambda__sts: a function whose layer vendors boto3 never completes its invoke within the check budget, so the layer-shadowing and default STS endpoint resolution contract is unreachable

> _Note: this issue was identified against the code base at commit `e124e678cad51bffe60ed16971de3996aef13069`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
This issue has exactly ONE root cause.

Cause 1 of 1: the publish-layer / create-function / invoke sequence for a layer that vendors a whole boto3 distribution does not settle, so the scenario reaches no verdict.

AWS: recorded behavior only — the lambda and sts models say nothing about layer precedence or sandbox SDK resolution, so the requirement comes from the recording (and from https://docs.aws.amazon.com/lambda/latest/dg/packaging-layers.html, which fixes that a layer's `python/` directory is placed on the interpreter's path ahead of the runtime's own copy). A python3.13 function with a layer that publishes boto3/botocore under `python/` must, when invoked, import the LAYER's packages: `boto3.__file__` is `/opt/python/boto3/__init__.py` and `botocore.__file__` is `/opt/python/botocore/__init__.py`, the reported boto3 version is the one the layer vendored, and a GetCallerIdentity made with that SDK through default endpoint resolution answers the function's role session ARN `arn:<partition>:sts::<account>:assumed-role/<role-name>/<function-name>` — `arn:`, `:sts::` and `assumed-role/` are fixed text, the partition/account come from the caller identity and the role and function names from the request. The whole sequence (PublishLayerVersion, CreateFunction, wait for State=Active, Invoke) completes well inside the check's budget.

Emulator: the check is killed with `Check timed out after 60.0s`, so none of those reads is answered in time and nothing about layer precedence or the STS identity is verified. The only thing the replay establishes is non-completion; the report carries no further diagnosis. Hypothesis: publishing and then mounting a layer that contains an entire vendored boto3 tree (thousands of files) is slow enough that the function never reaches State=Active, or the invoke itself does not return, within the budget — the fix must establish which step stalls.

Why: a function that ships its own pinned SDK in a layer — a very common packaging pattern — cannot be exercised at all. A caller gets no response, so it can neither confirm that the layer's SDK shadows the runtime's nor that calls made with it resolve to the service and run as the function's role session; the whole layer-shadowing behaviour is unobservable rather than merely wrong.

Fix: the layer publish/mount path and the invoke path for large layer contents — PublishLayerVersion must accept and materialise a many-file layer, the function must reach State=Active, and Invoke must answer, inside a normal client timeout; then `/opt/python` must precede the runtime's own site-packages on the interpreter path so the layer's boto3/botocore win.

Traces: lambda__sts.lambda-layer-boto3-shadows-the-runtime-sdk-and-reaches-sts-by-default

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `### lambda__sts`, check `lambda__sts.lambda-layer-boto3-shadows-the-runtime-sdk-and-reaches-sts-by-default` [mismatch]:

  Error: Check timed out after 60.0s

No assertion was reached, so every expectation below is unverified:
- got['boto3_file'] == '/opt/python/boto3/__init__.py'
- got['botocore_file'] == '/opt/python/botocore/__init__.py'
- got['boto3_version'] == the version the layer vendored
- got['arn'] == 'arn:<partition>:sts::<account>:assumed-role/<role-name>/<function-name>'

The check's own waits are 150 s for State=Active and 60 s for the invoke retry loop, so it cannot finish inside the harness budget unless the emulator answers each step promptly. The role name, function name and account id in the expected ARN are per-run values filling the template; the fixed text is `arn:`, `:sts::`, `assumed-role/` and the `<role>/<function>` session-name shape.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. PublishLayerVersion with a zip that contains a complete boto3 distribution (boto3, botocore, s3transfer, jmespath, dateutil, urllib3, six) under `python/`.
3. CreateFunction (Runtime python3.13, Handler index.handler) with that layer attached, and wait for State=Active.
4. Invoke the function with a handler that returns boto3.__file__, botocore.__file__, boto3.__version__ and the Arn from sts.get_caller_identity().
   Expect: a response within a normal client timeout, with boto3.__file__ == '/opt/python/boto3/__init__.py', botocore.__file__ == '/opt/python/botocore/__init__.py', the layer's boto3 version, and Arn == 'arn:<partition>:sts::<account>:assumed-role/<role-name>/<function-name>'.
   Observe: the sequence does not complete — the check is killed at 60 s with no response. Identify whether PublishLayerVersion, the wait for State=Active, or the Invoke is the step that stalls.
5. Replay lambda__sts.lambda-layer-boto3-shadows-the-runtime-sdk-and-reaches-sts-by-default; it must pass before this issue is closed.
