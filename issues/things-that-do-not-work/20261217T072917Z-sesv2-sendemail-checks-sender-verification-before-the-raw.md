Issue-Source: trace-sweep-divergence
Issue-Trace: send-email-raw-mime-part-ceiling-ahead-of-sender-verification
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: send-email-raw-mime-part-ceiling-ahead-of-sender-verification
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|SendEmail|4xx->4xx|$headers.x-amzn-errortype
Issue-Related: 20261206T150600Z-sesv2-sendemail-unverified-identity-refusal-names-the-destination-addresses.md
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 51816ea51eb2129848ca81335493d1be042a636a

# SESv2 SendEmail checks sender verification before the raw MIME section ceiling

> _Note: this issue was identified against the code base at commit `51816ea51eb2129848ca81335493d1be042a636a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendEmail

## Description
Cause 1 of 1 - SendEmail with a raw MIME message past the section ceiling reports the identity-verification refusal instead of the MIME refusal.
AWS: Smithy SendEmail POST /v2/email/outbound-emails, input {Content -> EmailContent (required), FromEmailAddress, Destination, ConfigurationSetName, ...}, errors AccountSuspendedException(400), BadRequestException(400) 'The input you provided is invalid.', LimitExceededException(400), MailFromDomainNotVerifiedException(400), MessageRejected(400), NotFoundException(404), SendingPausedException(400), TooManyRequestsException(429). The MIME section ceiling is service-side (recorded behavior only): a Content.Raw message whose MIME section count exceeds 500 is refused HTTP 400 with the message 'MIME section count exceeds 500.' - entirely fixed text naming the limit, carrying no request value - and the recording shows this refusal is reached even though the From address is NOT a verified identity, i.e. the request-shape check on the raw message runs AHEAD of the identity-verification gate. (Hypothesis: the refusal is the modeled input-validation error class rather than MessageRejected, since the recording asserts only that an x-amzn-errortype header is present and not its literal value.)
Emulator: the same request is refused HTTP 400 with x-amzn-errortype 'MessageRejected' and the message 'Email address is not verified. The following identities failed the check in region <REGION>: <ADDRESS>' - the verification gate fires first and the MIME section count is never checked at all.
Why: the client is told to verify an identity when the actual defect is a malformed message it must fix instead; verifying the identity would just surface the same failure again with a different message. Validation ordering is itself the contract here - the fixture exists to pin that the message-shape check precedes the identity gate - so a client cannot discover the 500-section ceiling through the API at all.
Fix: SendEmail's request validation - validate Content.Raw's MIME structure (including the 500-section ceiling) before the FromEmailAddress identity-verification gate, and raise the MIME refusal with its own error type and message.
Traces: send-email-raw-mime-part-ceiling-ahead-of-sender-verification#task#2.

## Evidence
Replay of simparity-wire-aws-v1 (418/495 steps passed).

send-email-raw-mime-part-ceiling-ahead-of-sender-verification#task#2 (SendEmail, status 400 on both sides): $.message expected 'MIME section count exceeds 500.'; got 'Email address is not verified. The following identities failed the check in region US-WEST-2: sim2real-probe-mime-0f261fbe@example.com' (the region and address are this run's values filling the emulator's verification template). $headers.x-amzn-errortype: expected a shaped error type (not asserted literally), got 'MessageRejected'.

Smithy reference (services/service-com-amazonaws-sesv2-simpleemailservice-v2): SendEmail POST /v2/email/outbound-emails, Content required, errors include BadRequestException(400) and MessageRejected(400); no MIME section constraint is modeled, so the ceiling is recorded behavior only.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus; re-replay send-email-raw-mime-part-ceiling-ahead-of-sender-verification#task#2.
2. Without verifying the sender identity, call SendEmail with Content.Raw holding a multipart message whose MIME section count exceeds 500.
3. Expect HTTP 400 with message 'MIME section count exceeds 500.' - the MIME-shape refusal, raised ahead of the unverified-identity gate - not the 'Email address is not verified...' MessageRejected refusal.
