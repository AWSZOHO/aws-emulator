Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__lambda.runtime-document-client-get-query-batch-get-return-plain-values dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected
Issue-Key: dynamodb__lambda.runtime-document-client-get-query-batch-get-return-plain-values|run#25|AssertionError|assert "error" not in out, f"the document client call failed: {out!r}"
Issue-Key: dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected|_invoke#14|Timeout|response = lam.invoke(FunctionName=name, Payload=json.dumps(event).encode())
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# dynamodb__lambda: the Node runtime's bundled AWS SDK DynamoDB document client cannot load, and a vendored-boto3 conditional put never completes

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Two net-new causes where a function's own SDK cannot talk to DynamoDB.

Cause 1 of 2: the Node runtime's bundled @aws-sdk DynamoDB document client fails to initialise, reading a package.json from the filesystem root.
AWS: recorded behavior only — a nodejs function that imports DynamoDBDocumentClient from the runtime's bundled SDK can get/query/batch-get and receives plain unmarshalled JavaScript values.
Emulator: the handler failed with {'error': 'Error', 'message': "ENOENT: no such file or directory, open '/package.json'"} — the bundled SDK resolves its package metadata at '/' instead of its own module directory.
Why: no Node function can use the document client at all; every DynamoDB access through the runtime-provided SDK fails at import/instantiation.
Fix: the Node runtime's bundled-SDK packaging/module resolution in the execution environment.
Traces: dynamodb__lambda.runtime-document-client-get-query-batch-get-return-plain-values

Cause 2 of 2: a Python function using its own packaged boto3 to do a conditional PutItem never produces a result.
AWS: recorded behavior only — a conditional PutItem on an existing key is refused with ConditionalCheckFailedException and the handler returns that refusal.
Emulator: the check ran out its 60 s budget with no answer. Hypothesis: the vendored-boto3 call path does not reach the DynamoDB endpoint from inside the sandbox.
Fix: the sandbox's outbound AWS endpoint path used by a function's own packaged boto3.
Traces: dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected

Related open issue 20261216T011646Z-lambda-s3-a-function-s-own-packaged-boto3.md covers an S3 check in another service and does not carry either check above.

## Evidence
Cause 1 — AssertionError: the document client call failed: {'error': 'Error', 'message': "ENOENT: no such file or directory, open '/package.json'"}.
Cause 2 — Error: Check timed out after 60.0s.

## Steps to Reproduce
1. Deploy a nodejs22.x function that imports { DynamoDBDocumentClient } from the runtime's bundled @aws-sdk/lib-dynamodb and performs Get/Query/BatchGet; Invoke it — AWS returns plain unmarshalled values.
2. Deploy a python function packaging its own boto3, PutItem a key, then PutItem the same key with ConditionExpression attribute_not_exists(pk); Invoke — AWS: ConditionalCheckFailedException returned by the handler.
