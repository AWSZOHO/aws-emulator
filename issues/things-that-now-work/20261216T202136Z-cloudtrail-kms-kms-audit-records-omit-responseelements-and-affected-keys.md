Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__kms.delete-alias-audit-record-carries-the-target-key-arn-its-response-omits cloudtrail__kms.disable-key-audit-record-carries-the-key-arn-its-response-omits cloudtrail__kms.reencrypt-records-last-usage-on-both-keys-under-its-one-audit-event cloudtrail__kms.trail-excluding-the-kms-event-source-delivers-other-management-events-but-no-kms-events
Issue-Key: cloudtrail__kms.delete-alias-audit-record-carries-the-target-key-arn-its-response-omits|run#30|AssertionError|assert sorted(elements) == ["keyId"] and elements["keyId"] == key_arn, (
Issue-Key: cloudtrail__kms.disable-key-audit-record-carries-the-key-arn-its-response-omits|run#20|AssertionError|assert record["responseElements"] == {"keyId": key_arn}, (
Issue-Key: cloudtrail__kms.reencrypt-records-last-usage-on-both-keys-under-its-one-audit-event|run#21|AssertionError|assert resources == sorted([source["Arn"], target["Arn"]]), (
Issue-Key: cloudtrail__kms.trail-excluding-the-kms-event-source-delivers-other-management-events-but-no-kms-events|run#35|AssertionError|assert kms_in_excluding == [], (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.kms#TrentService
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# KMS audit records omit responseElements and affected keys, and a trail excluding kms.amazonaws.com still delivers KMS events (3 causes)

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Three net-new root causes in cloudtrail__kms. Each must be closed before submitting.

Cause 1 of 3: KMS audit records carry no responseElements, so the key ARN the API response omits is not recoverable from the trail.
AWS: DeleteAlias and DisableKey return empty bodies, but their CloudTrail records carry responseElements = {"keyId": "<the target key's ARN>"} — exactly that one member, the value taken from the key the call acted on. Recorded behavior only.
Emulator: for both operations responseElements has no keys at all (keys [], keyId is the key ARN: False).
Why: the audit trail is the only place the affected key ARN appears for these calls; without it a consumer cannot tell which key an alias deletion or a key disable touched.
Fix: the CloudTrail record serializer for the kms operations — populate responseElements.keyId.
Traces: cloudtrail__kms.delete-alias-audit-record-carries-the-target-key-arn-its-response-omits, cloudtrail__kms.disable-key-audit-record-carries-the-key-arn-its-response-omits.

Cause 2 of 3: the ReEncrypt record lists neither of the two keys it used.
AWS: one ReEncrypt call produces one audit record whose Resources list names BOTH the source and the destination key ARNs (and the call updates last-used on both). Recorded behavior only.
Emulator: the record lists 0 resources — source present: False, destination present: False.
Why: a consumer cannot see which keys a re-encryption moved data between, breaking key-usage attribution.
Fix: the CloudTrail record producer for kms ReEncrypt — list both key ARNs in Resources.
Traces: cloudtrail__kms.reencrypt-records-last-usage-on-both-keys-under-its-one-audit-event.

Cause 3 of 3: an advanced event selector excluding kms.amazonaws.com does not exclude KMS events.
AWS: an advanced event selector with eventSource NotEquals ['kms.amazonaws.com'] delivers other management events to the trail but no KMS event at all. Recorded behavior only.
Emulator: the excluding trail delivered 1 KMS record (['ListAliases']) — the NotEquals exclusion on eventSource is not applied to delivery.
Why: a client that trims a high-volume source out of a trail still pays for and still receives those events, and any assertion that the source is excluded fails.
Fix: the trail's event-selector matcher — honour NotEquals on eventSource when deciding delivery.
Traces: cloudtrail__kms.trail-excluding-the-kms-event-source-delivers-other-management-events-but-no-kms-events.

## Evidence
Cause 1 — expected responseElements == {"keyId": "<key ARN>"}; actual "responseElements should be keyId set to the target key ARN; keys [], keyId is the key ARN: False" (DeleteAlias) and "responseElements should carry the key ARN the response omitted; keys were [], keyId equal to the ARN: False" (DisableKey).
Cause 2 — expected the ReEncrypt record's Resources to equal sorted([source key ARN, destination key ARN]); actual "got 0 resource(s), source present: False, destination present: False".
Cause 3 — expected the excluding trail to deliver no KMS record; actual "the trail excluding kms.amazonaws.com delivered 1 KMS record(s): ['ListAliases']".

## Steps to Reproduce
Cause 1: create a key and an alias; call DeleteAlias and DisableKey; read their records from cloudtrail LookupEvents and inspect responseElements.
Cause 2: Encrypt under key A then ReEncrypt to key B; read the ReEncrypt record and inspect Resources.
Cause 3: create two trails, one with an advanced selector whose eventSource NotEquals ['kms.amazonaws.com']; make KMS and non-KMS management calls; read the delivered log files of the excluding trail.
