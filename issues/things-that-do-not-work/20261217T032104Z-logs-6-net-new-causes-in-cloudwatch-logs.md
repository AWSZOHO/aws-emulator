Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.grok-data-and-greedydata-share-five-use-cap-sixth-rejected logs.grok-greedydata-multiline-single-use-keeps-newlines-second-rejected logs.grok-urihost-five-hosts-stored-sixth-rejected logs.log-class-and-reserved-name-refusals-rejected logs.put-data-protection-policy-malformed-documents-rejected logs.put-metric-filter-invalid-transformations-rejected logs.put-log-events-event-past-batch-byte-limit-rejected logs.put-subscription-filter-unsupported-destinations-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.grok-data-and-greedydata-share-five-use-cap-sixth-rejected|_refusal_pair#20|AssertionError|raise AssertionError(f"accepted although a refusal was expected: {answer!r}")
Issue-Key: logs.grok-greedydata-multiline-single-use-keeps-newlines-second-rejected|_code_and_text#18|AssertionError|raise AssertionError(f"accepted where a refusal was expected: {answer!r}")
Issue-Key: logs.grok-urihost-five-hosts-stored-sixth-rejected|_refusal#22|AssertionError|raise AssertionError(f"the call was accepted when a refusal was expected: {answer!r}")
Issue-Key: logs.log-class-and-reserved-name-refusals-rejected|_refused#8|AssertionError|raise AssertionError(f"the request was expected to be refused, yet AWS accepted it: {answer!r}")
Issue-Key: cloudwatch-logs|PutDataProtectionPolicy|InvalidParameterException
Issue-Key: cloudwatch-logs|PutMetricFilter|InvalidParameterException
Issue-Key: logs.put-log-events-event-past-batch-byte-limit-rejected|run#13|AssertionError|assert got == _EXPECTED_REFUSAL, (
Issue-Key: logs.put-subscription-filter-unsupported-destinations-rejected|_refused#32|AssertionError|raise AssertionError(f"the request was expected to be refused, yet AWS accepted it: {answer!r}")
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# logs: 6 net-new causes in CloudWatch Logs validation — grok use caps unenforced, DELIVERY-class retention accepted, PutDataProtectionPolicy demands FindingsDestination, PutMetricFilter rejects @source.log, oversize-event wording, unsupported subscription destinations accepted

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTransformer / PutRetentionPolicy / PutDataProtectionPolicy / PutMetricFilter / PutLogEvents / PutSubscriptionFilter

## Description
Six independent validation defects in the CloudWatch Logs control plane.

Cause 1 of 6: PutTransformer does not enforce grok pattern use caps. AWS: recorded behavior only for the exact text — a grok `match` may use at most 5 patterns from the pooled set and at most the per-pattern limit for capped patterns; over-cap configs are refused with `InvalidParameterException` and either `Field 'match' cannot exceed 5 patterns from the set {URI, URIPARAM, URIPATHPARAM, SPACE, DATA, GREEDYDATA, GREEDYDATA_MULTILINE}` (pooled cap; fixed text, the only variable parts are the cap and the set) or `Pattern '<NAME>' is used more than the allowed limit of <N> times` (per-pattern cap; the pattern name and limit are the variable parts — recorded for GREEDYDATA_MULTILINE at 1 and URIHOST at 5), and the stored transformer is unchanged. Emulator: all three over-cap configs are accepted with HTTP 200.
Checks: logs.grok-data-and-greedydata-share-five-use-cap-sixth-rejected, logs.grok-greedydata-multiline-single-use-keeps-newlines-second-rejected, logs.grok-urihost-five-hosts-stored-sixth-rejected

Cause 2 of 6: PutRetentionPolicy is accepted on a DELIVERY-class log group. AWS: refused with `ValidationException` and `This operation is not supported for Delivery log class` (entirely fixed text), leaving the group's retention untouched. Emulator: HTTP 200, the retention change is applied.
Check: logs.log-class-and-reserved-name-refusals-rejected

Cause 3 of 6: PutDataProtectionPolicy refuses a valid Audit statement that has no FindingsDestination. AWS: a document whose Audit operation is `{"Audit": {}}` (no FindingsDestination) is ACCEPTED and reads back verbatim from GetDataProtectionPolicy. Emulator: `InvalidParameterException: the Audit action in policyDocument must contain a FindingsDestination object` — a refusal AWS does not make, which blocks the whole refusal table that follows.
Check: logs.put-data-protection-policy-malformed-documents-rejected

Cause 4 of 6: PutMetricFilter refuses the supported system field `@source.log`. AWS: `emitSystemFieldDimensions=['@source.log']` is accepted and reads back from DescribeMetricFilters; the supported set is `[@aws.region, @aws.account, @source.log]` (as AWS's own refusal for an unknown field states). Emulator: `InvalidParameterException: Invalid emitSystemFieldDimensions value. Valid values are: [@aws.account, @aws.region]` — it does not know @source.log at all.
Check: logs.put-metric-filter-invalid-transformations-rejected

Cause 5 of 6: the oversize single-event refusal uses the batch sentence. AWS: an event past the per-event limit is refused `InvalidParameterException` with `Log event too large: <bytes> bytes exceeds limit of 1048576` (fixed text with the request's byte count and the limit as variables). Emulator: `Upload too large: 1048577 bytes exceeds limit of 1048576` — the batch-size wording for a per-event violation.
Check: logs.put-log-events-event-past-batch-byte-limit-rejected

Cause 6 of 6: PutSubscriptionFilter accepts destinations AWS does not support. AWS refuses each with `InvalidParameterException` and its own sentence: a lambda destinationArn combined with roleArn — `destinationArn for vendor lambda cannot be used with roleArn`; an SNS topic — `PutSubscriptionFilter operation cannot work with destinationArn for vendor sns`; an unknown emitSystemFields entry — `The provided system fields are invalid. The supported system fields are - [@aws.region, @aws.account, @source.log]`; a DELIVERY-class log group — `Vendor not supported for Delivery log class`. Emulator: answered HTTP 200 with an empty body and the filter stored.
Check: logs.put-subscription-filter-unsupported-destinations-rejected

Why: causes 1, 2 and 6 let a client store configuration AWS rejects — the transformer, retention and subscription it believes it has will behave differently (or not at all) against real CloudWatch Logs, and the DELIVERY-class guarantees are silently broken. Causes 3 and 4 refuse requests AWS accepts, so a correct client is blocked outright (no data protection policy without a FindingsDestination, no @source.log metric dimension). Cause 5 misreports WHICH limit was hit, sending a client to trim its batch when it must trim one event.
Fix: the respective request-validation paths in the CloudWatch Logs handler: PutTransformer's grok pattern accounting; the log-class guard shared by PutRetentionPolicy; PutDataProtectionPolicy's document validation; PutMetricFilter's system-field set; PutLogEvents' per-event vs per-batch size messages; PutSubscriptionFilter's destination-vendor/roleArn/system-field/log-class checks.

## Evidence
logs.grok-data-and-greedydata-share-five-use-cap-sixth-rejected: AssertionError: accepted although a refusal was expected: {'HTTPStatusCode': 200} — expected ('InvalidParameterException', "Field 'match' cannot exceed 5 patterns from the set {URI, URIPARAM, URIPATHPARAM, SPACE, DATA, GREEDYDATA, GREEDYDATA_MULTILINE}")
logs.grok-greedydata-multiline-single-use-keeps-newlines-second-rejected: accepted; expected ('InvalidParameterException', "Pattern 'GREEDYDATA_MULTILINE' is used more than the allowed limit of 1 times")
logs.grok-urihost-five-hosts-stored-sixth-rejected: accepted; expected ('InvalidParameterException', "Pattern 'URIHOST' is used more than the allowed limit of 5 times")
logs.log-class-and-reserved-name-refusals-rejected: got = _refused(lambda: logs.put_retention_policy(logGroupName=delivery, retentionInDays=7)) -> accepted with HTTP 200; expected ('ValidationException', 'This operation is not supported for Delivery log class')
logs.put-data-protection-policy-malformed-documents-rejected: botocore.errorfactory.InvalidParameterException: ... PutDataProtectionPolicy ...: the Audit action in policyDocument must contain a FindingsDestination object — raised for the document AWS accepts ({"Audit": {}})
logs.put-metric-filter-invalid-transformations-rejected: botocore.errorfactory.InvalidParameterException: ... PutMetricFilter ...: Invalid emitSystemFieldDimensions value. Valid values are: [@aws.account, @aws.region] — raised for emitSystemFieldDimensions=['@source.log'], which AWS accepts
logs.put-log-events-event-past-batch-byte-limit-rejected: a 1048551-byte event was answered ('InvalidParameterException', 'Upload too large: 1048577 bytes exceeds limit of 1048576'), expected ('InvalidParameterException', 'Log event too large: 1048577 bytes exceeds limit of 1048576')
logs.put-subscription-filter-unsupported-destinations-rejected: the request was expected to be refused, yet AWS accepted it: {'HTTPStatusCode': 200}

## Steps to Reproduce
1. PutTransformer with a grok match using 4 DATA + 2 GREEDYDATA (pooled cap 5), with two GREEDYDATA_MULTILINE, or with six URIHOST captures — each is accepted instead of refused InvalidParameterException.
2. CreateLogGroup(logGroupClass='DELIVERY') then PutRetentionPolicy on it — accepted instead of ValidationException 'This operation is not supported for Delivery log class'.
3. PutDataProtectionPolicy with statements [Audit {"Audit": {}} over a managed data identifier, Deidentify/MaskConfig] — refused for a missing FindingsDestination instead of accepted.
4. PutMetricFilter(..., emitSystemFieldDimensions=['@source.log']) — refused instead of accepted and read back.
5. PutLogEvents with a single event just past 1048576 bytes — message says 'Upload too large' instead of 'Log event too large'.
6. PutSubscriptionFilter with (a) a lambda destinationArn plus roleArn, (b) an SNS topic ARN, (c) emitSystemFields=['bogus'], (d) a DELIVERY-class log group — each answered 200 and stored instead of InvalidParameterException.
