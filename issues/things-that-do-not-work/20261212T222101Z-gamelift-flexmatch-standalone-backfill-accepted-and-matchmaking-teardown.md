Issue-Source: trace-sweep-divergence
Issue-Trace: gamelift-start-match-backfill-without-live-session
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gamelift-start-match-backfill-without-live-session
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift|StartMatchBackfill|4xx->2xx|$.Message
Issue-Key: gamelift|StartMatchBackfill|4xx->2xx|$.__type
Issue-Key: gamelift|StartMatchBackfill|4xx->2xx|status
Issue-Key: gamelift|DeleteMatchmakingConfiguration|2xx->4xx|status
Issue-Key: gamelift|DeleteMatchmakingRuleSet|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.gamelift#GameLift
Issue-Trace-Services: com.amazonaws.gamelift#GameLift
Issue-Commit: fec72f006c90fd26c0d2cebc63131f368dfb6306

# GameLift FlexMatch standalone backfill accepted and matchmaking teardown refused

> _Note: this issue was identified against the code base at commit `fec72f006c90fd26c0d2cebc63131f368dfb6306`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartMatchBackfill

## Description
Three net-new causes on the gamelift FlexMatch matchmaking surface, all exercised by the fixture gamelift-start-match-backfill-without-live-session. They are bundled because they share one fault: the emulator's matchmaking-backfill path does not validate the request against the matchmaker's kind, and the matchmaking resources it then holds cannot be deleted. All three MUST be closed before this issue is resolved.

Cause 1 of 3 — StartMatchBackfill accepts GameSessionArn against a standalone matchmaker instead of rejecting it (fixture gamelift-start-match-backfill-without-live-session, step task#3).
AWS: Smithy: StartMatchBackfill input members ConfigurationName (required) and GameSessionArn (ArnStringModel, @length 1..512); modeled errors InvalidRequestException (client, httpError 400), NotFoundException, UnsupportedRegionException, InternalServiceException. The operation documentation distinguishes the two modes explicitly: with Amazon GameLift Servers managed hosting you "request a backfill match from a client service by calling this operation with a GameSessions ID", whereas "When using FlexMatch as a standalone component, request a backfill match by calling this operation WITHOUT a game session identifier", and "Only game sessions created by FlexMatch are supported for match backfill." So supplying GameSessionArn to a matchmaking configuration whose matchmaker is standalone (FlexMatchMode STANDALONE, i.e. no GameSessionQueueArns) is an invalid combination, and AWS rejects it before any ticket is created. Recorded response: HTTP 400 with __type "InvalidRequestException" and Message "GameSessionArn is not allowed for standalone matchmaker configurations". In that message the fixed text is the whole sentence "GameSessionArn is not allowed for standalone matchmaker configurations" — it has no variable parts, so it must be reproduced verbatim; the member name GameSessionArn is the modeled input member, not a value from the recording.
Emulator: returns HTTP 200 with a MatchmakingTicket body — no __type and no Message at all — so the invalid backfill is accepted and a ticket is created for it.
Why: a client that relies on AWS rejecting this combination (an SDK caller, or test code asserting that a standalone matchmaker refuses a session-scoped backfill) sees success and proceeds as though a managed-hosting backfill is in flight. Its error handling for InvalidRequestException is never exercised, and it goes on to poll for a ticket AWS would never have created, so the bug surfaces only against real AWS. Worse, the accepted ticket leaves state behind that breaks the rest of the fixture (causes 2 and 3).
Fix: StartMatchBackfill's request validation in the gamelift matchmaking handler. It must look up ConfigurationName, determine whether that configuration is a standalone matchmaker, and when GameSessionArn is present on a standalone matchmaker return InvalidRequestException/400 with the message above instead of constructing a ticket.
Traces: gamelift-start-match-backfill-without-live-session#task#3.

Cause 2 of 3 — DeleteMatchmakingConfiguration refuses to delete a configuration created in the same run (fixture gamelift-start-match-backfill-without-live-session, step teardown#4).
AWS: Smithy: DeleteMatchmakingConfiguration takes a single required member Name (MatchmakingConfigurationName, @length 1..256, pattern ^([a-zA-Z0-9-\\.]*|arn:.*:matchmakingconfiguration\\/[a-zA-Z0-9-\\.]*)$) and has an EMPTY output shape; its modeled errors are InvalidRequestException, NotFoundException, TaggingFailedException, UnsupportedRegionException and InternalServiceException. Deleting an existing matchmaking configuration by name is a success: the recorded response is HTTP 200 with an empty body. There is no modeled "configuration in use" or "has active tickets" error for this operation, so an existing configuration must be deletable regardless of tickets outstanding against it.
Emulator: returns HTTP 400 for the delete of the configuration that the same fixture created and used, where the recording has 200.
Why: teardown of a matchmaking configuration fails, so a client (or any test harness, CDK/Terraform-style cleanup, or retry loop) cannot release the resource it created. The name stays occupied, a re-create of the same name then collides, and a caller that treats 400 as a permanent client error aborts cleanup and leaks every downstream resource. Hypothesis: the refusal is a knock-on of cause 1 — the ticket wrongly created at task#3 leaves the configuration looking "in use" (or otherwise non-deletable) to the emulator — but the correct behavior is unconditional success for an existing configuration either way.
Fix: the DeleteMatchmakingConfiguration handler and the matchmaking state it consults. Deleting a configuration that exists must succeed with 200 and an empty body; only a genuinely absent name may yield NotFoundException, and no unmodeled in-use condition may block the delete.
Traces: gamelift-start-match-backfill-without-live-session#teardown#4.

Cause 3 of 3 — DeleteMatchmakingRuleSet refuses to delete a rule set during teardown (fixture gamelift-start-match-backfill-without-live-session, step teardown#5).
AWS: Smithy: DeleteMatchmakingRuleSet takes a single required member Name (MatchmakingRuleSetName, @length 1..256, pattern ^([a-zA-Z0-9-\\.]*|arn:.*:matchmakingruleset\\/[a-zA-Z0-9-\\.]*)$), has an EMPTY output shape, and models InvalidRequestException, NotFoundException, TaggingFailedException, UnsupportedRegionException and InternalServiceException. Its documentation states the one precondition: "Rule sets cannot be deleted if they are currently being used by a matchmaking configuration." In this fixture the referencing configuration is deleted first (teardown#4), so the rule set is unreferenced and the recorded response is HTTP 200 with an empty body.
Emulator: returns HTTP 400 for that delete, where the recording has 200.
Why: the rule set cannot be torn down, so its name stays occupied and a re-run that re-creates the same rule set collides; cleanup code that stops on the first 4xx leaves the matchmaking resources behind permanently. Hypothesis: the emulator still considers the rule set referenced because cause 2 left the configuration undeleted — the in-use check is evaluated against stale state rather than against the configurations that actually remain.
Why this matters beyond cause 2: even once the configuration is gone, the in-use predicate must be recomputed from live state, so this needs its own verification.
Fix: the DeleteMatchmakingRuleSet handler's in-use check and the matchmaking state it reads. An unreferenced existing rule set must delete with 200 and an empty body; the in-use refusal may fire only while a configuration that actually still exists references the rule set.
Traces: gamelift-start-match-backfill-without-live-session#teardown#5.

Related open issues, none of which covers these causes: 20261029T183132Z-gamelift-responses-omit-modeled-fields-matchmaking-defaults-terminationtime.md (missing modeled response members, not request validation or deletes), 20261029T185309Z-gamelift-updatematchmakingconfiguration-stub.md (a different, unimplemented operation) and 20261210T115815Z-gamelift-5-net-new-behavioral-defects-acceptance-required.md (behavioral ticket-state defects). The replay reported no owner for any of the three causes above.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200):

Cause 1 — divergence_key service=gamelift|StartMatchBackfill|status=400->200|keys=$.Message,$.__type,status
  fixture gamelift-start-match-backfill-without-live-session step task#3, verdict mismatch, owned_by [] (net-new)
  expected: status 400, $.__type = 'InvalidRequestException', $.Message = 'GameSessionArn is not allowed for standalone matchmaker configurations'
  actual:   status 200, $.__type missing (None), $.Message missing (None) — a MatchmakingTicket body was returned instead of the error

Cause 2 — divergence_key service=gamelift|DeleteMatchmakingConfiguration|status=200->400|keys=status
  fixture gamelift-start-match-backfill-without-live-session step teardown#4, verdict mismatch, owned_by [] (net-new)
  expected: status 200 with empty body (DeleteMatchmakingConfigurationOutput has no members)
  actual:   status 400

Cause 3 — divergence_key service=gamelift|DeleteMatchmakingRuleSet|status=200->400|keys=status
  fixture gamelift-start-match-backfill-without-live-session step teardown#5, verdict mismatch, owned_by [] (net-new)
  expected: status 200 with empty body (DeleteMatchmakingRuleSetOutput has no members)
  actual:   status 400

Model evidence (services/service-com-amazonaws-gamelift-gamelift/smithy-model/com-amazonaws-gamelift-gamelift.json):
  StartMatchBackfill: GameSessionArn optional; InvalidRequestException modeled httpError 400; docs — standalone FlexMatch backfill is requested WITHOUT a game session identifier.
  DeleteMatchmakingConfiguration: output shape empty; no in-use error modeled.
  DeleteMatchmakingRuleSet: output shape empty; docs — rule sets cannot be deleted only while a matchmaking configuration is using them.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire fixture gamelift-start-match-backfill-without-live-session end to end (replay_wire_corpus replays it as part of trace set simparity-wire-aws-v1).
3. Cause 1 — step task#3: create a matchmaking rule set and a STANDALONE matchmaking configuration (no game session queue), then call StartMatchBackfill with ConfigurationName = that configuration, a Players list, and a GameSessionArn. Observe HTTP 200 and a MatchmakingTicket; AWS answers HTTP 400 with __type InvalidRequestException and Message 'GameSessionArn is not allowed for standalone matchmaker configurations'.
4. Cause 2 — step teardown#4: call DeleteMatchmakingConfiguration with Name = the configuration created in step 3. Observe HTTP 400; AWS answers HTTP 200 with an empty body.
5. Cause 3 — step teardown#5: call DeleteMatchmakingRuleSet with Name = the rule set created in step 3 (now unreferenced once step 4 succeeds). Observe HTTP 400; AWS answers HTTP 200 with an empty body.
6. Re-replay gamelift-start-match-backfill-without-live-session#task#3, #teardown#4 and #teardown#5 to confirm all three causes are closed.
