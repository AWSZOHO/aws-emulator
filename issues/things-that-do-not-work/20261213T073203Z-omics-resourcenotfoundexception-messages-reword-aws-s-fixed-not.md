Issue-Source: trace-sweep-divergence
Issue-Trace: omics-run-cache-update-changes-behavior-and-name
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-run-cache-update-changes-behavior-and-name omics-run-cache-update-visible-in-get-and-list omics-update-workflow-version-persists-description-and-storage
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|UpdateRunCache|4xx->4xx|$.message
Issue-Key: omics|UpdateWorkflowVersion|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: d5dbfef25d1e6586334a8442d899176799f99da0

# omics ResourceNotFoundException messages reword AWS's fixed not-found text

> _Note: this issue was identified against the code base at commit `d5dbfef25d1e6586334a8442d899176799f99da0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateRunCache

## Description
Two omics update operations answer 404 for a resource that does not exist — the correct status and error type — but author their own message text instead of AWS's. The error message is part of the contract, so a client that matches on it (or surfaces it to an operator) sees text AWS never emits. Two causes, one per diverging replay step.

Cause 1 of 2: UpdateRunCache's not-found message reorders and re-capitalizes AWS's text.
AWS: Smithy UpdateRunCache (POST /runCache/{id}, success 202) models ResourceNotFoundException (httpError 404). For an id no run cache exists under, AWS's message is 'Run cache <id> not found' — fixed text 'Run cache ' ... ' not found' with the only variable part being the run-cache id taken verbatim from the request's {id} path label; the noun is lower-case 'cache' and there is no verb 'was'.
Emulator: answers 404 with the message 'Run Cache <id> was not found' — capital 'Cache' and an inserted 'was'.
Why: a client or operator tool that matches the service's not-found wording (or asserts on it in tests) fails to recognize the emulator's error, even though the status and error type are right.
Fix: the UpdateRunCache handler's not-found path — emit AWS's message template for ResourceNotFoundException.
Traces: omics-run-cache-update-changes-behavior-and-name#task#6 (same cluster also at omics-run-cache-update-visible-in-get-and-list#task#7).

Cause 2 of 2: UpdateWorkflowVersion's not-found message inserts 'with version name' where AWS says 'version'.
AWS: Smithy UpdateWorkflowVersion (POST /workflow/{workflowId}/version/{versionName}, success 202) models ResourceNotFoundException (httpError 404). For a version name the workflow has no version under, AWS's message is 'Workflow <workflowId> version <versionName> not found' — fixed text 'Workflow ', ' version ', ' not found', with the workflow id and version name taken verbatim from the request's path labels.
Emulator: answers 404 with 'Workflow <workflowId> with version name <versionName> not found', substituting 'with version name' for the fixed ' version '.
Why: as cause 1 — the message is a requirement and the emulator's differs from the service's for the same error class.
Fix: the UpdateWorkflowVersion handler's not-found path.
Traces: omics-update-workflow-version-persists-description-and-storage#task#7 (same cluster also at task#12 of that fixture).

## Evidence
Cause 1: UpdateRunCache 404 -> 404, $.message value_mismatch — expected 'Run cache 9999999876 not found', got 'Run Cache 9999999876 was not found'. '9999999876' is the request's run-cache id (a per-run value filling the template); the divergence is in the fixed text: 'cache' vs 'Cache' and the added 'was'.
Cause 2: UpdateWorkflowVersion 404 -> 404, $.message value_mismatch — expected 'Workflow 1000000 version sim2real-probe-nov-08ec30d6 not found', got 'Workflow 1000000 with version name sim2real-probe-nov-08ec30d6 not found'. The id '1000000' and version name 'sim2real-probe-nov-08ec30d6' come from the request; the divergence is the fixed segment ' version ' being rendered as ' with version name '.

## Steps to Reproduce
1. Replay omics-run-cache-update-changes-behavior-and-name and inspect task#6: UpdateRunCache against a non-existent run-cache id returns 404 with 'Run Cache <id> was not found' instead of 'Run cache <id> not found'.
2. Replay omics-update-workflow-version-persists-description-and-storage and inspect task#7: UpdateWorkflowVersion against an unknown version name returns 404 with 'Workflow <id> with version name <name> not found' instead of 'Workflow <id> version <name> not found'.
