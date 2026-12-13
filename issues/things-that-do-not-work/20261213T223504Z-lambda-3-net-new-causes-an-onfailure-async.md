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
Issue-Commit: 65ddd3b81b2316b1f6bcb0ff601bd45b69e46ae9

# lambda: 3 net-new causes — an OnFailure async destination never receives the failed event, CreateFunctionUrlConfig publishes a path-form FunctionUrl, and the customer-KMS-key UpdateFunctionConfiguration check never completes

> _Note: this issue was identified against the code base at commit `65ddd3b81b2316b1f6bcb0ff601bd45b69e46ae9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFunctionEventInvokeConfig / CreateFunctionUrlConfig / UpdateFunctionConfiguration

## Description
Three independent net-new defects in the lambda service. Each must be closed separately.

Cause 1 of 3: an asynchronous invocation that fails never produces a record on its OnFailure destination queue.
AWS: Smithy — PutFunctionEventInvokeConfig (PUT /2019-09-25/functions/{FunctionName}/event-invoke-config) takes DestinationConfig with OnSuccess/OnFailure, and MaximumRetryAttempts @range 0..2. When an async (Event) invocation fails and its retries are exhausted, Lambda writes one invocation record to the OnFailure destination — for an SQS destination, a message whose body is the invocation record (version, timestamp, requestContext with requestId/functionArn/condition/approximateInvokeCount, requestPayload, responseContext, responsePayload). An UpdateFunctionEventInvokeConfig/PutFunctionEventInvokeConfig that replaces the destination moves subsequent records to the new queue; an overwrite that omits a member drops it.
Emulator: no record ever arrives on the configured OnFailure queue. One check polled for a failure record for its first probe and timed out with the last observation None; the other polled the on-failure queue and reported no record. The OnSuccess/OnFailure delivery for other service groups is already filed (20261110T232651Z-lambda-sqs-2-net-new-causes-asynchronous-invocations.md for the retry-then-record path and 20261207T174027Z-lambda-s3-an-asynchronous-invocation-that-exhausts-its.md for an S3 destination); neither carries these two lambda-service checks' replay keys, and the plain SQS OnFailure path under the `lambda` heading is unreported.
Why: a client that relies on async destinations to capture failures — the documented replacement for dead-letter queues — loses every failed event silently; PutFunctionEventInvokeConfig reads back as configured while nothing is ever delivered, so the misconfiguration is invisible.
Fix: the asynchronous invocation pipeline's destination delivery step (and its wiring to the event-invoke config state), in the lambda invoke handler.
Traces: lambda.event-invoke-config-put-reads-back-and-overwrite-drops-omitted (timed out waiting for a failure record for probe 1), lambda.update-event-invoke-config-on-failure-queue-receives-the-failed-event (no record reached the on-failure queue).

Cause 2 of 3: CreateFunctionUrlConfig publishes a path-form FunctionUrl instead of a <url-id>.lambda-url.<region>.<domain>/ host.
AWS: Smithy — CreateFunctionUrlConfig output member FunctionUrl is required, target FunctionUrl with @length min 40 max 100 (https://docs.aws.amazon.com/lambda/latest/api/API_CreateFunctionUrlConfig.html). Its value is an origin whose host's first label is the generated url-id ([a-z0-9]+), whose second and third labels are the fixed "lambda-url" and the function's region, and whose path is exactly "/". The url-id is generated per URL; the region comes from the request's endpoint; only the id and the trailing domain labels vary.
Emulator: FunctionUrl is a path-form URL — host labels ['0','0'] after a 3-character first label and path '/_aws/lambda-url/<32-hex>/' — so neither the "lambda-url" label, the region label nor the "/" path holds.
Why: a client cannot derive the url-id from the published URL (the documented way to correlate a function URL with its access logs and its lambda:FunctionUrlAuthType policy), and any code that parses the host to recover region or id breaks. The URL's path segment also means a request's path is not the request's path as seen by the function.
Fix: the FunctionUrl construction in the CreateFunctionUrlConfig/GetFunctionUrlConfig handler (and whatever publishes the per-resource listener address behind it) — publish a <url-id>.lambda-url.<region>.<domain>/ origin with an empty path.
Traces: lambda.function-url-without-invoke-mode-serves-a-buffered-response, assertion on urlsplit(created["FunctionUrl"]).

Cause 3 of 3: the customer-managed-KMS-key UpdateFunctionConfiguration check never reaches a verdict.
AWS: Smithy — UpdateFunctionConfiguration accepts KMSKeyArn, and the key is applied to the existing function's environment variables, with the update settling (LastUpdateStatus Successful) and a following invoke reading the decrypted variables.
Emulator: recorded behavior only — the check produced no assertion at all; it was cut off by its own 60 s budget ("Check timed out after 60.0s"), so some step of the create-function → wait-active → UpdateFunctionConfiguration(KMSKeyArn) → wait-settled → invoke sequence does not settle inside the budget. No status, error code or payload was obtained; Hypothesis: the configuration update with a customer key does not reach a terminal LastUpdateStatus.
Why: a client that sets a customer-managed key on an existing function cannot tell whether the update has been applied, and an SDK waiter on function_updated_v2 never returns.
Fix: the UpdateFunctionConfiguration handler's KMSKeyArn path and the function's update-state settlement in lambda's state; the fixer should re-replay the named check to obtain the first concrete assertion once it completes.
Traces: lambda.update-function-configuration-kms-key-arn-applies-a-customer-key-to-an-existing-function (verdict [mismatch], detail "Check timed out after 60.0s").

## Evidence
Cause 1 —
  check_lambda_event_invoke_config_put_reads_back_and_overwrite_drops_omitted.py line 268: queue, rec = _wait_for(ctx, lambda: _either(sqs, first_url, second_url), ...)
  AssertionError: timed out waiting for a failure record for probe 1; last observation None
  check_lambda_update_event_invoke_config_on_failure_queue_receives_the_failed_event.py line 183/133:
  AssertionError: no record reached the on-failure queue within -2s
Expected: one SQS message holding the invocation record for the failed async invoke on the queue named by DestinationConfig.OnFailure.Destination.

Cause 2 — expected FunctionUrl host labels [<url-id>, 'lambda-url', <region>, …] and path '/':
  AssertionError: CreateFunctionUrlConfig must publish <url-id>.lambda-url.<region>.<domain>/, got host labels ['0', '0'] after a 3-char id and path '/_aws/lambda-url/53d97c9bb2634e489e8503004bd4cb5f/'
(The 32-hex id and the concrete host/port are per-run values; the requirement is the label layout and the empty path.)

Cause 3 — Error: Check timed out after 60.0s (no assertion reached; no response captured).

## Steps to Reproduce
Cause 1: create two SQS queues and a function whose role may send to them; PutFunctionEventInvokeConfig with MaximumRetryAttempts=0 and DestinationConfig.OnFailure.Destination = queue A; Invoke with InvocationType=Event a payload the handler raises on; poll queue A — AWS delivers one invocation record, the emulator delivers none. Repeat after PutFunctionEventInvokeConfig moves OnFailure to queue B.
Cause 2: CreateFunctionUrlConfig(FunctionName=<fn>, AuthType='AWS_IAM') and urlsplit the returned FunctionUrl — AWS gives <url-id>.lambda-url.<region>.on.aws with path '/'; the emulator gives a /_aws/lambda-url/<id>/ path form.
Cause 3: create a python function, wait function_active_v2, then UpdateFunctionConfiguration(FunctionName=<fn>, KMSKeyArn=<customer CMK>), wait function_updated_v2 and invoke — the sequence does not complete within the check's 60 s budget.
