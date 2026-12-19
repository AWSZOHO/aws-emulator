Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__wafv2.update-webacl-audit-event-records-sent-lock-token-and-next-lock-token cloudtrail__wafv2.update-webacl-stale-lock-token-rejected-and-audited-with-its-error cloudtrail__wafv2.stale-lock-token-update-rejected-and-audited-with-its-error cloudtrail__wafv2.update-web-acl-audit-event-records-sent-and-next-lock-tokens
Issue-Key: cloudtrail__wafv2.update-webacl-audit-event-records-sent-lock-token-and-next-lock-token|run#11|KeyError|request_id = updated["ResponseMetadata"]["RequestId"]
Issue-Key: cloudtrail__wafv2|UpdateWebACL|WAFOptimisticLockException
Issue-Key: cloudtrail__wafv2.stale-lock-token-update-rejected-and-audited-with-its-error|run#24|AssertionError|assert len(records) == 3, (
Issue-Key: cloudtrail__wafv2.update-web-acl-audit-event-records-sent-and-next-lock-tokens|run#19|AssertionError|assert len(records) == 1, (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# wafv2 responses carry no request id and UpdateWebACL is never audited (2 causes)

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateWebACL

## Description
Two net-new root causes in cloudtrail__wafv2. Each must be closed before submitting.

Cause 1 of 2: wafv2 responses carry no request id, on success and on refusal alike.
AWS: every wafv2 response (awsJson1_1) carries the x-amzn-requestid header, which botocore surfaces as ResponseMetadata.RequestId on a successful response and inside ClientError.response["ResponseMetadata"]["RequestId"] on a refusal — a per-call value whose PRESENCE, not its content, is the requirement.
Emulator: the member is absent — reading it raises KeyError: 'RequestId' both for the UpdateWebACL success and for the stale-lock-token ClientError.
Why: a client cannot correlate a call with its audit record or quote a request id in a support escalation; any SDK retry/logging layer that reads ResponseMetadata.RequestId crashes rather than logs.
Fix: the wafv2 response serializer / HTTP layer — emit x-amzn-requestid on every response including error responses.
Traces: cloudtrail__wafv2.update-webacl-audit-event-records-sent-lock-token-and-next-lock-token, cloudtrail__wafv2.update-webacl-stale-lock-token-rejected-and-audited-with-its-error.

Cause 2 of 2: UpdateWebACL calls never reach CloudTrail event history.
AWS: wafv2 is CloudTrail-supported; each UpdateWebACL — accepted or refused with WAFOptimisticLockException ("AWS WAF couldn't save your changes because someone changed the resource after you started to edit it. Reapply your changes.", fixed text) — is recorded with eventSource wafv2.amazonaws.com, the sent LockToken in requestParameters and the NextLockToken in responseElements.
Emulator: event history holds zero UpdateWebACL records for the web ACL — "expected three audited UpdateWebACL calls ..., found 0: []" and "expected one audited UpdateWebACL ..., found 0: []".
Why: a client cannot audit web-ACL changes or prove that a stale lock token was rejected, and the lock-token chain is invisible to audit tooling.
Fix: the CloudTrail event-history recorder/state — wafv2 operations must emit management events (served and refused) carrying the lock tokens.
Traces: cloudtrail__wafv2.stale-lock-token-update-rejected-and-audited-with-its-error, cloudtrail__wafv2.update-web-acl-audit-event-records-sent-and-next-lock-tokens.

## Evidence
Cause 1 — expected updated["ResponseMetadata"]["RequestId"] (and the same on the ClientError) to be present; actual KeyError: 'RequestId' in both checks.
Cause 2 — expected 3 (resp. 1) audited UpdateWebACL records for the web ACL; actual "found 0: []" in both checks.

## Steps to Reproduce
Cause 1: wafv2 CreateWebACL then UpdateWebACL and read ResponseMetadata['RequestId']; repeat UpdateWebACL with a stale LockToken and read ResponseMetadata['RequestId'] from the ClientError.
Cause 2: make accepted and stale-lock-token UpdateWebACL calls, then poll cloudtrail LookupEvents for EventName=UpdateWebACL on that web ACL.
