Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__stepfunctions.sdk-s3-copy-object-task-missing-source-key-fails-rejected s3__stepfunctions.sdk-s3-copy-object-task-output-is-the-copy-object-response
Issue-Key: s3__stepfunctions.sdk-s3-copy-object-task-missing-source-key-fails-rejected|run#18|AssertionError|assert cause.fullmatch(d.get("cause") or ""), f"execution cause was {d.get('cause')!r}"
Issue-Key: s3__stepfunctions.sdk-s3-copy-object-task-output-is-the-copy-object-response|run#26|AssertionError|assert re.fullmatch(_STAMP, result["LastModified"]), (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# stepfunctions: the aws-sdk:s3 CopyObject task reports a non-AWS failure cause and a LastModified that is not an ISO-8601 second stamp

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Two independent defects in how a Step Functions `arn:aws:states:::aws-sdk:s3:copyObject` task surfaces the S3 SDK's answer.

Cause 1 of 2: the failed execution's `cause` is not the AWS SDK failure sentence.
AWS: recorded behavior only — when the SDK-integration CopyObject task fails because the source key does not exist, the execution's ExecutionFailed `cause` is the Java SDK's service-exception rendering, which names the error TYPE and code as well as the service and status — i.e. the sentence begins with the exception class and the S3 error code (`NoSuchKey`), carries the S3 message, and then `(Service: S3, Status Code: 404, Request ID: <id>)` and `(SDK Attempt Count: <n>)`. Fixed text: the `(Service: S3, Status Code: 404, Request ID: ` / `) (SDK Attempt Count: ` scaffolding and the error code/type; variable parts: the request id and attempt count.
Emulator: the cause is only `The specified key does not exist. (Service: S3, Status Code: 404, Request ID: <id>) (SDK Attempt Count: 1)` — it omits the exception type/error-code prefix the pattern requires.
Why: a state machine's Catch/Retry on the cause text, and any operator reading the failure, cannot see which S3 error occurred.
Fix: the SDK-integration task's error-to-cause rendering.
Traces: s3__stepfunctions.sdk-s3-copy-object-task-missing-source-key-fails-rejected.

Cause 2 of 2: the task's output `LastModified` is not an ISO-8601 UTC second stamp.
AWS: recorded behavior only — the SDK-integration task's output is the CopyObject response with its members PascalCased, and the `CopyObjectResult.LastModified` timestamp is rendered as an ISO-8601 UTC stamp at SECOND resolution (`yyyy-MM-ddTHH:mm:ssZ`) — no fractional part.
Emulator: renders `2026-12-17T03:34:45.000Z`, i.e. with a `.000` millisecond field. (The date itself is per-run; the extra sub-second field is the defect.)
Why: a downstream state that parses or compares the stamp against other Step Functions SDK outputs sees a different shape than AWS produces.
Fix: the SDK-integration task's timestamp serializer for the copy result.
Traces: s3__stepfunctions.sdk-s3-copy-object-task-output-is-the-copy-object-response.

## Evidence
Cause 1 — `AssertionError: execution cause was 'The specified key does not exist. (Service: S3, Status Code: 404, Request ID: <id>) (SDK Attempt Count: 1)'` — did not match the expected cause pattern.
Cause 2 — `AssertionError: LastModified '2026-12-17T03:34:45.000Z' is not an ISO-8601 UTC second stamp`.

## Steps to Reproduce
1. Create a state machine with a single Task whose Resource is `arn:aws:states:::aws-sdk:s3:copyObject`.
2. StartExecution with a CopySource naming a key that does not exist; read the ExecutionFailed `cause` from GetExecutionHistory / DescribeExecution — cause 1.
3. StartExecution with a valid CopySource and read the execution output's `CopyObjectResult.LastModified` — cause 2.
