Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sesv2.get-email-identity-verification-fields-follow-the-domain-an-address-sits-on sesv2.pending-address-identity-default-configuration-set-does-not-govern-its-sends sesv2.pending-address-identity-default-configuration-set-is-not-applied sesv2.pending-address-identity-reject-mail-from-does-not-gate-send-under-verified-domain sesv2.send-email-naming-an-inherited-address-identity-arn-rejected-as-unverified sesv2.send-while-reject-message-mail-from-pending-is-delivered sesv2.send-email-through-a-tenant-without-its-sending-resources-rejected
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2.get-email-identity-verification-fields-follow-the-domain-an-address-sits-on|run#9|AssertionError|assert got == expected_covered, (
Issue-Key: sesv2.pending-address-identity-default-configuration-set-does-not-govern-its-sends|run#14|AssertionError|assert identity["VerifiedForSendingStatus"] is True, (
Issue-Key: sesv2.pending-address-identity-default-configuration-set-is-not-applied|run#13|AssertionError|assert state["VerifiedForSendingStatus"] is True, (
Issue-Key: sesv2.pending-address-identity-reject-mail-from-does-not-gate-send-under-verified-domain|run#12|AssertionError|assert state == ("EMAIL_ADDRESS", True), (
Issue-Key: sesv2.send-email-naming-an-inherited-address-identity-arn-rejected-as-unverified|run#10|AssertionError|assert described["VerifiedForSendingStatus"] is True, (
Issue-Key: sesv2.send-while-reject-message-mail-from-pending-is-delivered|run#8|AssertionError|assert sendable is True, (
Issue-Key: sesv2|SendEmail|MessageRejected
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# sesv2: an email address under an already-verified domain is never verified for sending, so every address-identity send is refused as unverified

> _Note: this issue was identified against the code base at commit `e33768e7f8137b1a53394767b796b5d654444831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEmailIdentity

## Description
One root cause, grounded in 7 failing behavioral checks.

Cause 1 of 1: an EMAIL_ADDRESS identity created under a domain identity that is already verified reads VerifiedForSendingStatus=false forever, and the send path therefore refuses it.

AWS: Smithy GetEmailIdentity -> GET /v2/email/identities/{EmailIdentity}, output members IdentityType (enum IdentityType), VerificationStatus (enum VerificationStatus), VerifiedForSendingStatus (boolean, @default false), DkimAttributes, MailFromAttributes. Recorded behavior: when the apex domain of an address is a verified domain identity (VerificationStatus SUCCESS), CreateEmailIdentity on an address under that domain yields an identity that reads IdentityType EMAIL_ADDRESS, its OWN VerificationStatus PENDING, and VerifiedForSendingStatus true - sending authority is inherited from the verified domain, it is not gated on the address's own verification. SendEmail/SendBulkEmail from such an address are accepted and mint a MessageId; the address's own pending MAIL FROM / reject-on-MX settings do not gate the send either.

Emulator: GetEmailIdentity on the address answers 200 with VerifiedForSendingStatus false while VerificationStatus is 'PENDING', and SendEmail from that address is refused HTTP 400 MessageRejected with the message 'Email address is not verified. The following identities failed the check in region US-WEST-2: <address>'. The domain identity itself reads SUCCESS/true, so only the inherited-authority rule is missing.

Why: every client that verifies a domain once and then sends from addresses under it - the normal SES setup - cannot send at all against the emulator. It is also unable to read the correct verification view: a client that polls VerifiedForSendingStatus before sending waits forever on an identity AWS reports as sendable.

Fix: the email-identity state/read path - VerifiedForSendingStatus for an EMAIL_ADDRESS identity must be derived from the verification status of the domain the address sits on (true when that domain identity is verified), and the SendEmail/SendBulkEmail sender-identity gate must consult that same derived authority instead of the address record's own VerificationStatus.

Related but not covering: open issue 20261216T212303Z-acm-sesv2-an-email-identity-under-an-already.md reports the same shape under the acm__sesv2 service heading and carries the two acm__sesv2 S/MIME checks; it does not carry any of the sesv2 check ids below, and the send-path refusal (MessageRejected on an inherited address) is not in it. Open issue 20261029T171854Z-sesv2-email-identity-dkim-and-mail-from-attributes-are.md covers DKIM/MAIL FROM members on read, not VerifiedForSendingStatus inheritance.

Traces: the 7 failing checks listed in trace_ids.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (269/340 passed).

- sesv2.get-email-identity-verification-fields-follow-the-domain-an-address-sits-on: AssertionError: an address on the verified domain reads (type, verified, status, dkim, mail-from) ('EMAIL_ADDRESS', False, 'PENDING', 'SUCCESS', {'BehaviorOnMxFailure': 'USE_DEFAULT_VALUE'}), expected ('EMAIL_ADDRESS', True, 'PENDING', 'SUCCESS', {'BehaviorOnMxFailure': 'USE_DEFAULT_VALUE'}) - the ONLY diverging field is VerifiedForSendingStatus.
- sesv2.pending-address-identity-default-configuration-set-does-not-govern-its-sends: AssertionError: an address under a verified domain is verified for sending, got False.
- sesv2.pending-address-identity-default-configuration-set-is-not-applied: AssertionError: an address under a verified domain must be sendable while its own verification is pending; VerifiedForSendingStatus is False.
- sesv2.pending-address-identity-reject-mail-from-does-not-gate-send-under-verified-domain: AssertionError: the address identity should be EMAIL_ADDRESS and sendable through its domain; it reads ('EMAIL_ADDRESS', False).
- sesv2.send-email-naming-an-inherited-address-identity-arn-rejected-as-unverified: AssertionError: an address under the verified domain reads VerifiedForSendingStatus=False, expected True.
- sesv2.send-while-reject-message-mail-from-pending-is-delivered: AssertionError: an address under the verified domain reads VerifiedForSendingStatus=False.
- sesv2.send-email-through-a-tenant-without-its-sending-resources-rejected: botocore.errorfactory.MessageRejected: An error occurred (MessageRejected) when calling the SendEmail operation: Email address is not verified. The following identities failed the check in region US-WEST-2: <address under the verified baseline domain>.

Message parts: 'Email address is not verified. The following identities failed the check in region ' and ': ' are fixed text; the region token and the identity list are taken from the request/state. For an address under a verified domain AWS emits no refusal at all.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1; re-replay the check ids in trace_ids.
2. With a verified domain identity D (GetEmailIdentity(D) reads VerificationStatus SUCCESS, VerifiedForSendingStatus true), call CreateEmailIdentity(EmailIdentity='someone@D').
3. GetEmailIdentity(EmailIdentity='someone@D'): expect IdentityType EMAIL_ADDRESS, VerificationStatus PENDING, VerifiedForSendingStatus TRUE. The emulator returns false.
4. SendEmail(FromEmailAddress='someone@D', Destination success@simulator.amazonses.com): expect HTTP 200 with a MessageId. The emulator refuses 400 MessageRejected 'Email address is not verified. ...'.
