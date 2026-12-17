Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amp.put-anomaly-detector-repeated-client-token-has-no-second-effect amp.put-rule-groups-namespace-repeated-client-token-has-no-second-effect amp.put-rule-groups-namespace-unparsable-expression-rejected amp.rule-groups-namespace-client-token-reused-with-other-rules-rejected amp.rule-groups-namespace-create-client-token-replay-returns-the-same-namespace amp.update-logging-configuration-token-reused-with-other-log-group-rejected amp.update-query-logging-configuration-absent-log-group-rejected
Issue-Shape-Id: com.amazonaws.amp#AmazonPrometheusService
Issue-Key: amp.put-anomaly-detector-repeated-client-token-has-no-second-effect|_refusal#7|AssertionError|raise AssertionError(f"expected the call to be refused; it returned {reply!r}")
Issue-Key: amp.put-rule-groups-namespace-repeated-client-token-has-no-second-effect|_steady#21|AssertionError|assert unchanged(seen), f"the namespace changed while it was held: {seen!r}"
Issue-Key: amp.put-rule-groups-namespace-unparsable-expression-rejected|_refused#15|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded with {answer!r}")
Issue-Key: amp.rule-groups-namespace-client-token-reused-with-other-rules-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: amp.rule-groups-namespace-create-client-token-replay-returns-the-same-namespace|run#26|AssertionError|assert got == ("ConflictException", f"A namespace with name {name} already exists in this workspace."), got
Issue-Key: amp.update-logging-configuration-token-reused-with-other-log-group-rejected|_refused#22|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded with {answer!r}")
Issue-Key: amp.update-query-logging-configuration-absent-log-group-rejected|_rejection#22|AssertionError|raise AssertionError(f"expected a refusal, the call returned {out!r}")
Issue-Finder-Service: com.amazonaws.amp#AmazonPrometheusService
Issue-Trace-Services: com.amazonaws.amp#AmazonPrometheusService
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# amp: 7 net-new causes — Put/Create writers skip existence, PromQL and idempotency-token checks, and the duplicate-namespace conflict is worded by the emulator

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRuleGroupsNamespace

## Description
Seven independent root causes in the Amazon Managed Service for Prometheus (amp) control plane. Each one must be closed before this issue is submitted. Operations affected: PutAnomalyDetector, PutRuleGroupsNamespace, CreateRuleGroupsNamespace, UpdateLoggingConfiguration, UpdateQueryLoggingConfiguration.

Cause 1 of 7: PutAnomalyDetector mints a detector for an anomalyDetectorId that was never created, instead of refusing it.
AWS: recorded behavior only — Smithy PutAnomalyDetector (PUT /workspaces/{workspaceId}/anomalydetectors/{anomalyDetectorId}, http code 202) models AccessDenied/Conflict/InternalServer/ServiceQuotaExceeded/Throttling/ValidationException and the shape doc words the operation as create-or-update, but the recorded AWS behavior for an anomalyDetectorId that was never created in the workspace is a refusal with error code ResourceNotFoundException and the message "Anomaly detector not found." (fixed text in full; no variable part), served as the service's 404 ResourceNotFoundException.
Emulator: the call is accepted with HTTP 202 and a brand-new detector, answering anomalyDetectorId/arn/status={statusCode: CREATING}/tags={} for the id the caller invented.
Why: a client that uses PutAnomalyDetector as the documented update path for an existing detector silently creates a second, untrained detector when it passes a stale or mistyped id, and never sees the not-found signal it branches on.
Fix: the PutAnomalyDetector handler in the amp service crate — it must look the detector up in workspace state and return the service's ResourceNotFoundException before any create/retrain path runs.
Traces: amp.put-anomaly-detector-repeated-client-token-has-no-second-effect.

Cause 2 of 7: PutRuleGroupsNamespace ignores clientToken idempotency — a replay with the same token and the same data re-applies the update.
AWS: Smithy PutRuleGroupsNamespace.clientToken targets IdempotencyToken and carries @idempotencyToken (length 1-64, pattern ^[!-~]+$); the operation is @idempotent. Replaying the same token with the same body answers the same name and arn and performs no second write: the stored namespace keeps the modifiedAt the first call set and stays ACTIVE. Only a fresh token updates again and moves modifiedAt forward.
Emulator: the replay is executed as a new update — DescribeRuleGroupsNamespace reports status {statusCode: UPDATING, statusReason: ""} again and a modifiedAt later than the one the first call produced, while createdAt stays put.
Why: a client retrying a PUT after a timeout (the exact case the idempotency token exists for) drives the namespace back out of ACTIVE and re-stamps modifiedAt, so any poller waiting for the first update to settle, or any change-detection keyed on modifiedAt, sees a write that AWS never performed.
Fix: the PutRuleGroupsNamespace handler/state in the amp service crate — record the token with the request it first served and short-circuit a matching replay to the stored result without touching stored data, status or modifiedAt.
Traces: amp.put-rule-groups-namespace-repeated-client-token-has-no-second-effect.

Cause 3 of 7: PutRuleGroupsNamespace accepts a rules file whose PromQL does not parse.
AWS: recorded behavior only for the message text (the model types data as the RuleGroupsNamespaceData blob and lists ValidationException, errorKind client, httpError 400). AWS parses the rules document and refuses an unparsable expression with HTTP 400, error code ValidationException and a message of the form 'Invalid RuleGroupsNamespace data: [<line>:<col>: group "<group name>", rule <n>, "<record or alert name>": could not parse expression: 1:<col in expression>: parse error: <parser reason>]'. Fixed text: "Invalid RuleGroupsNamespace data: [", "group ", "rule ", "could not parse expression: ", "parse error: ", the closing "]". Variable parts taken from the submitted document: the 1-based line and column of the expression in the rules file, the group's name, the 1-based rule index within the group, the rule's record/alert name, the 1-based column inside the expression where the parser stopped, and the parser's own reason (for an unclosed parenthesis, "unclosed left parenthesis"). The refused put must leave the namespace ACTIVE with its previous data and its previous modifiedAt.
Emulator: the put is accepted (answering name, arn, status {statusCode: UPDATING}, tags) and the broken document is stored — no validation of the rules body happens at all.
Why: a client gets a success for rules that can never evaluate; the namespace serves a document real AMP would have rejected, so the rule-authoring loop (submit, read the ValidationException, correct the expression) cannot run and broken alerting/recording rules go live.
Fix: the PutRuleGroupsNamespace validation layer in the amp service crate — parse the YAML rules document and each rule expression before accepting the write, and emit ValidationException with the message template above; CreateRuleGroupsNamespace takes the same body and needs the same gate.
Traces: amp.put-rule-groups-namespace-unparsable-expression-rejected.

Cause 4 of 7: CreateRuleGroupsNamespace does not detect an idempotency-token argument mismatch.
AWS: Smithy CreateRuleGroupsNamespace.clientToken is @idempotencyToken and the operation models ConflictException (errorKind client, httpError 409). Resending a token with the SAME arguments is accepted and answers the same name/arn; resending it with DIFFERENT data is refused with HTTP 409, code ConflictException and the message "Arguments on this idempotent request are inconsistent with arguments used in previous request(s)." (fixed text in full, no variable part). The namespace keeps the data the token first created it with and its modifiedAt does not move.
Emulator: the reuse with altered rules data is accepted with HTTP 202, answering name, arn, status {statusCode: ACTIVE} and tags — no comparison against the arguments the token was first seen with.
Why: a client that reuses a token for a genuinely different body gets silent acceptance instead of the conflict that tells it its retry bookkeeping is wrong, and the stored rules may diverge from what either call intended.
Fix: the CreateRuleGroupsNamespace handler/state in the amp service crate — persist the request fingerprint alongside the client token and answer ConflictException when a replayed token carries different arguments.
Traces: amp.rule-groups-namespace-client-token-reused-with-other-rules-rejected.

Cause 5 of 7: the duplicate-name ConflictException of CreateRuleGroupsNamespace is worded by the emulator, not as AWS words it.
AWS: recorded behavior only for the text — creating a namespace whose name already exists in the workspace is refused with code ConflictException (httpError 409) and the message "A namespace with name <name> already exists in this workspace." Fixed text: "A namespace with name " and " already exists in this workspace."; the single variable part is the requested namespace name from the request.
Emulator: answers ConflictException with "A rule groups namespace with that name already exists in the workspace; use PutRuleGroupsNamespace to update it." — different wording, no name interpolated, and an added remediation clause AWS does not emit.
Why: the error message is part of the contract; a client or test that matches AWS's sentence, or parses the namespace name out of it, does not match this one.
Fix: the CreateRuleGroupsNamespace handler's conflict message in the amp service crate.
Traces: amp.rule-groups-namespace-create-client-token-replay-returns-the-same-namespace.

Cause 6 of 7: UpdateLoggingConfiguration does not detect an idempotency-token argument mismatch.
AWS: Smithy UpdateLoggingConfiguration (PUT /workspaces/{workspaceId}/logging, http code 202) takes clientToken as @idempotencyToken and models ConflictException (client, httpError 409). The token replayed with its OWN logGroupArn is accepted and the configuration stays on that group; the same token reused with a DIFFERENT logGroupArn is refused with HTTP 409, code ConflictException and the message "Arguments on this idempotent request are inconsistent with arguments used in previous request(s)." (fixed text in full), and the configuration stays on the log group the token first moved it to. A fresh token then moves it.
Emulator: the reuse with a third log group is accepted, answering {status: {statusCode: ACTIVE}}, and the logging destination is moved.
Why: a retry of a logging update after the caller changed its mind about the destination is applied instead of refused, so the workspace's log destination can be changed by a request AWS would have rejected — and the client never learns its token is being reused inconsistently.
Fix: the UpdateLoggingConfiguration handler/state in the amp service crate — store the arguments served for each client token and refuse a mismatching replay with ConflictException.
Traces: amp.update-logging-configuration-token-reused-with-other-log-group-rejected.

Cause 7 of 7: UpdateQueryLoggingConfiguration accepts a destination log group that does not exist.
AWS: recorded behavior only for the text; the model lists ValidationException (client, httpError 400) on UpdateQueryLoggingConfiguration and constrains destinations to exactly one LoggingDestination. An update whose cloudWatchLogs.logGroupArn names a log group that CloudWatch Logs does not have is refused with HTTP 400, code ValidationException and the message "Log group destination not found" (fixed text in full, no variable part), and the existing configuration keeps its destination ARN and its filters (qspThreshold) unchanged.
Emulator: the update is accepted with HTTP 202 and {status: {statusCode: UPDATING}} — the destination ARN is never resolved against the log groups that exist.
Why: query logging is silently pointed at a destination that cannot receive logs; the caller sees success, no logs are ever delivered, and the mistyped/deleted log group is never reported.
Fix: the UpdateQueryLoggingConfiguration validation in the amp service crate — resolve each destination's logGroupArn against CloudWatch Logs state before accepting the write (the CreateQueryLoggingConfiguration path needs the same check).
Traces: amp.update-query-logging-configuration-absent-log-group-rejected.

## Evidence
All seven are replayed behavioral checks of service 'amp' (43/55 suite, amp 30/37).

Cause 1 — expected ('ResourceNotFoundException', 'Anomaly detector not found.'); got HTTP 202 {'anomalyDetectorId': 'ad-sim2real-absent-…', 'arn': 'arn:aws:aps:<region>:<account>:anomalydetector/<workspaceId>/ad-sim2real-absent-…', 'status': {'statusCode': 'CREATING'}, 'tags': {}} (AssertionError: expected the call to be refused; it returned …).

Cause 2 — after replaying PutRuleGroupsNamespace with the same clientToken and data, DescribeRuleGroupsNamespace reported {'status': {'statusCode': 'UPDATING', 'statusReason': ''}, 'modifiedAt': <later than the first update's>}; expected modifiedAt unchanged and status ACTIVE (AssertionError: the namespace changed while it was held: …).

Cause 3 — put with expr 'count(up' (line 5, expression column 9) expected ('ValidationException', 'Invalid RuleGroupsNamespace data: [5:9: group "svc-recording", rule 1, "svc:up:count": could not parse expression: 1:9: parse error: unclosed left parenthesis]'); got success {'name': …, 'arn': …, 'status': {'statusCode': 'UPDATING'}, 'tags': {…}} (AssertionError: expected a refusal, the call succeeded with …).

Cause 4 — CreateRuleGroupsNamespace replayed with the same clientToken but altered data expected ('ConflictException', 'Arguments on this idempotent request are inconsistent with arguments used in previous request(s).'); got HTTP 202 {'name': …, 'arn': …, 'status': {'statusCode': 'ACTIVE'}, 'tags': {…}}.

Cause 5 — expected ('ConflictException', 'A namespace with name <name> already exists in this workspace.'); got ('ConflictException', 'A rule groups namespace with that name already exists in the workspace; use PutRuleGroupsNamespace to update it.').

Cause 6 — UpdateLoggingConfiguration with a used token and a different logGroupArn expected ('ConflictException', 'Arguments on this idempotent request are inconsistent with arguments used in previous request(s).'); got success {'status': {'statusCode': 'ACTIVE'}}.

Cause 7 — UpdateQueryLoggingConfiguration naming a never-created log group ARN expected ('ValidationException', 'Log group destination not found'); got HTTP 202 {'status': {'statusCode': 'UPDATING'}}.

(Hosts, ports, account ids, generated workspace/namespace ids and timestamps above are this run's values, not requirements.)

## Steps to Reproduce
Replay these behavioral checks against the emulator:
1. amp.put-anomaly-detector-repeated-client-token-has-no-second-effect — CreateWorkspace, wait ACTIVE, then PutAnomalyDetector with an anomalyDetectorId ('ad-…') that was never created; expect 404 ResourceNotFoundException 'Anomaly detector not found.'
2. amp.put-rule-groups-namespace-repeated-client-token-has-no-second-effect — create a namespace, PutRuleGroupsNamespace with clientToken T and body B, wait ACTIVE, repeat the identical call with T and B, then poll DescribeRuleGroupsNamespace for ~10s; status must stay ACTIVE and modifiedAt must not move.
3. amp.put-rule-groups-namespace-unparsable-expression-rejected — PutRuleGroupsNamespace with a rules file whose recording-rule expr is 'count(up'; expect 400 ValidationException with the 'Invalid RuleGroupsNamespace data: [...]' message and the previous data/modifiedAt preserved.
4. amp.rule-groups-namespace-client-token-reused-with-other-rules-rejected — CreateRuleGroupsNamespace with clientToken T; resend unchanged (accepted); resend with different data; expect 409 ConflictException and the stored data/modifiedAt unchanged.
5. amp.rule-groups-namespace-create-client-token-replay-returns-the-same-namespace — CreateRuleGroupsNamespace twice for the same name under conditions that must conflict; compare the ConflictException message with 'A namespace with name <name> already exists in this workspace.'
6. amp.update-logging-configuration-token-reused-with-other-log-group-rejected — CreateLoggingConfiguration on group A; UpdateLoggingConfiguration to group B with token T; replay T with B (accepted); call T with group C; expect 409 ConflictException and the destination still B.
7. amp.update-query-logging-configuration-absent-log-group-rejected — CreateQueryLoggingConfiguration on an existing log group, then UpdateQueryLoggingConfiguration with a log-group ARN for a name that was never created; expect 400 ValidationException 'Log group destination not found' and the original destination/qspThreshold kept.
