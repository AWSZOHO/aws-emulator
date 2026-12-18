Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-batch-get-comment-own-and-missing-keys
Issue-Step: teardown#19
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-batch-get-comment-own-and-missing-keys assurance-control-group-delete-requires-empty-group assurance-control-group-id-rules assurance-control-group-lifecycle-in-draft-framework assurance-custom-framework-control-tree-edits assurance-custom-framework-draft-create-and-delete assurance-custom-framework-get-update-and-delete assurance-custom-framework-publish-enable-disable assurance-environment-description-update-and-delete assurance-environment-s3-connection-list-add-and-remove assurance-evidence-annotations-of-unassessed-version assurance-evidence-content-by-version assurance-evidence-metadata-update-keeps-version assurance-list-frameworks-custom-versions-and-paging assurance-project-addressed-by-bare-environment-id assurance-project-create-get-list-delete-lifecycle assurance-project-filter-limit-name-pattern-and-paging assurance-batch-get-control-custom-draft assurance-batch-get-task-unassessed-control assurance-custom-control-id-and-requirement-rules assurance-custom-control-lifecycle assurance-custom-controls-paged-and-workflow-defaults assurance-custom-framework-enabled-listing assurance-custom-framework-publish-pending-to-active assurance-draft-framework-delete-order assurance-environment-tags-overwrite-and-remove assurance-permission-set-create-refusals assurance-permission-set-update-partial-fields assurance-project-update-resource-filters assurance-s3-evidence-connection-create-and-delete assurance-chat-session-reads-on-own-environment assurance-environment-create-get-list-delete-lifecycle assurance-environment-name-and-description-length-bounds assurance-custom-framework-draft-publish-lifecycle
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|GetEnvironment|4xx->2xx|$
Issue-Key: assurance|GetEnvironment|4xx->2xx|$.__type
Issue-Key: assurance|GetEnvironment|4xx->2xx|$.message
Issue-Key: assurance|GetEnvironment|4xx->2xx|status
Issue-Key: assurance|GetFramework|4xx->2xx|$.__type
Issue-Key: assurance|GetFramework|4xx->2xx|$.message
Issue-Key: assurance|GetFramework|4xx->2xx|status
Issue-Key: assurance|GetFramework|4xx->2xx|$
Issue-Key: assurance|DeleteProject|4xx->2xx|$.__type
Issue-Key: assurance|DeleteProject|4xx->2xx|$.message
Issue-Key: assurance|DeleteProject|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 45ac5e5342598784795728d1d9b3dc3cfe169110

# Deleted environments frameworks and projects remain readable after delete

> _Note: this issue was identified against the code base at commit `45ac5e5342598784795728d1d9b3dc3cfe169110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEnvironment

## Description
Deletion is not reflected in this emulator's state: after a successful DeleteEnvironment / DeleteFramework, a read of the same resource keeps returning 200 with the full resource body indefinitely, and DeleteProject on a name that does not exist returns a success body instead of a 404. 6 causes.

Cause 1 of 6 — GetEnvironment after DeleteEnvironment keeps returning 200 (polled read).
AWS: Smithy: GetEnvironment errors include ResourceNotFoundException (httpError 404). Once the environment is deleted, GetEnvironment returns 404 with __type `com.amazon.truenorthfrontendservice#ResourceNotFoundException` and message `Environment not found: <environmentId>` — fixed text "Environment not found: " plus the environment id from the request.
Emulator: 200 with the whole Environment structure (environmentId, environmentArn, status CREATED, tags, timestamps) for the full 180s poll window, 37 attempts, never converging.
Why: a client that deletes an environment and waits for the terminal 404 never observes deletion; teardown loops and "wait until gone" waiters hang, and any state built on "the resource is gone" is wrong.
Fix: DeleteEnvironment's state mutation (the environment store must actually remove/tombstone the record) and GetEnvironment's handler lookup.
Traces: assurance-batch-get-comment-own-and-missing-keys#teardown#19 and 16 further teardown/task steps in the cluster (assurance-control-group-delete-requires-empty-group#teardown#17, assurance-custom-framework-control-tree-edits#teardown#25, assurance-project-create-get-list-delete-lifecycle#teardown#15, ...).

Cause 2 of 6 — the same stale GetEnvironment read under a 60s poll budget, 13 attempts, expected 404 and got 200. Traces: assurance-batch-get-control-custom-draft#teardown#15 plus 12 more (assurance-custom-control-lifecycle#teardown#14, assurance-permission-set-create-refusals#teardown#11, ...).

Cause 3 of 6 — non-polled GetEnvironment after delete: expected 404 with __type com.amazon.truenorthfrontendservice#ResourceNotFoundException and message "Environment not found: <environmentId>"; emulator returns 200 and no error body at all. Traces: assurance-chat-session-reads-on-own-environment#task#7; assurance-environment-create-get-list-delete-lifecycle#task#8; assurance-environment-name-and-description-length-bounds#task#6.

Cause 4 of 6 — GetFramework after DeleteFramework keeps returning 200. AWS: GetFramework errors include ResourceNotFoundException (404) with message `Framework not found: <frameworkName>`. Emulator: 200 with the framework body. Fix: DeleteFramework's state mutation and GetFramework's lookup. Traces: assurance-control-group-lifecycle-in-draft-framework#task#16; assurance-custom-framework-draft-create-and-delete#task#9; assurance-custom-framework-draft-publish-lifecycle#task#16; assurance-custom-framework-get-update-and-delete#task#11; assurance-custom-framework-publish-enable-disable#task#15; assurance-draft-framework-delete-order#task#14.

Cause 5 of 6 — the same stale GetFramework read, polled: expected 404 "Framework not found: <frameworkName>", emulator still 200 after 13 attempts over 60s. Traces: assurance-custom-framework-publish-pending-to-active#task#10.

Cause 6 of 6 — DeleteProject on an absent project returns 200 instead of 404. AWS: Smithy: DeleteProject errors include ResourceNotFoundException (404); deleting a project that does not exist returns 404 with __type com.amazon.truenorthfrontendservice#ResourceNotFoundException and message `Project not found: <projectName>` (fixed text plus the project name from the request) — DeleteProject is @idempotent in shape only, it is not a no-op on a missing name. Emulator: 200 with {"message": "Deleted project <projectName>."}. Fix: DeleteProject's handler must look the project up before reporting success. Traces: assurance-project-filter-limit-name-pattern-and-paging#task#10.

## Evidence
Representative (cause 1), fixture assurance-batch-get-comment-own-and-missing-keys step teardown#19, GetEnvironment: status expected 404, got 200; $.__type missing (expected 'com.amazon.truenorthfrontendservice#ResourceNotFoundException'); $.message missing (expected 'Environment not found: <environmentId>'); poll capped at 180s, "error code None not in ['ResourceNotFoundException'] after 37 attempt(s)", actual body a complete Environment with status CREATED.
Cause 4: GetFramework status expected 404 got 200, $.message missing (expected 'Framework not found: <frameworkName>').
Cause 6: DeleteProject status expected 404 got 200, $.__type missing, $.message 'Deleted project <projectName>.' instead of 'Project not found: <projectName>'.
40 fixture steps across 6 clusters.

## Steps to Reproduce
1. Replay fixture assurance-batch-get-comment-own-and-missing-keys through teardown#19: create an environment, DeleteEnvironment it, then poll GetEnvironment for the 404.
2. Observe GetEnvironment keeps answering 200 with the full environment body until the poll budget expires.
3. Same for frameworks: assurance-control-group-lifecycle-in-draft-framework#task#16 (DeleteFramework then GetFramework) and assurance-custom-framework-publish-pending-to-active#task#10 (polled).
4. Same for a never-created project: assurance-project-filter-limit-name-pattern-and-paging#task#10 (DeleteProject on an absent name returns 200).
