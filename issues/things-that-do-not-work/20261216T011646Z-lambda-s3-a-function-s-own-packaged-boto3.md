Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3.lambda-vendored-boto3-puts-and-gets-s3-objects-by-default-endpoint
Issue-Key: lambda__s3.lambda-vendored-boto3-puts-and-gets-s3-objects-by-default-endpoint|_invoke#14|AssertionError|assert "FunctionError" not in response, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: b013ff125d9e2a91719348cec0032a27b7378160

# lambda__s3: a function's own packaged boto3 resolves S3's real default endpoint and the invocation fails with EndpointConnectionError

> _Note: this issue was identified against the code base at commit `b013ff125d9e2a91719348cec0032a27b7378160`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: a Python function whose deployment package carries the caller's own boto3/botocore, and whose handler builds boto3.client('s3') with NO endpoint_url, cannot reach S3 from inside the execution environment. The invocation now completes (it previously consumed the whole budget) but completes as a handler failure: the packaged botocore resolves S3's real default virtual-hosted endpoint and gets no connection.

AWS: recorded behavior only — Invoke's Smithy signature says nothing about runtime contents (Smithy: Invoke, POST /2015-03-31/functions/{FunctionName}/invocations, output InvocationResponse with StatusCode bound to the HTTP response code and FunctionError bound to the X-Amz-Function-Error header; reference https://docs.aws.amazon.com/lambda/latest/dg/python-package.html). The recording shows an invocation that carries NO FunctionError header and a payload in which botocore.__file__ == '/var/task/botocore/__init__.py' (the packaged copy, not a runtime-supplied one), 'read' is the body of the object the caller wrote and 'etag' is that object's ETag; the object the handler wrote with PutObject(ContentType='text/plain') then reads back from the caller with that body and that content type. Every S3 call the handler makes resolves S3's DEFAULT endpoint — no endpoint is configured inside the function — and still reaches the same S3 the caller uses.

Emulator: Invoke answers with X-Amz-Function-Error: Unhandled and a payload of errorType 'EndpointConnectionError' whose errorMessage is `Could not connect to the endpoint URL: "https://<bucket>.s3.<region>.amazonaws.com/<key>"`. In that message the fixed text is `Could not connect to the endpoint URL: "..."` (botocore's own wording for an unreachable endpoint); the quoted URL is the default virtual-hosted-style S3 URL botocore builds from the request's bucket, the function's region and the object key — the bucket name, key, requestId and stackTrace in the recorded payload are per-run values, not part of the requirement. So the emulator's Lambda execution environment serves a runtime that resolves the real AWS S3 endpoint and announces/offers no route back to the S3 the emulator itself serves, and the first PutObject the handler makes dies there. None of the three assertions is reached (packaged botocore path, the caller's body+ETag read back, and the handler-written object's body+ContentType).

Why: packaging your own AWS SDK is the documented way to pin an SDK version in a Python function, and in AWS such a function needs no endpoint configuration at all — the default endpoint is the right one. Against the emulator the same code fails at runtime with a transport error that looks like a network outage, so every client that vendors an SDK (or simply uses any SDK the emulator does not pre-point at itself) cannot talk to S3 from inside a function, and there is no API-level error to act on: the control-plane call succeeds and only the payload reveals the failure.

Fix: the lambda service's invoke/runtime path — the execution environment it stands up must make the default AWS service endpoints resolve to the emulator for an in-function SDK that configures none (for example by injecting AWS_ENDPOINT_URL/AWS_ENDPOINT_URL_S3 into the sandbox environment, or by resolving `<bucket>.s3.<region>.amazonaws.com` inside the sandbox to the address the emulator is reached on). The open issue 20261111T040849Z-lambda-s3-the-lambda-node-js-runtime-s-bundled-sdk.md covers the Node.js runtime's BUNDLED SDK and does not cover a Python package that vendors its own SDK; the open issue 20261215T152241Z-lambda-s3-a-python-function-that-packages-its.md describes this same check as a 60 s timeout with no answer at all, and its replay key no longer matches — the emulator now answers inside budget, with a FunctionError payload naming the unreachable default endpoint, which is the concrete cause that issue only hypothesised.

Traces: lambda__s3.lambda-vendored-boto3-puts-and-gets-s3-objects-by-default-endpoint.

## Evidence
[mismatch] lambda__s3.lambda-vendored-boto3-puts-and-gets-s3-objects-by-default-endpoint

Error (tail, from the suite report):
  File "check_lambda__s3_lambda_vendored_boto3_puts_and_gets_s3_objects_by_default_endpoint.py", line 207, in _invoke
    assert "FunctionError" not in response, (
  AssertionError: <function-name> raised 'Unhandled': {'errorMessage': 'Could not connect to the endpoint URL: "https://<bucket>.s3.us-west-2.amazonaws.com/function.txt"', 'errorType': 'EndpointConnectionError', 'requestId': '<per-run>', 'stackTrace': ['  File "index.py", line 9, in handler\n    s3.put_object(Bucket=event[\'bucket\'], Key=event[\'put_key\'], ...', ... 'endpoint.py', 'retryhandler.py' ...]}

Expected (recorded behavior the check asserts, after CreateFunction(Runtime='python3.13', Handler='index.handler', Code.ZipFile=<index.py + vendored boto3/botocore/s3transfer/jmespath/dateutil/urllib3/six>) reaches State 'Active' and one Invoke runs):
- the Invoke response carries NO FunctionError (no X-Amz-Function-Error header)
- payload['botocore_file'] == '/var/task/botocore/__init__.py'
- payload['read'] == the body the caller put at key 'runner.txt', and payload['etag'] == that PutObject's ETag
- GetObject on the key the handler wrote returns that body with ContentType 'text/plain'

Actual: the Invoke response carries FunctionError 'Unhandled'. The payload is a botocore EndpointConnectionError raised on the handler's first S3 call (put_object), whose message names the default virtual-hosted S3 URL `https://<bucket>.s3.<region>.amazonaws.com/<key>`. The handler's boto3 client is built with no endpoint_url, so the runtime served it the real AWS endpoint instead of the emulator's. No object is written and none of the read-back assertions is reached.

## Steps to Reproduce
1. CreateBucket a bucket (with CreateBucketConfiguration.LocationConstraint outside us-east-1) and PutBucketTagging on it.
2. Create a Lambda execution role trusting lambda.amazonaws.com with an inline policy allowing s3:PutObject and s3:GetObject on arn:<partition>:s3:::<bucket>/*.
3. Build a zip holding index.py — handler does `s3 = boto3.client('s3')` with NO endpoint_url, then PutObject(Bucket=event['bucket'], Key=event['put_key'], Body=..., ContentType='text/plain') and GetObject(Bucket=event['bucket'], Key=event['get_key']), returning botocore.__file__, the read body and its ETag — PLUS the caller's own boto3, botocore, s3transfer, jmespath, dateutil, urllib3 and six package trees.
4. CreateFunction(Runtime='python3.13', Handler='index.handler', Code={'ZipFile': <that zip>}, Timeout=30, MemorySize=512); poll GetFunctionConfiguration until State == 'Active'.
5. PutObject 'runner.txt' from the caller, then Invoke the function with {'bucket', 'put_key': 'function.txt', 'put_body', 'get_key': 'runner.txt'}.
   Expected: the response carries no FunctionError; the payload reports botocore_file '/var/task/botocore/__init__.py', the caller's body and ETag; and 'function.txt' reads back with ContentType 'text/plain'.
   Actual: the response carries FunctionError 'Unhandled' with errorType 'EndpointConnectionError' and errorMessage `Could not connect to the endpoint URL: "https://<bucket>.s3.<region>.amazonaws.com/function.txt"`; nothing is written to the bucket.
