Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle
Issue-Key: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle|_watch_absent#9|Timeout|return found
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: f639c1c7e9cdee69828e396867706878a68cef13

# iam__lambda__s3: the event-driven CSV→xlsx pipeline lifecycle never completes — a CSV uploaded under raw/ yields no converted object inside the check budget

> _Note: this issue was identified against the code base at commit `f639c1c7e9cdee69828e396867706878a68cef13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: the deploy→seed→reset→solve lifecycle of an S3-notification-driven Lambda pipeline produces no answer at all; the check is killed at its 60 s budget.

AWS: recorded behavior only (no single modelled operation states this; the lifecycle is the contract). The recorded run deploys the stack (an S3 bucket plus outputs ETLBucketName and SomeFolderName, the latter a trailing-slash prefix), seeds CSVs under raw/, creates the execution role and the converter function, calls AddPermission so s3.amazonaws.com may invoke it with an AWS:SourceArn condition of arn:aws:s3:::<bucket>, and calls PutBucketNotificationConfiguration with exactly one LambdaFunctionConfiguration whose LambdaFunctionArn is the function, whose Events are ['s3:ObjectCreated:*'] and whose key filter rules are prefix=raw/ and suffix=.csv (S3 echoes the rule names back capitalised). From then on, uploading a .csv under raw/ causes S3 to invoke the function with no further API call, and the handler writes <SomeFolderName><stem>.xlsx — a real OPC workbook holding the source rows — while a key the prefix/suffix filter rejects produces nothing. The pipeline then tears down: the function stops resolving (ResourceNotFoundException) and the role stops resolving (NoSuchEntity).

Emulator: the check produces no response at all within its budget — 'Check timed out after 60.0s', with no traceback, so no operation-level answer is available to compare. Hypothesis: the S3 ObjectCreated notification never invokes the function, so the verification loop keeps listing the output prefix and finds nothing until the runner kills it — exactly the cause the open issue 20261103T093042Z-cloudformation-iam-lambda-s3-a-corrected-bucket-lambda.md records for the same wiring under a different scenario ('a corrected bucket→Lambda notification still never runs the function, so the object the handler writes never appears'). That issue is filed under cloudformation__iam__lambda__s3 and does not carry this check's replay key; the stack deploy itself not reaching CREATE_COMPLETE is the other candidate for where the budget goes.

Why: the whole documented event-driven pattern — bucket notification plus a resource policy for s3.amazonaws.com — appears to be configured (the calls are accepted) but does nothing. A client gets a pipeline that reports itself wired and silently converts nothing; because no error is ever served, there is nothing to retry or alert on, and a caller cannot tell a mis-wired pipeline from a working one.

Fix: the S3 event-notification delivery path to lambda:InvokeFunction — the notification PutBucketNotificationConfiguration stores must actually fire on s3:ObjectCreated:* for keys matching the prefix/suffix filter and invoke the named function under its resource policy, and the function's writes must land under the stack's output prefix. If the budget is instead consumed by the stack never reaching CREATE_COMPLETE, it belongs in the cloudformation provisioner for the template's resources.

Traces: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle.

## Evidence
[mismatch] iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle
Error: Check timed out after 60.0s

Expected (recorded behavior the check asserts): after the deploy and setup phases, GetBucketNotificationConfiguration carries exactly 1 LambdaFunctionConfiguration with LambdaFunctionArn == the created function's ARN, Events == ['s3:ObjectCreated:*'] and key filter rules {prefix: 'raw/', suffix: '.csv'}; GetPolicy carries exactly 1 statement with Principal.Service 's3.amazonaws.com', Action 'lambda:InvokeFunction' and an AWS:SourceArn condition of 'arn:aws:s3:::<bucket>'; each CSV uploaded under raw/ then yields '<SomeFolderName><stem>.xlsx' with no further API call, while a filter-rejected key yields nothing; teardown leaves GetFunction answering ResourceNotFoundException and GetRole answering NoSuchEntity.

Actual: no answer at all — the check is killed after 60.0s with no traceback, so no status, error code or message is served for any step of the lifecycle.

## Steps to Reproduce
1. Deploy the ETL stack (AWS::S3::Bucket with outputs ETLBucketName and SomeFolderName='converted/'), and confirm GetBucketLocation reports the stack's Region.
2. Seed CSV objects under raw/ in that bucket and list them back.
3. CreateRole for the converter, CreateFunction (python runtime, handler converting raw/*.csv rows into an OPC xlsx under <SomeFolderName>), AddPermission(Principal='s3.amazonaws.com', Action='lambda:InvokeFunction', SourceArn='arn:aws:s3:::<bucket>'), then PutBucketNotificationConfiguration with one LambdaFunctionConfiguration on s3:ObjectCreated:* filtered to prefix 'raw/' and suffix '.csv'.
4. PutObject a new CSV under raw/ and list the output prefix.
   Expected: '<SomeFolderName><stem>.xlsx' appears with no further API call, and a key outside the prefix/suffix filter produces nothing.
   Actual: the lifecycle never completes — no answer within 60 s.
