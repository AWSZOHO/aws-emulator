Issue-Source: trace-sweep-divergence
Issue-Trace: backup-external-appliance-lookup-and-listing-errors
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: backup-external-appliance-lookup-and-listing-errors unknown-appliance-and-malformed-provider-refusals backup-external-sizing-rule-frequency-floor-and-list-token-pattern list-appliances-next-token-length
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external|GetAppliance|4xx->4xx|$.Message
Issue-Key: backup-external|ListAppliances|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# backup-external error messages for an unknown appliance and an unissued NextToken use emulator wording, not AWS text

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppliance

## Description
TWO causes, both hand-written refusal messages in operation handlers (as opposed to the constraint-validation renderer covered by the companion bundle on this service). In both the HTTP status and the error code are correct and only the message text diverges, so the refusal happens but no client can recognise it.

Cause 1 of 2: GetAppliance's ResourceNotFoundException message is phrased by the emulator, not by AWS (fixture backup-external-appliance-lookup-and-listing-errors, step task#1).
AWS: Smithy GetAppliance declares ResourceNotFoundException (errorKind client, httpError 404) for an ApplianceArn that names no appliance. Recorded behavior: status 404, body member $.Message = "Appliance not found: <applianceId>". The fixed text is "Appliance not found: " and the single variable part is the appliance IDENTIFIER taken from the request's ApplianceArn — the 36-character id after the last ':' — NOT the whole ARN, and the message carries no trailing period and no resource-type word.
Emulator: answers 404 with $.Message = "The specified resource was not found: appliance <fullArn>." — a different sentence, the full ARN instead of the bare id, and a trailing period. Built by appliance_not_found(&input.appliance_arn) at services/service-com-amazonaws-backupexternal-backupexternal/src/ops/get_appliance.rs:180 (helper in src/ops/types).
Why: a caller that distinguishes "this appliance id is gone" from other 404s by the message text, or that parses the id out of the message to retry/clean up, reads a sentence AWS never sends and extracts an ARN where an id was promised.
Fix: the GetAppliance handler's not-found branch and the shared appliance_not_found helper it calls — render "Appliance not found: " + the appliance id parsed from the requested ARN.
Traces: backup-external-appliance-lookup-and-listing-errors#task#1 (also unknown-appliance-and-malformed-provider-refusals#task#1).

Cause 2 of 2: ListAppliances refuses an unissued NextToken with the generic invalid-parameter template (fixture backup-external-appliance-lookup-and-listing-errors, step task#5).
AWS: Smithy ListAppliancesInput.NextToken targets NextToken (@length 1..5000, @pattern ^[!-~]+$) and the operation declares ValidationException (httpError 400). A token that satisfies those constraints but was never issued by this service is refused with status 400, code ValidationException and $.Message = "Invalid NextToken" — entirely fixed text, no request or state values interpolated.
Emulator: answers 400/ValidationException with $.Message = "The request contains invalid parameters: nextToken is not a continuation token this operation issued.", the service's generic invalid_parameter(member, reason) template (see src/ops/list_appliances.rs).
Why: a paginating client that tells a stale or forged continuation token apart from other validation faults by matching "Invalid NextToken" never fires its restart-from-page-one path, and retries a token the service will keep rejecting.
Fix: the ListAppliances handler's unissued-token branch — emit the fixed message "Invalid NextToken" instead of the generic invalid_parameter template.
Traces: backup-external-appliance-lookup-and-listing-errors#task#5 (also backup-external-sizing-rule-frequency-floor-and-list-token-pattern#task#4, list-appliances-next-token-length#task#2).

NOTE: open issue 20261216T194918Z-backup-external-createappliance-omits-image-skips-role-idempotency.md (cause 3) reports the same "Invalid NextToken" wording from the BEHAVIORAL suite. It carries none of the replay keys above, so the wire cause is filed here; closing that issue's cause 3 should be confirmed by re-replaying backup-external-appliance-lookup-and-listing-errors#task#5. Cause 1 is not covered by any open issue.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (64 steps, 3 passed, 61 mismatched, 11 divergence clusters — all backup-external).

Cause 1 — GetAppliance, fixture backup-external-appliance-lookup-and-listing-errors step task#1, cluster of 2 steps (also unknown-appliance-and-malformed-provider-refusals#task#1). expected_status 404, actual_status 404; divergent key $.Message:
  expected $.Message = "Appliance not found: 00000000-0000-4000-8000-000000000000"
  actual   $.Message = "The specified resource was not found: appliance arn:aws:backup-external:us-west-2:000000000000:appliance:00000000-0000-4000-8000-000000000000."
  (The id/ARN shown is this corpus's fill-in; the requirement is the fixed text plus the id taken from the request.)

Cause 2 — ListAppliances, fixture backup-external-appliance-lookup-and-listing-errors step task#5, cluster of 3 steps (also backup-external-sizing-rule-frequency-floor-and-list-token-pattern#task#4, list-appliances-next-token-length#task#2). expected_status 400, actual_status 400; divergent key $.Message:
  expected $.Message = "Invalid NextToken"
  actual   $.Message = "The request contains invalid parameters: nextToken is not a continuation token this operation issued."

## Steps to Reproduce
Boot the emulator and point a backup-external client at its data listener (replay_wire_corpus reproduces both):

Cause 1: GET /appliances/appliance/arn:aws:backup-external:<region>:<account>:appliance:<a well-formed 36-char id that was never created> — fixture backup-external-appliance-lookup-and-listing-errors step task#1. The response is 404/ResourceNotFoundException (correct) but $.Message reads "The specified resource was not found: appliance <full arn>." instead of "Appliance not found: <id>".

Cause 2: GET /appliances/appliance?nextToken=<a token matching ^[!-~]+$ of length 1..5000 that this emulator never issued> — same fixture, step task#5. The response is 400/ValidationException (correct) but $.Message is the generic invalid-parameter sentence instead of "Invalid NextToken".
