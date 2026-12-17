Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: gamelift.describe-game-sessions-unknown-session-arn-on-own-fleet-rejected
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift.describe-game-sessions-unknown-session-arn-on-own-fleet-rejected|run#24|AssertionError|assert message.startswith("Request must contain one and only one of ") and message.endswith(
Issue-Finder-Service: com.amazonaws.gamelift#GameLift
Issue-Trace-Services: com.amazonaws.gamelift#GameLift
Issue-Commit: 78ffba4a40343319a24c4d210bbd1bd096de0a07

# gamelift DescribeGameSessions: multi-selector refusal message is worded wrongly (member order and missing "& " / trailing period)

> _Note: this issue was identified against the code base at commit `78ffba4a40343319a24c4d210bbd1bd096de0a07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeGameSessions

## Description
Cause 1 of 1: DescribeGameSessions refuses a request that names more than one (or none) of the three selectors with an InvalidRequestException whose message text does not match the message AWS words for that refusal.

AWS: Smithy (services/service-com-amazonaws-gamelift-gamelift/smithy-model/com-amazonaws-gamelift-gamelift.json): DescribeGameSessionsInput models three mutually-exclusive selectors — FleetId (FleetIdOrArn), AliasId (AliasIdOrArn) and GameSessionId (ArnStringModel) — and the operation declares InvalidRequestException (HTTP 400, "One or more parameter values in the request are invalid"). The model does not state the refusal's text, so the message itself is recorded behavior only: the recording shows AWS answering code InvalidRequestException with a message that begins with the fixed text "Request must contain one and only one of " and ends with the fixed text "GameSessionId, AliasId, & FleetId." — i.e. the whole sentence "Request must contain one and only one of GameSessionId, AliasId, & FleetId." is FIXED text: it lists the three modelled member names in the order GameSessionId, AliasId, FleetId, separates the last with "& ", and terminates with a period. No part of it is taken from the request or from state (the offending member names and values are NOT interpolated).

Emulator: the handler answers the correct code (InvalidRequestException) but the message 'Request must contain one and only one of FleetId, AliasId, GameSessionId' — the member list is in the reverse order (FleetId first, GameSessionId last), the "& " before the final alternative is missing, and the closing period is missing. The text is a hardcoded constant, ONE_SELECTOR_MESSAGE, in the handler.

Why: a client (or an SDK-level test/retry classifier) that matches on the refusal text — the documented order of alternatives, the "& " conjunction, or the sentence-terminating period — does not recognise the emulator's refusal, so a request that AWS rejects with a recognisable, actionable sentence is rejected with a differently-worded one. Error-message assertions and user-facing error surfacing both diverge, even though the status and code agree.

Fix: the DescribeGameSessions handler's validation of the mutually-exclusive selectors — specifically the fixed refusal text it emits for selectors != 1. Reword that fixed sentence to AWS's: the three member names in the order GameSessionId, AliasId, FleetId, the last preceded by "& ", and a terminating period.

Traces: gamelift.describe-game-sessions-unknown-session-arn-on-own-fleet-rejected (the same check's earlier assertions — the empty page for a fresh Anywhere fleet, and NotFoundException "GameSession <id> does not exist" for an absent session ARN — pass; only the two-selector refusal's wording diverges).

No open issue covers this: the gamelift issues listed for this service concern omitted modeled fields, upload credentials, CreateBuild role trust, ListFleets/ListBuilds/game-server-group stubs and CloudFormation resource types — none names DescribeGameSessions' selector refusal.

## Evidence
Check: gamelift.describe-game-sessions-unknown-session-arn-on-own-fleet-rejected (verdict: mismatch).

Request: DescribeGameSessions(FleetId=<the check's own ANYWHERE fleet id>, GameSessionId="arn:aws:gamelift:<region>::gamesession/<fleet-id>/<custom-location>/gsess-absent-1") — two selectors named at once.

Expected (AWS, from the recording): HTTP 400, Error.Code "InvalidRequestException", Error.Message "Request must contain one and only one of GameSessionId, AliasId, & FleetId." — all fixed text; the check asserts message.startswith("Request must contain one and only one of ") and message.endswith("GameSessionId, AliasId, & FleetId.").

Actual (emulator): HTTP 400, Error.Code "InvalidRequestException" (correct), Error.Message "Request must contain one and only one of FleetId, AliasId, GameSessionId" — reversed member order, no "& " before the final alternative, no trailing period.

Assertion raised: AssertionError: fleet and session together: message 'Request must contain one and only one of FleetId, AliasId, GameSessionId'

Source of the diverging text: services/service-com-amazonaws-gamelift-gamelift/src/ops/describe_game_sessions.rs:169-170 (const ONE_SELECTOR_MESSAGE), emitted at lines 234-241 when the count of present selectors != 1.

## Steps to Reproduce
1. Boot the emulator and point a gamelift client at it.
2. gl.create_location(LocationName=<unique custom location>); gl.create_fleet(Name=<unique>, ComputeType="ANYWHERE", Locations=[{"Location": <that location>}]) and wait for the fleet to read ACTIVE; note its FleetId.
3. Call gl.describe_game_sessions(FleetId=<that FleetId>, GameSessionId="arn:aws:gamelift:<region>::gamesession/<FleetId>/<location>/gsess-absent-1") — i.e. two selectors in one request.
4. Observe the refusal: code InvalidRequestException (correct) but message 'Request must contain one and only one of FleetId, AliasId, GameSessionId'. AWS answers 'Request must contain one and only one of GameSessionId, AliasId, & FleetId.'
5. Replay check gamelift.describe-game-sessions-unknown-session-arn-on-own-fleet-rejected to confirm.
