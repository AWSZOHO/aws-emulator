Issue-Source: trace-sweep-divergence
Issue-Trace: workspaces-create-workspaces-batch-start-stop-reboot
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workspaces-create-workspaces-batch-start-stop-reboot
Issue-Shape-Id: com.amazonaws.workspaces#WorkspacesService
Issue-Key: workspaces|CreateWorkspaces|2xx->2xx|$.FailedRequests[*].ErrorCode
Issue-Key: workspaces|CreateWorkspaces|2xx->2xx|$.FailedRequests[*].ErrorMessage
Issue-Finder-Service: com.amazonaws.workspaces#WorkspacesService
Issue-Trace-Services: com.amazonaws.workspaces#WorkspacesService
Issue-Commit: a65c8e4d80d93825f4d46043a149e0dd992d6306

# CreateWorkspaces reports the wrong unresolvable resource in a FailedRequests element

> _Note: this issue was identified against the code base at commit `a65c8e4d80d93825f4d46043a149e0dd992d6306`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkspaces

## Description
One cause.

Cause 1 of 1: a `CreateWorkspaces` batch element that cannot be created is reported in `FailedRequests` with the per-item `ErrorCode`/`ErrorMessage` of the WRONG resource — the directory instead of the bundle.

AWS: `CreateWorkspaces` answers 200 and reports a per-element refusal inside the body. Smithy (services/service-com-amazonaws-workspaces-workspacesservice/smithy-model/com-amazonaws-workspaces-workspacesservice.json): `CreateWorkspaces` input `Workspaces` (WorkspaceRequestList, @length 1..25, required), output `FailedRequests` -> `FailedCreateWorkspaceRequests` -> `FailedCreateWorkspaceRequest{WorkspaceRequest, ErrorCode -> ErrorType, ErrorMessage -> Description}`; the operation models only `InvalidParameterValuesException` and `ResourceLimitExceededException` (both HTTP 400), so a missing resource is NOT a top-level error. `ErrorCode` doc: "The error code that is returned if the WorkSpace cannot be created"; `ErrorMessage` doc: "The text of the error message that is returned if the WorkSpace cannot be created". `ErrorType` is an open string, so the value list is recorded behavior only. The recorded response for the batch element at `FailedRequests[1]` carries `ErrorCode` = `ResourceNotFound.Bundle` and `ErrorMessage` = `The specified bundle could not be found in the specified region.` — i.e. for this element AWS names the BUNDLE as the resource that failed to resolve. Both of those strings are entirely FIXED text for this error class: the code is a constant `ResourceNotFound.Bundle`, and the message carries no variable part at all (notably it does not interpolate the submitted `BundleId`, which travels back to the client in the echoed `WorkspaceRequest.BundleId` instead). The same holds for the directory class: fixed code `ResourceNotFound.Directory` with fixed text `The specified directory could not be found in the specified region.` The requirement is therefore purely about WHICH of these two fixed pairs is selected for an element, not about rendering any value.

Emulator: for the same element the emulator answers 200 but reports `ErrorCode` = `ResourceNotFound.Directory` and `ErrorMessage` = `The specified directory could not be found in the specified region.` — the directory pair where AWS reports the bundle pair. The status, the element's position in `FailedRequests`, and the echoed `WorkspaceRequest` all match; only the selected resource is wrong. The emulator already holds both correct constants (`ERROR_CODE_BUNDLE_NOT_FOUND` / `MESSAGE_BUNDLE_NOT_FOUND` and `ERROR_CODE_DIRECTORY_NOT_FOUND` / `MESSAGE_DIRECTORY_NOT_FOUND`), so this is not a missing-vocabulary gap: the bundle pair is simply never reached for this element. Its per-element judgement resolves the directory FIRST and returns immediately on a miss, before the `BundleId` is ever looked up, and its own doc comment asserts that directory-first ordering is "what AWS answers for an element where neither resolves" — the recording contradicts that assertion.

Hypothesis: AWS resolves the element's `BundleId` before (or independently of) its `DirectoryId` when choosing the per-item code, so an element whose directory and bundle both fail to resolve is reported as `ResourceNotFound.Bundle`, not `ResourceNotFound.Directory`. The alternative reading — that this element's directory does resolve against the registry `RegisterWorkspaceDirectory` wrote and the emulator's registry lookup misses it — produces the same wire symptom and is equally consistent with the recording; either way the emulator picks the directory pair where AWS picks the bundle pair.

Why: `FailedRequests[].ErrorCode` is the only machine-readable signal a client has for a batch element that was refused inside a 200 — the operation models no error for it. A client branching on that code is told the wrong resource is at fault: it will re-register or re-describe the directory and resubmit the same unusable `BundleId`, retrying forever, or it will surface "the specified directory could not be found" to an operator whose directory is fine while the real fault (an unknown bundle) goes unmentioned. Because the accompanying message is fixed text for the class, the message is wrong in exactly the same way the code is, so a client reading either field is misdirected.

Fix: the per-element judgement in the `CreateWorkspaces` state transition — the ordering/selection of which missing resource is reported for one `WorkspaceRequest` (`create_workspace` in the workspaces service state), not the `CreateWorkspaces` handler's response assembly, which already places the element correctly and echoes it correctly, and not the code/message constants, which are already the right strings.

Traces: fixture `workspaces-create-workspaces-batch-start-stop-reboot`, step `task#3` (`$.FailedRequests[1].ErrorCode`, `$.FailedRequests[1].ErrorMessage`). Code citations for the resolution order: services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs:1812-1868 (`create_workspace`: directory checked and returned on at line ~1857-1862, bundle only afterwards) and src/state.rs:203-227 (the per-item code and message constants); the handler that serializes the element is src/ops/create_workspaces.rs:178-212.

No open WorkSpaces issue covers this: the only other open wire issue for this service, `20261108T072651Z-workspaces-describeworkspacebundles-nexttoken-is-an-internal-positional-offset-not.md`, is about `DescribeWorkspaceBundles` pagination tokens and owns the other divergence in this corpus.

## Evidence
Replay of fixture `workspaces-create-workspaces-batch-start-stop-reboot`, step `task#3`, operation `CreateWorkspaces`, verdict `mismatch` (expected status 200, actual status 200 — body divergence only):

  $.FailedRequests[1].ErrorCode: value_mismatch
    expected: 'ResourceNotFound.Bundle'
    actual:   'ResourceNotFound.Directory'
  $.FailedRequests[1].ErrorMessage: value_mismatch
    expected: 'The specified bundle could not be found in the specified region.'
    actual:   'The specified directory could not be found in the specified region.'

Both expected values are the fixed text of the bundle-not-found class (no request- or state-derived substitution); both actual values are the fixed text of the directory-not-found class. Every other assertion on the step — HTTP status, the number and order of `FailedRequests`, the echoed `WorkspaceRequest`, and `PendingRequests` — passed.

Cluster: divergence_key `service=workspaces|CreateWorkspaces|status=200->200|keys=$.FailedRequests[1].ErrorCode,$.FailedRequests[1].ErrorMessage`, affected_count 1 (`workspaces-create-workspaces-batch-start-stop-reboot#task#3`). Not stub-blocked (`stub_path` empty) and not owned by an existing issue (`owned_by` empty).

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay the wire corpus `simparity-wire-aws-v1` (replay_wire_corpus()).
3. Look at fixture `workspaces-create-workspaces-batch-start-stop-reboot`, step `task#3` — the `CreateWorkspaces` call that submits a batch of `WorkspaceRequest`s in which the element at index 1 cannot be created.
4. Read `$.FailedRequests[1].ErrorCode` and `$.FailedRequests[1].ErrorMessage` in the 200 response.
5. Observe `ResourceNotFound.Directory` / 'The specified directory could not be found in the specified region.' where the recording has `ResourceNotFound.Bundle` / 'The specified bundle could not be found in the specified region.'
