Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__logs.create-lookup-table-with-asymmetric-key-rejected-symmetric-twin-serves
Issue-Key: kms__logs.create-lookup-table-with-asymmetric-key-rejected-symmetric-twin-serves|run#20|AssertionError|assert graded == ("InvalidParameterException",
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kms#TrentService
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# kms__logs: CreateLookupTable refuses an asymmetric kmsKeyId with its own invented message instead of the KMS validation text AWS returns

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLookupTable

## Description
Cause 1 of 1: the asymmetric-key refusal is worded by the emulator rather than relayed from KMS.
AWS: Smithy (logs): CreateLookupTable models InvalidParameterException (client, 400). CloudWatch Logs validates the named key by asking KMS for a data key, so an asymmetric key is refused 400 InvalidParameterException with the message "Failed to validate KMS key '<key-arn>': You cannot generate a data key with an asymmetric CMK" followed by the KMS call's own request id (which varies per request and is not part of the requirement). The fixed text is "Failed to validate KMS key '" / "': You cannot generate a data key with an asymmetric CMK"; <key-arn> is the kmsKeyId from the request. After the refusal GetLookupTable answers ResourceNotFoundException "Lookup table '<name>' not found in account '<account>'", and the identical call with a symmetric key succeeds.
Emulator: answers ('InvalidParameterException', 'Invalid key usage specified, only encrypt/decrypt are supported.') — the right error code, but a message that names neither the key nor the KMS failure and shares no text with AWS's.
Why: the message is the only place the offending key and the underlying KMS reason appear; a client (or an operator reading logs) that matches on AWS's wording, or extracts the key ARN from it, gets nothing, and the failure looks like a key-usage typo rather than an asymmetric-key rejection from KMS.
Fix: the CreateLookupTable handler's key validation and error mapping — relay the KMS validation failure in AWS's wording with the key ARN interpolated.
Traces: kms__logs.create-lookup-table-with-asymmetric-key-rejected-symmetric-twin-serves

## Evidence
Expected (AWS): ('InvalidParameterException', "Failed to validate KMS key '<key-arn>': You cannot generate a data key with an asymmetric CMK" + the KMS request-id suffix).
Actual (emulator): "an asymmetric key gave ('InvalidParameterException', 'Invalid key usage specified, only encrypt/decrypt are supported.')".

## Steps to Reproduce
1. kms:CreateKey with KeySpec=RSA_2048, KeyUsage=ENCRYPT_DECRYPT.
2. logs:CreateLookupTable(lookupTableName=<name>, tableBody=<csv>, kmsKeyId=<that key's ARN>) -> the emulator answers InvalidParameterException 'Invalid key usage specified, only encrypt/decrypt are supported.'; AWS answers InvalidParameterException "Failed to validate KMS key '<key-arn>': You cannot generate a data key with an asymmetric CMK ...".
3. Retry with a symmetric key -> both accept.
