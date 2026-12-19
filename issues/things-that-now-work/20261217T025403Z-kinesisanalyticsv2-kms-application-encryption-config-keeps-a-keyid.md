Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesisanalyticsv2__kms.customer-managed-key-applied-then-reverted-to-an-aws-owned-key kinesisanalyticsv2__kms.customer-managed-key-without-flink-service-principals-rejected
Issue-Key: kinesisanalyticsv2__kms.customer-managed-key-applied-then-reverted-to-an-aws-owned-key|run#29|AssertionError|assert now == {"KeyType": "AWS_OWNED_KEY"}, (
Issue-Key: kinesisanalyticsv2__kms.customer-managed-key-without-flink-service-principals-rejected|_error#20|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {answer!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523 com.amazonaws.kms#TrentService
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# kinesisanalyticsv2__kms: application encryption config keeps a KeyId after reverting to an AWS owned key, and a CMK the Flink service may not use is accepted (2 causes)

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApplication

## Description
Two causes in the application encryption configuration path.

Cause 1 of 2: reverting to an AWS owned key leaves the customer key id in the description.
AWS: Smithy (kinesisanalyticsv2): ApplicationEncryptionConfigurationDescription carries KeyType (AWS_OWNED_KEY | CUSTOMER_MANAGED_KEY) and an optional KeyId. After an UpdateApplication that sets the encryption configuration back to an AWS owned key, DescribeApplication reports the description as KeyType AWS_OWNED_KEY alone — no KeyId member, because the customer key is no longer in use.
Emulator: DescribeApplication reports {'KeyId': 'arn:aws:kms:<region>:<account>:key/<id>', 'KeyType': 'AWS_OWNED_KEY'} — it keeps the previous customer key's ARN alongside the AWS-owned KeyType.
Why: a client reading the encryption description to decide whether its own key is still in use (for key retirement, deletion or audit) is told the key is still bound to the application when AWS says it is not — a contradictory pair of members no AWS response produces.
Fix: the UpdateApplication handler / application encryption state — clear the stored KeyId when the configuration reverts to AWS_OWNED_KEY, and the DescribeApplication projection must not emit KeyId for that KeyType.
Traces: kinesisanalyticsv2__kms.customer-managed-key-applied-then-reverted-to-an-aws-owned-key

Cause 2 of 2: a customer managed key whose policy does not admit the Flink service principals is accepted.
AWS: UpdateApplication validates that the service can use the named key and refuses otherwise with 403 AccessDeniedException, message 'Insufficient permissions to access KMS key, key does not exist, key is disabled or key is pending deletion: "<key-arn>"' — fixed text with <key-arn> quoted from the request. The refused update does not bump ApplicationVersionId and leaves the encryption description at {'KeyType': 'AWS_OWNED_KEY'}.
Emulator: answers HTTP 200 with the full ApplicationDetail, moves ApplicationVersionId to 2 and stores ApplicationEncryptionConfigurationDescription = {'KeyId': '<key-arn>', 'KeyType': 'CUSTOMER_MANAGED_KEY'}.
Why: an application is reported as encrypted under a key the service cannot use, so the failure a client would have seen at update time surfaces (if at all) only when the application cannot checkpoint; the AccessDeniedException branch is never taken.
Fix: the UpdateApplication handler's validation — authorize the named key against its key policy for the Flink service principals before mutating the application version.
Traces: kinesisanalyticsv2__kms.customer-managed-key-without-flink-service-principals-rejected

## Evidence
Cause 1: 'after the revert DescribeApplication reads {\'KeyId\': \'arn:aws:kms:us-west-2:000000000000:key/58bb60db-f157-41ea-848b-60be5cf7945f\', \'KeyType\': \'AWS_OWNED_KEY\'}, not an AWS owned key alone' — expected exactly {'KeyType': 'AWS_OWNED_KEY'}.
Cause 2: expected ('AccessDeniedException', 'Insufficient permissions to access KMS key, key does not exist, key is disabled or key is pending deletion: "<key-arn>"'); emulator answered 200 with ApplicationVersionId 2 and ApplicationEncryptionConfigurationDescription {'KeyId': 'arn:aws:kms:us-west-2:000000000000:key/07ca389e-9e8d-4021-a855-4a191be7a859', 'KeyType': 'CUSTOMER_MANAGED_KEY'}.

## Steps to Reproduce
1. CreateApplication (FLINK-1_20), UpdateApplication setting ApplicationEncryptionConfigurationUpdate to a customer managed key, then UpdateApplication setting it back to an AWS owned key; DescribeApplication -> the description still carries KeyId next to KeyType AWS_OWNED_KEY.
2. kms:CreateKey with a key policy that allows only the account root (no kinesisanalytics/Flink service principals); UpdateApplication naming that key -> the emulator answers 200 and records CUSTOMER_MANAGED_KEY; AWS answers 403 AccessDeniedException and leaves the version and encryption description unchanged.
