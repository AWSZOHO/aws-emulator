Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2__s3.connection-log-test-file-is-not-a-log-record elbv2__s3.connection-log-test-file-lands-under-the-configured-prefix elbv2__s3.connection-logs-enable-rejected-without-bucket-grant elbv2__s3.connection-logs-enable-rejected-for-a-customer-managed-kms-key-bucket elbv2__s3.health-check-logs-enable-rejected-for-a-customer-managed-kms-key-bucket
Issue-Key: elbv2__s3.connection-log-test-file-is-not-a-log-record|_until#14|Timeout|time.sleep(pause_s)
Issue-Key: elbv2__s3.connection-log-test-file-lands-under-the-configured-prefix|_until#20|Timeout|time.sleep(pause_s)
Issue-Key: elbv2__s3.connection-logs-enable-rejected-without-bucket-grant|run#37|AssertionError|assert keys == [test_key], (
Issue-Key: elbv2__s3.connection-logs-enable-rejected-for-a-customer-managed-kms-key-bucket|_refusal#12|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: elbv2__s3.health-check-logs-enable-rejected-for-a-customer-managed-kms-key-bucket|_refusal#12|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# elbv2__s3: 3 net-new causes — no test file is written when connection/health-check logs are enabled, and enablement is not validated against an SSE-KMS CMK bucket

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyLoadBalancerAttributes

## Description
Three independent root causes in the ELBv2 S3 log-delivery path.

Cause 1 of 3: enabling connection logs writes no ELBConnectionLogTestFile.
  AWS:      recorded behavior only. When 'connection_logs.s3.enabled' is set to true, Elastic Load Balancing immediately writes a zero-length verification object named 'ELBConnectionLogTestFile' under '<prefix>/AWSLogs/<account-id>/' in the configured bucket. The object is not a log record (it does not begin with an ISO 8601 timestamp and has no space-delimited record fields), and it is the ONLY object the bucket holds right after enablement. Variable parts: the configured prefix and the account id; the file name and the 'AWSLogs/<account>/' layout are fixed.
  Emulator: nothing is written — ListObjectsV2 reports the bucket holds 0 objects — and the two checks that wait for the object exhaust their 60 s budget.
  Why:      the test file is how a client confirms that log delivery is actually permitted and lands where configured; with no object at all, a caller cannot distinguish a working configuration from a broken one, and prefix handling is unverifiable.
  Fix:      the ModifyLoadBalancerAttributes handler's connection_logs.s3 enablement path and the S3 log-delivery writer behind it.
  Traces:   elbv2__s3.connection-log-test-file-is-not-a-log-record, elbv2__s3.connection-log-test-file-lands-under-the-configured-prefix, elbv2__s3.connection-logs-enable-rejected-without-bucket-grant

Cause 2 of 3: connection logs are accepted for a bucket encrypted with a customer-managed KMS key.
  AWS:      recorded behavior only. Elastic Load Balancing log delivery supports only SSE-S3 (AES256) on the destination bucket; enabling 'connection_logs.s3.enabled' against a bucket whose default encryption uses a customer-managed KMS key is refused, and the attribute stays false.
  Emulator: ModifyLoadBalancerAttributes returns HTTP 200 and the attributes read back 'connection_logs.s3.enabled' = 'true' with the bucket and prefix set.
  Why:      the caller believes connection logs are enabled when no log can ever be delivered; the refusal is the only signal that the bucket's encryption is incompatible.
  Fix:      ModifyLoadBalancerAttributes validation for connection_logs.s3 — check the destination bucket's default encryption before accepting.
  Traces:   elbv2__s3.connection-logs-enable-rejected-for-a-customer-managed-kms-key-bucket

Cause 3 of 3: health-check logs are accepted for a customer-managed KMS key bucket.
  AWS:      recorded behavior only. The same SSE-S3-only rule applies to 'health_check_logs.s3.enabled'; enabling it against a CMK-encrypted bucket is refused and the attribute stays false.
  Emulator: returns HTTP 200 and the attributes read back 'health_check_logs.s3.enabled' = 'true' with the bucket 'sim2real-xsvc-hck-...' and prefix 'health'.
  Why:      same as cause 2, for the health-check log destination.
  Fix:      ModifyLoadBalancerAttributes validation for health_check_logs.s3.
  Traces:   elbv2__s3.health-check-logs-enable-rejected-for-a-customer-managed-kms-key-bucket

## Evidence
Cause 1: 'AssertionError: bucket holds 0 object(s) [], expected only conn/AWSLogs/<account>/ELBConnectionLogTestFile'; the two companion checks end 'Error: Check timed out after 60.0s' waiting for the same object.
Cause 2: 'AssertionError: expected the call to be refused, but it succeeded: {Attributes: [... {Key: connection_logs.s3.enabled, Value: true}, {Key: connection_logs.s3.bucket, Value: sim2real-xsvc-clk-...}, {Key: connection_logs.s3.prefix, Value: conn} ...]}'.
Cause 3: 'AssertionError: expected the call to be refused, but it succeeded: {Attributes: [... {Key: health_check_logs.s3.enabled, Value: true}, {Key: health_check_logs.s3.bucket, Value: sim2real-xsvc-hck-...}, {Key: health_check_logs.s3.prefix, Value: health} ...]}'.

## Steps to Reproduce
Replay the elbv2__s3 checks in trace_ids. Minimal repros: (1) create a bucket with a policy granting logdelivery.elasticloadbalancing.amazonaws.com, enable connection_logs.s3 with prefix 'conn' on an ALB, then ListObjectsV2 on the bucket and look for conn/AWSLogs/<account>/ELBConnectionLogTestFile; (2) create a bucket whose default encryption is a customer-managed KMS key and enable connection_logs.s3 against it; (3) the same with health_check_logs.s3.
