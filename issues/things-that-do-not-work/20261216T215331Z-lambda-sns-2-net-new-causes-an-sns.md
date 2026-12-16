Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sns.lambda-success-sample-rate-zero-invokes-the-function-but-logs-no-delivery lambda__sns.resubscribing-a-function-with-another-filter-policy-rejected
Issue-Key: lambda__sns.lambda-success-sample-rate-zero-invokes-the-function-but-logs-no-delivery|run#35|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: lambda__sns.resubscribing-a-function-with-another-filter-policy-rejected|_latency#27|AssertionError|raise AssertionError(f"the matching message reached the function within {budget:.0f}s: no")
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# lambda__sns: 2 net-new causes — an SNS topic does not invoke its subscribed Lambda function in the delivery-status and filter-policy scenarios

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Publish

## Description
Two independent causes where SNS does not drive the Lambda subscriber the scenario depends on.

Cause 1 of 2 — at LambdaSuccessFeedbackSampleRate 0 the function is not invoked.
AWS: the delivery-status feedback sample rate controls only LOGGING, never delivery: with LambdaSuccessFeedbackRoleArn set and LambdaSuccessFeedbackSampleRate 0 SNS still invokes the subscribed function for every publish (it just writes no success record), while a rate-100 twin topic logs the same instant's delivery.
Emulator: neither the rate-0 publish nor the rate-100 publish reaches the function — the check reports that the function received neither message (zero=False full=False) for the whole wait.
Why: a client that turns the sample rate down to 0 to reduce log volume would, in the emulator's world, also lose delivery — the exact inversion of the attribute's meaning — so delivery-status configuration cannot be tested at all.
Fix: the SNS-to-Lambda delivery path and its interaction with the Lambda*FeedbackSampleRate topic attributes.
Traces: lambda__sns.lambda-success-sample-rate-zero-invokes-the-function-but-logs-no-delivery.

Cause 2 of 2 — a message matching the stored filter policy never reaches the function.
AWS: resubscribing an already-subscribed function with a different FilterPolicy is refused InvalidParameter, the subscription keeps its original policy, and the function continues to receive exactly the messages that policy matches — a publish whose MessageAttributes match the stored policy is delivered.
Emulator: the matching message never reaches the function inside the check's budget, so the 'still filters as before' half of the behaviour cannot be observed.
Why: a client cannot confirm that a refused re-subscribe left its filtering intact; a matching publish is silently not delivered to the Lambda subscriber.
Fix: the SNS-to-Lambda delivery path for a subscription carrying a FilterPolicy.
Traces: lambda__sns.resubscribing-a-function-with-another-filter-policy-rejected.

## Evidence
Cause 1: 'the function did not receive both messages: zero=False full=False'.
Cause 2: 'the matching message reached the function within -2s: no' — the budget was exhausted with no invocation of the subscribed function.

## Steps to Reproduce
1. Create a function, subscribe it to a topic, set LambdaSuccessFeedbackRoleArn and LambdaSuccessFeedbackSampleRate='0' on that topic and '100' on a twin, publish to both — the function is invoked by neither.
2. Subscribe a function with a FilterPolicy, re-Subscribe the same endpoint with a different FilterPolicy (refused), then publish a message whose MessageAttributes match the stored policy — the function is not invoked.
