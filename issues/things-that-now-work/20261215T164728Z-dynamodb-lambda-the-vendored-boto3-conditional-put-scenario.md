Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected
Issue-Key: dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected|_invoke#14|Timeout|response = lam.invoke(FunctionName=name, Payload=json.dumps(event).encode())
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: eef9a5bb5b58fd477d52fad170026b48c488cfc0

# dynamodb__lambda: the vendored-boto3 conditional-put scenario never reaches a verdict — a python3.13 function packaged with its own boto3 hangs the check to the 60 s cap

> _Note: this issue was identified against the code base at commit `eef9a5bb5b58fd477d52fad170026b48c488cfc0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: a Lambda function whose deployment package carries its own boto3/botocore never completes the create-then-invoke round trip, so the in-function SDK path produces no observable result at all.
Failing check id: dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected.
AWS: Smithy (com.amazonaws.dynamodb#DynamoDB_20120810): PutItem models ConditionalCheckFailedException (errorKind client, httpError 400 defaulted). On AWS the scenario completes well inside a client-sized budget: CreateFunction with a ZipFile containing index.py plus a vendored boto3/botocore/s3transfer/jmespath/dateutil/urllib3/six tree reaches State=Active; the first Invoke runs the handler, whose packaged boto3 resolves the DynamoDB endpoint by default endpoint resolution and performs PutItem with ConditionExpression='attribute_not_exists(pk)' successfully, and the handler answers with botocore.__file__ == '/var/task/botocore/__init__.py' (i.e. the PACKAGED botocore, not a runtime-provided one) and code/message null; the second Invoke with the same key is refused by DynamoDB with Code 'ConditionalCheckFailedException' and Message 'The conditional request failed' (both fixed text, no variable part), and a ConsistentRead GetItem still shows the FIRST value, since a refused conditional put changes nothing.
Emulator: the check never gets that far — it is killed by the harness after 60.0 s with no assertion ever evaluated ('Check timed out after 60.0s'), so none of CreateTable/CreateRole/CreateFunction/Invoke/GetItem reports a verdict. The emulator therefore never demonstrates that a packaged SDK is used in preference to the runtime's, nor that the second conditional put is refused.
Why: every client that ships its own AWS SDK inside the deployment package — the normal way to pin an SDK version or to use an SDK the runtime does not bundle — gets no answer at all against the emulator: the function never becomes invocable in a bounded wait, so write-then-conditional-write logic running inside a function cannot be exercised or tested.
Fix: the Lambda CreateFunction/Invoke path for large zip deployment packages and its state machine (the component that unpacks the package, settles the function from Pending to Active, and runs the python3.13 handler) — a function with a multi-megabyte vendored-SDK package must reach Active and serve Invoke inside an ordinary client wait, and the handler's own /var/task boto3 must resolve and reach the emulated DynamoDB endpoint. Note the exact point of the hang is not visible in the replay output (the report carries only the timeout), so the fixer should re-run this check and instrument which call does not return. Related but NOT covering this: 20261105T112044Z-dynamodb-lambda-s3-the-lambda-python-runtime-provides.md is about the runtime providing NO SDK to boto3-importing handlers (a Runtime.ImportModuleError fault), whereas this check packages its own SDK and fails by hanging; neither it nor any other open issue carries this check id.

Traces: the failing check id listed above, as an example.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout: 2540/2617 passed (97.1%); 71 mismatched, 6 errored, bootstrap_signal false. Under heading 'dynamodb__lambda' the suite reports 33/35 passed, 2 failed; one of those two is OWNED by 20261109T172143Z-lambda-a-handler-on-a-compiled-native-runtime-is-never-run.md and skipped, and this one is marked neither ALREADY FILED nor OWNED.

dynamodb__lambda.lambda-vendored-boto3-conditional-put-on-an-existing-key-is-rejected — verdict 'mismatch'. Full error detail from the report: "Check timed out after 60.0s". No assertion line is reached, so the emulator's responses for the scenario's calls are not in the output.

Expected (from the check body): CreateTable(BillingMode='PAY_PER_REQUEST', KeySchema=[{pk,HASH}]) -> table_exists; an IAM role trusting lambda.amazonaws.com with an inline allow of dynamodb:PutItem on the table ARN; CreateFunction(Runtime='python3.13', Handler='index.handler', Timeout=30, MemorySize=512, Code={'ZipFile': <index.py + vendored boto3/botocore/s3transfer/jmespath/dateutil/urllib3/six>}) -> State 'Active'; first Invoke answers exactly {'botocore_file': '/var/task/botocore/__init__.py', 'code': None, 'message': None}; second Invoke with the same pk answers code 'ConditionalCheckFailedException' and message 'The conditional request failed'; GetItem(ConsistentRead=True) returns {'pk': {'S': <pk>}, 'v': {'S': 'first'}}.
Actual: nothing — the harness kills the check at its 60 s cap before any of those assertions runs. The generated table/role/function names and the pk value are per-run values.

Model citation (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): PutItem/UpdateItem error ConditionalCheckFailedException — errorKind client, httpError 400 (defaulted); the message text 'The conditional request failed' is recorded behavior only.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 suite.
2. CreateTable(TableName=<t>, BillingMode='PAY_PER_REQUEST', AttributeDefinitions=[{'pk','S'}], KeySchema=[{'pk','HASH'}]) and wait for table_exists.
3. CreateRole trusting lambda.amazonaws.com with an inline policy allowing dynamodb:PutItem on the table ARN.
4. Build a zip containing index.py (a handler that does boto3.client('dynamodb').put_item(..., ConditionExpression='attribute_not_exists(pk)') and reports botocore.__file__ plus any ClientError code/message) together with a full vendored boto3/botocore/s3transfer/jmespath/dateutil/urllib3/six tree, and CreateFunction(Runtime='python3.13', Handler='index.handler', Timeout=30, MemorySize=512, Code={'ZipFile': <zip>}). Assert the function settles from 'Pending' to 'Active' inside an ordinary bounded wait (seconds, not minutes).
5. Invoke with {'table': <t>, 'pk': <k>, 'value': 'first'} and assert the payload is {'botocore_file': '/var/task/botocore/__init__.py', 'code': None, 'message': None} — the PACKAGED botocore must be the one that ran.
6. Invoke again with {'table': <t>, 'pk': <k>, 'value': 'second'} and assert (code, message) == ('ConditionalCheckFailedException', 'The conditional request failed').
7. GetItem(Key={'pk': {'S': <k>}}, ConsistentRead=True) and assert the stored item still carries v='first'.
8. Or replay the check id in trace_ids; the whole scenario must complete inside the harness's 60 s cap before closing.
