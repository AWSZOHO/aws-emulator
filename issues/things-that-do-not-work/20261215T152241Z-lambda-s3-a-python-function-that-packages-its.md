Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3.lambda-vendored-boto3-puts-and-gets-s3-objects-by-default-endpoint
Issue-Key: lambda__s3.lambda-vendored-boto3-puts-and-gets-s3-objects-by-default-endpoint|_invoke#14|Timeout|response = lam.invoke(FunctionName=name, Payload=json.dumps(event).encode())
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: f639c1c7e9cdee69828e396867706878a68cef13

# lambda__s3: a Python function that packages its own boto3 and calls S3 with no endpoint configured never completes — the invocation lifecycle serves no answer inside the check budget

> _Note: this issue was identified against the code base at commit `f639c1c7e9cdee69828e396867706878a68cef13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: the create-then-invoke lifecycle of a Python function whose deployment package carries the caller's own boto3/botocore, and whose handler builds boto3.client('s3') with no endpoint_url, never produces a result; the check is killed at its 60 s budget having had no answer.

AWS: recorded behavior only (Invoke's Smithy signature says nothing about runtime contents; reference https://docs.aws.amazon.com/lambda/latest/dg/python-package.html). The recorded run creates the function from a zip that contains index.py plus the vendored boto3, botocore, s3transfer, jmespath, dateutil, urllib3 and six trees, waits for State Active, and one Invoke returns a payload in which botocore.__file__ == '/var/task/botocore/__init__.py' (the packaged copy, not a runtime-supplied one), 'read' is the body of the object the runner wrote and 'etag' is that object's ETag; the object the handler wrote with PutObject(ContentType='text/plain') then reads back with that body and that content type. Every S3 call the handler makes resolves S3's DEFAULT endpoint — no endpoint is configured inside the function — and still reaches the same S3 the runner uses.

Emulator: the check produces no response at all within its budget — 'Check timed out after 60.0s', with no traceback and so no operation-level answer to compare. Every wait in this check is budget-aware (create_function retry, the State==Active poll and the invoke retry are all capped by ctx.time_left() minus 5 s), so the check does not spend the budget on fixed sleeps of its own: the time is spent waiting for the emulator inside CreateFunction, the Pending→Active transition, or Invoke. Hypothesis: the in-function SDK is given no emulator endpoint, so the packaged botocore resolves the real s3.<region>.amazonaws.com and the handler's PutObject hangs on egress until the invoke is killed; a large (multi-megabyte vendored-SDK) deployment package not being accepted promptly by CreateFunction is the other candidate. Both are the emulator's: it serves the runtime and the endpoint that runtime resolves.

Why: a client that packages its own AWS SDK — the documented way to pin an SDK version in a Python function — gets no answer at all instead of a result or an error. There is no FunctionError, no error code and no message to act on; the caller simply hangs until its own timeout, which is indistinguishable from a network outage and gives nothing to retry on.

Fix: the lambda service's Invoke/CreateFunction path for the python runtime — the invocation must complete and the runtime it serves must resolve the default AWS endpoints to the emulator for an in-function SDK that configures none (the same surface as the open issue 20261111T040849Z-lambda-s3-the-lambda-node-js-runtime-s-bundled-sdk.md, which covers the Node.js runtime's BUNDLED SDK and does not cover a Python package that vendors its own SDK, nor the endpoint it resolves). If the cost is in accepting the deployment package, it belongs in CreateFunction's code handling.

Traces: lambda__s3.lambda-vendored-boto3-puts-and-gets-s3-objects-by-default-endpoint.

## Evidence
[mismatch] lambda__s3.lambda-vendored-boto3-puts-and-gets-s3-objects-by-default-endpoint
Error: Check timed out after 60.0s

Expected (recorded behavior the check asserts, after CreateFunction(runtime python3.13, handler index.handler, Code.ZipFile=<index.py + vendored boto3/botocore/s3transfer/jmespath/dateutil/urllib3/six>) reaches State 'Active' and one Invoke returns):
- payload['botocore_file'] == '/var/task/botocore/__init__.py'
- payload['read'] == the body the runner put at key 'runner.txt' and payload['etag'] == that PutObject's ETag
- GetObject on the key the handler wrote returns that body with ContentType 'text/plain'

Actual: no answer at all — the check is killed after 60.0s. No FunctionError, no error code, no message, no HTTP status is served for the lifecycle.

Note on attribution: the check's own waits are bounded by ctx.time_left() (_budget_s(ctx, 90.0) around create_function, _budget_s(ctx, 150.0) around the State poll, _budget_s(ctx, 60.0) around invoke), so the budget is consumed waiting on the emulator rather than on fixed sleeps in the check.

## Steps to Reproduce
1. CreateBucket a bucket and create a Lambda execution role allowing s3:PutObject and s3:GetObject on arn:aws:s3:::<bucket>/*.
2. Build a zip holding index.py (handler: boto3.client('s3') with NO endpoint_url, then PutObject(Bucket=event['bucket'], Key=event['put_key'], Body=..., ContentType='text/plain') and GetObject(Bucket=event['bucket'], Key=event['get_key']), returning botocore.__file__, the read body and its ETag) PLUS the caller's own boto3, botocore, s3transfer, jmespath, dateutil, urllib3 and six packages.
3. CreateFunction(Runtime='python3.13', Handler='index.handler', Code={'ZipFile': <that zip>}, Timeout=30, MemorySize=512) and poll GetFunctionConfiguration until State == 'Active'.
4. PutObject 'runner.txt' from the caller, then Invoke the function with {'bucket','put_key','get_key','put_body'}.
   Expected: the invocation returns a payload with botocore_file '/var/task/botocore/__init__.py', the runner's body and ETag, and the key the handler wrote reads back with ContentType 'text/plain'.
   Actual: the lifecycle never completes — no answer within 60 s.
