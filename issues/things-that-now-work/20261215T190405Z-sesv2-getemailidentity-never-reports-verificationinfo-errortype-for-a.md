Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sesv2.email-identity-verification-info-separates-a-missing-dns-zone-from-a-pending-one
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2.email-identity-verification-info-separates-a-missing-dns-zone-from-a-pending-one|_await_verification_info#7|Timeout|time.sleep(_VERIFY_INTERVAL_S)
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 2f1f28c54ac08c0a96d1bbb4f6ad7c8b2534051d

# sesv2 GetEmailIdentity never reports VerificationInfo.ErrorType for a domain whose DKIM records are not published, so HOST_NOT_FOUND and TYPE_NOT_FOUND are indistinguishable

> _Note: this issue was identified against the code base at commit `2f1f28c54ac08c0a96d1bbb4f6ad7c8b2534051d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEmailIdentity

## Description
One net-new cause in the SESv2 email-identity read plane.

Cause 1 of 1: GetEmailIdentity reports a VerificationInfo with no ErrorType for a DOMAIN identity whose Easy DKIM records cannot be found, because the emulator gates ErrorType on the identity's VerificationStatus already being a failure (FAILED/TEMPORARY_FAILURE) and that transition is only owed 72 h after the create.

AWS: Smithy (com.amazonaws.sesv2): GetEmailIdentity GET /v2/email/identities/{EmailIdentity} -> {IdentityType, VerificationStatus (VerificationStatus: PENDING|SUCCESS|FAILED|TEMPORARY_FAILURE|NOT_STARTED), VerifiedForSendingStatus, VerificationInfo, ...}; VerificationInfo {LastCheckedTimestamp ("the last time a verification attempt was made for this identity"), LastSuccessTimestamp, ErrorType (VerificationError: SERVICE_ERROR|DNS_SERVER_ERROR|HOST_NOT_FOUND|TYPE_NOT_FOUND|INVALID_VALUE|REPLICATION_*), SOARecord}. The model documents ErrorType as "the reason for the failure describing why Amazon SES was not able to successfully verify the identity", with HOST_NOT_FOUND = "the queried hostname does not exist or was not reachable at the time of the request" and TYPE_NOT_FOUND = "the queried hostname exists but does not have the requested type of DNS record". The requirement the check asserts is general: once SES has made a verification ATTEMPT that failed to find the records, the read reports the reason of that attempt — ErrorType is a property of the last DNS lookup, not of a terminal VerificationStatus, so it is reported while the identity is still PENDING and VerifiedForSendingStatus is false. A domain under a TLD the DNS root does not delegate (RFC 2606/6761 `.invalid`) reports HOST_NOT_FOUND; a domain under a resolvable zone (a name under example.com) whose DKIM CNAME is simply absent reports TYPE_NOT_FOUND, and the two must not collapse to one value. LastCheckedTimestamp is live (not earlier than the moment the identity was created).

Emulator: for both domains the response's VerificationInfo carries no ErrorType member at all and keeps carrying none, so a client polling GetEmailIdentity for the lookup reason never gets one; the check polls for up to 240 s and is cut off at the suite's 60 s budget ("Check timed out after 60.0s"). The code path: crate::state::EmailIdentityRecord::verification_info() sets error_type only as `self.verification_status.is_failure().then(|| dkim_lookup_error(...))`, and EmailIdentityRecord::new() sets verification_due_at for a DOMAIN to created_at + DKIM_RECORD_SEARCH_WINDOW (72 h), so settle() cannot move the status to FAILED and no ErrorType is ever emitted within any emulated run. The HOST_NOT_FOUND/TYPE_NOT_FOUND discrimination itself already exists (state::dkim_lookup_error / dns_zone_can_exist) but is unreachable. No status/error-code divergence is involved: every GetEmailIdentity call here is a 200.

Why: a client that diagnoses a stalled domain verification by reading VerificationInfo.ErrorType — to tell "you published nothing / wrong record type" (TYPE_NOT_FOUND) from "this name does not resolve at all" (HOST_NOT_FOUND) — gets no reason ever, so verification-troubleshooting and setup-wizard flows that branch on ErrorType hang or report success-pending forever against the emulator while AWS answers them within minutes.

Fix: the sesv2 identity state's verification reporting — EmailIdentityRecord::verification_info() in services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/state/email_identities.rs must report the reason of the last FAILED DNS search (the existing dkim_lookup_error for the identity's domain) once a search has been made and has not found the records, independent of whether verification_status has reached FAILED; the search cadence already materialised by EmailIdentityRecord::settle (last_checked_at / VERIFICATION_PROBE_INTERVAL) is the instant that decides it. Note the related open wire issue 20261029T171854Z-sesv2-email-identity-dkim-and-mail-from-attributes-are.md (Cause 3) requires the opposite half of the same rule — no ErrorType on the very first read, before any attempt has been made — so the fix must key ErrorType to "a lookup has run and failed" (last_checked_at set, records not found) rather than to the status, satisfying both.

Traces: sesv2.email-identity-verification-info-separates-a-missing-dns-zone-from-a-pending-one. Code citations: src/state/email_identities.rs verification_info() (error_type gated on verification_status.is_failure()) and EmailIdentityRecord::new() (verification_due_at = now + DKIM_RECORD_SEARCH_WINDOW for a domain); src/state.rs verification_info_of(); src/ops/get_email_identity.rs line 222.

## Evidence
Replay of suite simparity-behavioral-aws-v1, check sesv2.email-identity-verification-info-separates-a-missing-dns-zone-from-a-pending-one.
Expected (AWS, per the model's VerificationError documentation): after CreateEmailIdentity for a domain under the undelegated `.invalid` TLD and for a domain under the resolvable example.com zone, GetEmailIdentity (200) reports VerificationInfo with ErrorType 'HOST_NOT_FOUND' for the `.invalid` name and ErrorType 'TYPE_NOT_FOUND' for the example.com child, each with a live LastCheckedTimestamp, while VerificationStatus is still PENDING and VerifiedForSendingStatus is false.
Actual (emulator): GetEmailIdentity keeps returning VerificationInfo without any ErrorType member for both identities; the check's poll (`_await_verification_info`, predicate `"ErrorType" in info`, 240 s deadline, 2 s interval) never succeeds and the check reports `Check timed out after 60.0s` instead of reaching its assertions. The identity-type and VerifiedForSendingStatus=False assertions that precede the poll pass, so the identities are created correctly; only the verification reason is missing.
Source of the behavior: EmailIdentityRecord::verification_info() emits error_type only when verification_status.is_failure(), and a DOMAIN identity's verification_due_at is created_at + 72 h (DKIM_RECORD_SEARCH_WINDOW), so verification_status never leaves PENDING during a run and ErrorType is unreachable.

## Steps to Reproduce
1. Build and boot the emulator, then point an sesv2 client at it.
2. sesv2.create_email_identity(EmailIdentity='<unique>.invalid') and sesv2.create_email_identity(EmailIdentity='<unique>.example.com').
3. Poll sesv2.get_email_identity(EmailIdentity=<each domain>) every 2 s and inspect the VerificationInfo member.
4. Observe that VerificationInfo never contains ErrorType (and so never distinguishes HOST_NOT_FOUND for the `.invalid` name from TYPE_NOT_FOUND for the example.com child), while VerificationStatus stays 'PENDING'.
5. Re-replay sesv2.email-identity-verification-info-separates-a-missing-dns-zone-from-a-pending-one to confirm the fix (it must now reach a verdict well inside the 60 s budget).
