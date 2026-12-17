Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-application-status-check-associate-client-token-replay
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-application-status-check-associate-client-token-replay ec2-application-status-check-delete-client-token-replay ec2-application-status-check-client-token-retry ec2-network-acl-client-token-replay-and-parameter-mismatch ec2-image-usage-report-client-token-replay-returns-one-report ec2-application-status-check-disassociate-client-token-replay ec2-secondary-network-delete-client-token-replay
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|AssociateApplicationStatusCheck|4xx->2xx|$.Response
Issue-Key: ec2|AssociateApplicationStatusCheck|4xx->2xx|status
Issue-Key: ec2|DeleteApplicationStatusCheck|4xx->2xx|$.Response
Issue-Key: ec2|DeleteApplicationStatusCheck|4xx->2xx|status
Issue-Key: ec2|CreateNetworkAcl|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateImageUsageReport|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeApplicationStatusCheckAssociations|2xx->2xx|$.DescribeApplicationStatusCheckAssociationsResponse.associationSet.item
Issue-Key: ec2|DescribeApplicationStatusChecks|2xx->2xx|$.DescribeApplicationStatusChecksResponse.applicationStatusCheckSet
Issue-Key: ec2|DisassociateApplicationStatusCheck|2xx->2xx|$.DisassociateApplicationStatusCheckResponse.successfulResultSet
Issue-Key: ec2|DisassociateApplicationStatusCheck|2xx->2xx|$.DisassociateApplicationStatusCheckResponse.unsuccessfulResultSet
Issue-Key: ec2|DeleteSecondaryNetwork|2xx->4xx|$.DeleteSecondaryNetworkResponse
Issue-Key: ec2|DeleteSecondaryNetwork|2xx->4xx|status
Issue-Related: 20261217T094653Z-ec2-dryrun-is-answered-after-parameter-validation-on.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 client-token replays are not idempotent and the mismatch message is emulator-authored

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateApplicationStatusCheck

## Description
9 causes. EC2 keys a mutating request on its ClientToken: a replay with DIFFERENT parameters is refused 400 'IdempotentParameterMismatch', and a replay with the SAME parameters repeats the first outcome without mutating state again. The emulator accepts the mismatching replay (200) or refuses the identical one (400), and where it does refuse it sends its own sentence. Related open issue that does not carry these replay keys: 20261217T064940Z-ec2-client-token-replays-with-different-parameters-are.md.

Cause 1 of 9: AssociateApplicationStatusCheck replayed with different parameters.
  AWS: 400 IdempotentParameterMismatch, 'Wrong arguments for request with token <clientToken>' (the token is the request's own).
  Emulator: 200 — the association is made a second time.
  Why: a retrying client silently double-associates instead of being told its token is reused.
  Fix: the operation's client-token store and its mismatch check.
  Traces: ec2-application-status-check-associate-client-token-replay#task#5

Cause 2 of 9: DeleteApplicationStatusCheck replayed with different parameters.
  AWS: 400 IdempotentParameterMismatch, 'Wrong arguments for request with token <clientToken>'.
  Emulator: 200.
  Fix: DeleteApplicationStatusCheck client-token check.
  Traces: ec2-application-status-check-delete-client-token-replay#task#6

Cause 3 of 9: CreateApplicationStatusCheck mismatch message.
  AWS: 'Wrong arguments for request with token <clientToken>'.
  Emulator: 'Parameters on this idempotent request are inconsistent with parameters used in previous request(s)' — the token is not named.
  Why: the client cannot tell WHICH token collided.
  Fix: the shared idempotency error message (it must interpolate the request's token).
  Traces: ec2-application-status-check-client-token-retry#task#4

Cause 4 of 9: CreateNetworkAcl mismatch message. Same divergence as cause 3.
  AWS: 'Wrong arguments for request with token <clientToken>'.  Emulator: the canned 'Parameters on this idempotent request ...' sentence.
  Fix: CreateNetworkAcl idempotency error.
  Traces: ec2-network-acl-client-token-replay-and-parameter-mismatch#task#6

Cause 5 of 9: CreateImageUsageReport mismatch message.
  AWS: 'ClientToken does not match previously used parameters'.
  Emulator: the canned 'Parameters on this idempotent request ...' sentence.
  Fix: CreateImageUsageReport idempotency error.
  Traces: ec2-image-usage-report-client-token-replay-returns-one-report#task#8

Cause 6 of 9: DescribeApplicationStatusCheckAssociations after the replay.
  AWS: one association for the token.
  Emulator: two items in associationSet (the replay created a second).
  Why: visible state duplication, the downstream effect of cause 1.
  Fix: the association state keyed by client token.
  Traces: ec2-application-status-check-associate-client-token-replay#task#7

Cause 7 of 9: DescribeApplicationStatusChecks after a replayed delete.
  AWS: applicationStatusCheckSet still carries the check (the replayed delete is a no-op).
  Emulator: applicationStatusCheckSet is empty — the replay deleted it.
  Fix: DeleteApplicationStatusCheck idempotent replay handling.
  Traces: ec2-application-status-check-delete-client-token-replay#task#7

Cause 8 of 9: DisassociateApplicationStatusCheck replay.
  AWS: the replay reports the association under successfulResultSet and leaves unsuccessfulResultSet empty.
  Emulator: the two sets are inverted — the association is reported unsuccessful with reason 'The application status check is not associated with this target'.
  Why: a retry looks like a failure.
  Fix: DisassociateApplicationStatusCheck replay handling.
  Traces: ec2-application-status-check-disassociate-client-token-replay#task#9

Cause 9 of 9: DeleteSecondaryNetwork replayed with the same token.
  AWS: 200, repeating the first delete's response body.
  Emulator: 400, no DeleteSecondaryNetworkResponse.
  Fix: DeleteSecondaryNetwork client-token replay handling.
  Traces: ec2-secondary-network-delete-client-token-replay#task#4

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 9 mismatch clusters). Representative: fixture ec2-application-status-check-associate-client-token-replay step task#5 — expected 400 with $.Response.Errors.Error = {Code: 'IdempotentParameterMismatch', Message: 'Wrong arguments for request with token <token>'}; actual 200 with no Response element. Step task#7 of the same fixture then shows two associationSet items where the recording has one.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Call the named operation twice with the same ClientToken and different parameters (causes 1-5) or identical parameters (causes 6-9) and compare the second response and the following Describe with the recording.
