Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected
Issue-Key: dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected|_invoke#14|Timeout|response = lam.invoke(FunctionName=name, Payload=json.dumps(event).encode())
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4164067afb2d4b8914a00ca1f30f1ee669c19977

# Lambda function packaging its own vendored boto3 never completes a DynamoDB conditional put within the check budget

> _Note: this issue was identified against the code base at commit `4164067afb2d4b8914a00ca1f30f1ee669c19977`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
Cause 1 of 1: a Lambda function whose deployment package bundles the caller's own boto3/botocore (a multi-megabyte ZipFile) plus a one-file handler never reaches a decoded invoke result — the check runs out of its 60 s budget with no response.
Failing check id: dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected
AWS: recorded behavior only for the timings; the recording shows CreateFunction accepting the vendored-SDK ZipFile, the function reaching State=Active, and two Invokes returning promptly. The DynamoDB behavior the function exercises IS modelled: Smithy (com-amazonaws-dynamodb-dynamodb-20120810) binds ConditionalCheckFailedException (client, HTTP 400) to PutItem, so a PutItem with ConditionExpression attribute_not_exists(pk) on a key that already exists is refused with code ConditionalCheckFailedException and message "The conditional request failed" (fixed text, no variable part) and leaves the stored item unchanged, while the first put succeeds; the in-function botocore reports its own module path under /var/task, proving the packaged SDK — not a runtime-provided one — made the call.
Emulator: the check never gets that far. It ends as "Check timed out after 60.0s", i.e. one of CreateFunction with a large ZipFile, the Pending->Active transition, or the first Invoke of that package does not complete. Sibling in-function-SDK checks on the same services that do NOT vendor an SDK complete well inside the same budget, so the distinguishing input is the size/content of the deployment package.
Why: any customer packaging their own SDK (or any other sizeable dependency tree) in the function zip sees creation or invocation hang instead of returning, so nothing downstream of it — here, the ConditionalCheckFailedException path taken from inside the function — can be exercised at all.
Fix: the Lambda CreateFunction code-package handling and the invoke path (package storage/unpack and the runtime bootstrap that mounts /var/task) must complete in bounded time for multi-megabyte packages; the state machine must still reach Active and Invoke must answer. Nothing in this cause asks for a behavior change to DynamoDB PutItem itself.

## Evidence
dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected
  expected: first Invoke -> {"botocore_file": "/var/task/botocore/__init__.py", "code": null, "message": null}; second Invoke on the same pk -> code "ConditionalCheckFailedException", message "The conditional request failed"; GetItem(ConsistentRead) still shows {"pk":{"S":"<pk>"},"v":{"S":"first"}}.
  actual:   Error: Check timed out after 60.0s — no Invoke result was ever decoded. The check's own waits (role propagation up to 90 s, Pending->Active up to 150 s, invoke retry up to 60 s) were all still outstanding when the harness budget ended.
  Contrast: other dynamodb__lambda checks in the suite pass (36/38 for the service), and the only other failure there is an already-filed compiled-runtime issue, so the generic create/invoke path works — the vendored multi-megabyte ZipFile is what this check adds.

## Steps to Reproduce
1. CreateTable sim2real-sdkzipddb-* with pk(HASH, S), BillingMode PAY_PER_REQUEST; wait ACTIVE.
2. Create an IAM role trusting lambda.amazonaws.com with an inline policy allowing dynamodb:PutItem on the table ARN.
3. Build a zip containing index.py (a handler that does boto3.client('dynamodb').put_item(..., ConditionExpression='attribute_not_exists(pk)')) PLUS the whole of boto3, botocore, s3transfer, jmespath, dateutil, urllib3 and six (several MB).
4. CreateFunction runtime python3.13, Handler index.handler, Code={'ZipFile': <that zip>}, Timeout 30, MemorySize 512; poll GetFunctionConfiguration until State=Active.
5. Invoke twice with {"table": <table>, "pk": <pk>, "value": "first"} then "second".
   Observed: the sequence does not produce a decoded invoke payload within 60 s.
