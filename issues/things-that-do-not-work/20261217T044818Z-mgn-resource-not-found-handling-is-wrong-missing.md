Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-network-migration-insights-of-own-definition
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-network-migration-insights-of-own-definition mgn-remote-source-action-invocations-unknown-job-rejected mgn-remote-source-action-lifecycle
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListNetworkMigrationInsights|4xx->2xx|$.__type
Issue-Key: mgn|ListNetworkMigrationInsights|4xx->2xx|$.message
Issue-Key: mgn|ListNetworkMigrationInsights|4xx->2xx|$.resourceId
Issue-Key: mgn|ListNetworkMigrationInsights|4xx->2xx|$.resourceType
Issue-Key: mgn|ListNetworkMigrationInsights|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: mgn|ListNetworkMigrationInsights|4xx->2xx|status
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|$.message
Issue-Key: mgn|ListRemoteSourceActionInvocations|4xx->4xx|$.resourceType
Issue-Key: mgn|UpdateRemoteSourceAction|4xx->4xx|$.message
Issue-Key: mgn|UpdateRemoteSourceAction|4xx->4xx|$.resourceType
Issue-Key: mgn|DeleteRemoteSourceAction|4xx->4xx|$.message
Issue-Key: mgn|DeleteRemoteSourceAction|4xx->4xx|$.resourceType
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 70c477954bbe0e2ee4d32a8b98e986d734ac867f

# mgn resource-not-found handling is wrong: missing 404 on ListNetworkMigrationInsights and shape-name resourceType/message wording (4 causes)

> _Note: this issue was identified against the code base at commit `70c477954bbe0e2ee4d32a8b98e986d734ac867f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListNetworkMigrationInsights

## Description
Four distinct causes in mgn's ResourceNotFoundException path. All four are net-new: no open mgn issue covers remote source actions or network-migration insights (the nearest, 20261215T031800Z-mgn-uninitialized-account-refusal-masks-modeled-404-and.md, is about the account-initialization gate masking errors on other operations, and these replays reach the handlers).

Cause 1 of 4 - ListNetworkMigrationInsights does not reject an unknown networkMigrationExecutionID (fixture mgn-network-migration-insights-of-own-definition, step task#6).
AWS: Smithy: ListNetworkMigrationInsights binds errors ResourceNotFoundException (httpError 404), ValidationException, AccessDeniedException, ThrottlingException; input member networkMigrationExecutionID is a 36-char UUID. When the request names an execution id that does not exist under the given definition, the recorded response is HTTP 404 with __type 'com.amazon.mgn#ResourceNotFoundException', x-amzn-errortype 'ResourceNotFoundException', resourceType 'NetworkMigrationExecution', resourceId set to the requested execution id, and message "NetworkMigrationExecution with Id: '<executionId>' was not found" - fixed text is "NetworkMigrationExecution with Id: '" + "' was not found", and the quoted id is the networkMigrationExecutionID taken from the request.
Emulator: answers HTTP 200 with an insights page and none of message/resourceId/resourceType/__type present.
Why: a client that asks for insights of an execution id that was never created (typo, stale id, deleted execution) is told the lookup succeeded and gets an empty/wrong list instead of ResourceNotFoundException, so error handling and retry logic never fire and the caller silently treats a non-existent execution as having no insights.
Fix: the ListNetworkMigrationInsights handler must resolve networkMigrationExecutionID against state and raise the modeled ResourceNotFoundException before building a page.

Cause 2 of 4 - ListRemoteSourceActionInvocations' 404 uses the internal shape name instead of the service's resource display name (fixture mgn-remote-source-action-invocations-unknown-job-rejected, step task#1).
AWS: Smithy: ListRemoteSourceActionInvocations binds ResourceNotFoundException (httpError 404); input member remoteSourceActionJobID matches ^rsajob-[0-9a-zA-Z]{17}$. Recorded response for an unknown job id is HTTP 404 with resourceType 'Remote source action job' and message "Remote source action job with Id: '<jobId>' was not found" - the fixed text is "Remote source action job with Id: '" + "' was not found" and the quoted value is the remoteSourceActionJobID from the request. AWS words this error with the human-readable resource name, not the modelled shape name.
Emulator: status 404 is right, but it answers resourceType 'RemoteSourceActionJob' and message "RemoteSourceActionJob with Id: 'rsajob-...' was not found".
Why: clients and operators that branch on resourceType, or that surface the service's message verbatim, see an identifier mgn never emits; any assertion or dashboard keyed on 'Remote source action job' misses.
Fix: the not-found error construction for the remote-source-action-job resource (its handler/validation layer) must emit the display name in both resourceType and the message template.

Cause 3 of 4 - UpdateRemoteSourceAction's 404 drops the account clause and uses the shape name (fixture mgn-remote-source-action-lifecycle, step task#11).
AWS: Smithy: UpdateRemoteSourceAction binds ResourceNotFoundException (httpError 404); remoteSourceActionID matches ^rsa-[0-9a-zA-Z]{17}$. Recorded response for an id deleted earlier in the same fixture is 404 with resourceType 'Remote source action' and message "Remote source action with Id: '<rsaId>' was not found in account <accountId>" - fixed text "Remote source action with Id: '", "' was not found in account "; the quoted id is the request's remoteSourceActionID and the account is the account the request is served for.
Emulator: resourceType 'RemoteSourceAction' and message "RemoteSourceAction with Id: '<rsaId>' was not found" - shape name, and the " in account <accountId>" clause is missing entirely.
Why: the message no longer tells the caller which account the lookup missed in, which is the whole point of the clause for cross-account (accountID member) calls, and resourceType again carries a value the real service never returns.
Fix: same not-found error construction for the remote-source-action resource, used by the UpdateRemoteSourceAction handler.

Cause 4 of 4 - DeleteRemoteSourceAction's 404 has the identical defect (fixture mgn-remote-source-action-lifecycle, step task#12).
AWS: Smithy: DeleteRemoteSourceAction binds ResourceNotFoundException (httpError 404). Recorded response: resourceType 'Remote source action', message "Remote source action with Id: '<rsaId>' was not found in account <accountId>" with the same fixed text and the same request/state-derived values as cause 3.
Emulator: resourceType 'RemoteSourceAction', message "RemoteSourceAction with Id: '<rsaId>' was not found".
Why: as cause 3 - a delete of an already-deleted action reports an error whose type and text do not match the service contract.
Fix: as cause 3; fixing the shared error builder should close causes 2-4 together, but each must be re-replayed.

Traces: mgn-network-migration-insights-of-own-definition#task#6; mgn-remote-source-action-invocations-unknown-job-rejected#task#1; mgn-remote-source-action-lifecycle#task#11; mgn-remote-source-action-lifecycle#task#12.

## Evidence
Cause 1 - ListNetworkMigrationInsights, mgn-network-migration-insights-of-own-definition#task#6: expected 404, got 200; $.message missing (expected "NetworkMigrationExecution with Id: '0f0e0d0c-0b0a-4909-8807-47709470e5de' was not found"), $.resourceId missing (expected the requested execution id), $.resourceType missing (expected 'NetworkMigrationExecution'), $.__type missing (expected 'com.amazon.mgn#ResourceNotFoundException'), $headers.x-amzn-errortype missing.
Cause 2 - ListRemoteSourceActionInvocations, mgn-remote-source-action-invocations-unknown-job-rejected#task#1: status 404 matches; $.message value_mismatch - expected "Remote source action job with Id: 'rsajob-fcdbeeda7bdd07962' was not found", got "RemoteSourceActionJob with Id: 'rsajob-fcdbeeda7bdd07962' was not found"; $.resourceType value_mismatch - expected 'Remote source action job', got 'RemoteSourceActionJob'.
Cause 3 - UpdateRemoteSourceAction, mgn-remote-source-action-lifecycle#task#11: $.message value_mismatch - expected "Remote source action with Id: 'rsa-99704e5bca38d2d90' was not found in account 000000000000", got "RemoteSourceAction with Id: 'rsa-99704e5bca38d2d90' was not found"; $.resourceType value_mismatch - expected 'Remote source action', got 'RemoteSourceAction'.
Cause 4 - DeleteRemoteSourceAction, mgn-remote-source-action-lifecycle#task#12: identical expected/actual pair to cause 3.
(The quoted ids and the account number are the values of this recording; the requirement is the fixed text plus the id from the request and the account being served.)

## Steps to Reproduce
1. Replay fixture mgn-network-migration-insights-of-own-definition against the emulator: at step task#6 POST /network-migration/ListNetworkMigrationInsights with a valid networkMigrationDefinitionID and a networkMigrationExecutionID that was never created - observe 200 instead of 404 ResourceNotFoundException.
2. Replay mgn-remote-source-action-invocations-unknown-job-rejected step task#1: POST /ListRemoteSourceActionInvocations with an unknown remoteSourceActionJobID - observe resourceType 'RemoteSourceActionJob' and the shape-name message.
3. Replay mgn-remote-source-action-lifecycle steps task#11 and task#12: create an action, delete it, then call UpdateRemoteSourceAction and DeleteRemoteSourceAction with the same remoteSourceActionID - observe resourceType 'RemoteSourceAction' and a message missing the "in account <accountId>" clause.
