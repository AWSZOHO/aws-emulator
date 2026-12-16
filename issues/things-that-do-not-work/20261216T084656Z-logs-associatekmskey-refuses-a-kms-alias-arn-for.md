Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.associate-kms-key-id-over-256-chars-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: cloudwatch-logs|AssociateKmsKey|InvalidParameterException
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: ab832ac635e0fcd55220343420bef2c2759994be

# logs: AssociateKmsKey refuses a KMS alias ARN for an existing, usable key with InvalidParameterException "The specified KMS Key Id could not be found."

> _Note: this issue was identified against the code base at commit `ab832ac635e0fcd55220343420bef2c2759994be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateKmsKey

## Description
REOPENS 20261115T085008Z-logs-associatekmskey-with-a-kms-key-from-another.md: its fix left the call refused.

One net-new root cause. Cause count: 1 — it must be closed.

Cause 1 of 1: AssociateKmsKey does not resolve an ALIAS ARN as a key identifier. That earlier issue asked for InvalidParameterException "The specified KMS Key Id could not be found." on a cross-region key ARN; after the fix the emulator now answers that same refusal for a same-account, same-region alias ARN of a key that exists and whose policy permits CloudWatch Logs — a call AWS accepts.

AWS: Smithy (services/service-com-amazonaws-cloudwatchlogs-logs-20140328): AssociateKmsKey input kmsKeyId @required @length(0,256); modeled errors InvalidParameterException (client, HTTP 400), OperationAbortedException, ResourceNotFoundException, ServiceUnavailableException. kmsKeyId accepts any KMS key identifier form that fits in 256 characters — a key id, a key ARN, an alias name or an ALIAS ARN — and AWS resolves an alias ARN to its target key. With a 256-character alias ARN whose target key allows logs.<region>.amazonaws.com to Encrypt*/Decrypt*/ReEncrypt*/GenerateDataKey*/Describe*, the call succeeds (HTTP 200, empty body), DescribeLogGroups then reports kmsKeyId as exactly the alias ARN that was supplied (not the resolved key ARN), and the group goes on to store and return PutLogEvents events. The same check confirms the emulator already gets the neighbouring bound right: a 257-character kmsKeyId is correctly refused InvalidParameterException "1 validation error detected: Value at 'kmsKeyId' failed to satisfy constraint: Member must have length less than or equal to 256" and leaves the group unencrypted.

Emulator: the AssociateKmsKey call with the 256-character alias ARN is refused InvalidParameterException "The specified KMS Key Id could not be found." — the key-not-found branch — so the alias ARN is never resolved to its target key. Hypothesis: the resolver matches only key ids and key ARNs (resource part 'key/<uuid>') and treats a resource part of 'alias/<name>' as absent.

Why: encrypting a log group by alias is the standard pattern for key rotation and for templates that must not hard-code a key id — the alias is the stable handle. A client that passes an alias ARN is told the key does not exist, so it cannot encrypt the group at all, and an operator sent to look for a missing key finds one that is plainly present in ListAliases/DescribeKey. Because the refusal is classified as a bad parameter rather than a transient condition, retry logic gives up immediately.

Fix: the kmsKeyId resolution branch of the AssociateKmsKey handler in the CloudWatch Logs crate — resolve alias names and alias ARNs through KMS to their target key before the not-found/usability decision, and store the identifier as supplied so DescribeLogGroups echoes the alias ARN. The 256-character length check and the cross-region not-found behaviour that issue 20261115T085008Z added must keep working.

Traces: behavioral check logs.associate-kms-key-id-over-256-chars-rejected.

## Evidence
Failing behavioral check logs.associate-kms-key-id-over-256-chars-rejected (verdict: error — the call raised instead of succeeding).

From the replay:
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the AssociateKmsKey operation: The specified KMS Key Id could not be found.

The exception escapes at the check's positive leg, `logs.associate_kms_key(logGroupName=group, kmsKeyId=arn_at)`, where arn_at is the 256-character ARN of an alias created on a key whose policy grants logs.<region>.amazonaws.com the encrypt/decrypt actions for that log group's ARN. The preceding negative leg already matched AWS: a 257-character alias ARN was refused InvalidParameterException "1 validation error detected: Value at 'kmsKeyId' failed to satisfy constraint: Member must have length less than or equal to 256" and left the group with no kmsKeyId.

Expected (AWS): HTTP 200 with an empty body; DescribeLogGroups then reports kmsKeyId == the supplied alias ARN; PutLogEvents/GetLogEvents on the encrypted group round-trip the event.
Actual (emulator): HTTP 400 InvalidParameterException "The specified KMS Key Id could not be found."

The generated alias and log-group names, the key id and the account are per-run values; the requirement is that an alias ARN (or alias name) for an existing, logs-usable key is accepted and echoed back.

## Steps to Reproduce
1. KMS CreateKey with a policy allowing the account root kms:* and allowing Service logs.<region>.amazonaws.com the actions kms:Encrypt*, kms:Decrypt*, kms:ReEncrypt*, kms:GenerateDataKey*, kms:Describe* with Condition ArnEquals kms:EncryptionContext:aws:logs:arn = arn:<partition>:logs:<region>:<account>:log-group:<group>.
2. KMS CreateAlias on that key with a name padded so the resulting alias ARN is exactly 256 characters; confirm via ListAliases that the alias ARN length is 256.
3. logs CreateLogGroup(logGroupName=<group>).
4. logs AssociateKmsKey(logGroupName=<group>, kmsKeyId=<the 256-character alias ARN>).
   Expect: HTTP 200, empty body.
   Observed: HTTP 400 InvalidParameterException "The specified KMS Key Id could not be found."
5. DescribeLogGroups(logGroupNamePrefix=<group>) — expect kmsKeyId to equal the alias ARN supplied.
6. CreateLogStream + PutLogEvents + GetLogEvents on the group — the event must round-trip.

Replay: behavioral check logs.associate-kms-key-id-over-256-chars-rejected.
