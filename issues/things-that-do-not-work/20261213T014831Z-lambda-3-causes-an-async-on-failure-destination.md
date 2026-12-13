Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.event-invoke-config-put-reads-back-and-overwrite-drops-omitted lambda.update-event-invoke-config-on-failure-queue-receives-the-failed-event lambda.function-url-without-invoke-mode-serves-a-buffered-response lambda.update-function-configuration-kms-key-arn-applies-a-customer-key-to-an-existing-function
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.event-invoke-config-put-reads-back-and-overwrite-drops-omitted|_wait_for#35|AssertionError|raise AssertionError(f"timed out waiting for {what}; last observation {last!r}")
Issue-Key: lambda.update-event-invoke-config-on-failure-queue-receives-the-failed-event|_first_record#24|AssertionError|raise AssertionError(f"no record reached the on-failure queue within {budget_s:.0f}s")
Issue-Key: lambda.function-url-without-invoke-mode-serves-a-buffered-response|run#10|AssertionError|assert re.fullmatch(r"[a-z0-9]+", labels[0]) and labels[1:3] == ["lambda-url", ctx.region] and (
Issue-Key: lambda.update-function-configuration-kms-key-arn-applies-a-customer-key-to-an-existing-function|_wait_for#19|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 0d95e0d5a13d0c0f973fb89b60d222926c05f3e3

# lambda: 3 causes — an async on-failure destination never receives the failed event, CreateFunctionUrlConfig publishes a path-style URL instead of a lambda-url subdomain, and UpdateFunctionConfiguration with KMSKeyArn never completes

> _Note: this issue was identified against the code base at commit `0d95e0d5a13d0c0f973fb89b60d222926c05f3e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFunctionEventInvokeConfig

## Description
Three net-new causes outside the durable and code-package clusters.

Cause 1 of 3: the on-failure destination of an event-invoke config never receives the failed asynchronous event.
AWS: Smithy: PutFunctionEventInvokeConfig (PUT /2019-09-25/functions/{FunctionName}/event-invoke-config) and UpdateFunctionEventInvokeConfig carry DestinationConfig with OnFailure/OnSuccess, and MaximumRetryAttempts (@range 0..2). After an Event-type Invoke whose handler fails and whose retries are exhausted, Lambda delivers a destination record to the configured OnFailure target (an SQS queue here) describing the failed invocation. A PUT that omits a previously set member drops it, and the currently configured destination is the one that receives the record.
Emulator: no record ever reaches the on-failure queue; both checks poll the queue to exhaustion and observe nothing (`timed out waiting for a failure record for probe 1; last observation None`, `no record reached the on-failure queue within ...`).
Why: a client relying on async failure destinations silently loses every failed event — no dead-letter/destination record, no way to detect or replay the failure.
Fix: the asynchronous-invocation retry/completion path that publishes destination records, and its binding to the function's current event-invoke config.
Traces: lambda.event-invoke-config-put-reads-back-and-overwrite-drops-omitted, lambda.update-event-invoke-config-on-failure-queue-receives-the-failed-event.

Cause 2 of 3: CreateFunctionUrlConfig publishes a path-style local URL instead of a function-URL subdomain.
AWS: Smithy: CreateFunctionUrlConfigResponse.FunctionUrl -> FunctionUrl, a required string with @length 40..100. AWS's FunctionUrl is of the form `https://<url-id>.lambda-url.<region>.<domain>/` — the first host label is the generated lowercase alphanumeric url-id, the second label is literally `lambda-url`, the third is the function's region, and the path is `/`. The url-id value itself is generated and environment-specific; the shape of the host (url-id label, then `lambda-url`, then the region) and the `/` path are the requirement.
Emulator: publishes a URL whose host carries only the labels `['0', '0']` after a 3-character id and whose path is `/_aws/lambda-url/<id>/` — a path-mounted address with no `lambda-url` label and no region label, and an id far shorter than AWS's.
Why: a client that parses the FunctionUrl to derive the url-id or the region, that signs requests against the published host, or that configures DNS/CORS against a `*.lambda-url.<region>.*` origin cannot work at all; the @length 40..100 constraint on the member is also not met.
Fix: the FunctionUrl construction in the CreateFunctionUrlConfig handler/serializer and the front door that serves function URLs. Related open issue 20261123T174035Z-lambda-the-emulator-serves-no-address-for-the.md does not carry this replay key.
Traces: lambda.function-url-without-invoke-mode-serves-a-buffered-response.

Cause 3 of 3: UpdateFunctionConfiguration applying a customer KMS key to an existing function never completes.
AWS: Smithy: CreateFunction/UpdateFunctionConfiguration carry KMSKeyArn (@length 0..10000, pattern ^(arn:(aws[a-zA-Z-]*)?:[a-z0-9-.]+:.*)|()$) and the response echoes KMSKeyArn; applying a customer key to an existing function settles the function (LastUpdateStatus Successful) and the function then runs with its environment decryptable under that key. Recorded behavior: the whole sequence completes well inside the check's budget.
Emulator: the check reaches its 60 s ceiling with the sequence never completing — `Check timed out after 60.0s`. Hypothesis: the configuration update never settles (or the subsequent invoke never returns) once a customer KMSKeyArn is attached.
Why: a client that sets a customer-managed key on an existing function hangs instead of getting a settled configuration, so encryption-at-rest configuration is unusable.
Fix: UpdateFunctionConfiguration's KMSKeyArn handling and the function's last-update-status settling path.
Traces: lambda.update-function-configuration-kms-key-arn-applies-a-customer-key-to-an-existing-function.

## Evidence
Cause 1 — `AssertionError: timed out waiting for a failure record for probe 1; last observation None` and `AssertionError: no record reached the on-failure queue within -2s`; expected one destination record on the configured OnFailure SQS queue after retries are exhausted.

Cause 2 — `AssertionError: CreateFunctionUrlConfig must publish <url-id>.lambda-url.<region>.<domain>/, got host labels ['0', '0'] after a 3-char id and path '/_aws/lambda-url/80fabb2bb9cf40668ed40c0fb688a70e/'`.

Cause 3 — `Error: Check timed out after 60.0s` with no response from the UpdateFunctionConfiguration/KMSKeyArn sequence.

## Steps to Reproduce
1. Create a function whose handler raises, PutFunctionEventInvokeConfig with MaximumRetryAttempts=0 and DestinationConfig.OnFailure pointing at an SQS queue, then Invoke with InvocationType=Event and poll the queue -> no record arrives. Repeat via UpdateFunctionEventInvokeConfig.
2. CreateFunctionUrlConfig(AuthType=...) with no InvokeMode and read FunctionUrl -> a path-style `/_aws/lambda-url/<id>/` address instead of `https://<url-id>.lambda-url.<region>.<domain>/`.
3. Create a KMS key, then UpdateFunctionConfiguration(KMSKeyArn=<key arn>) on an existing function and wait for it to settle, then invoke it -> the sequence never completes.
