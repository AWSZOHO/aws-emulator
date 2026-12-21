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
Issue-Commit: 95131890a0c14e637471b0b2584202ff32e8689a

# CreateWorkspaces reports ResourceNotFound.Directory for a per-item failure AWS reports as ResourceNotFound.Bundle

> _Note: this issue was identified against the code base at commit `95131890a0c14e637471b0b2584202ff32e8689a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkspaces

## Description
Cause 1 of 1: CreateWorkspaces mis-attributes a per-element batch failure to the DirectoryId when AWS attributes it to the BundleId, so the FailedRequests entry carries the wrong ErrorCode/ErrorMessage pair.

AWS: CreateWorkspaces answers 200 and judges each WorkspaceRequest in the batch on its own, reporting a refused element in FailedRequests at the position it was submitted in (Smithy: CreateWorkspaces -> CreateWorkspacesResult$FailedRequests, list of FailedCreateWorkspaceRequest with members WorkspaceRequest, ErrorCode (ErrorType) and ErrorMessage (Description); the operation models only InvalidParameterValuesException and ResourceLimitExceededException, neither of which applies to a missing resource). The model documents WorkspaceRequest$BundleId as "The identifier of the bundle for the WorkSpace. You can use DescribeWorkspaceBundles to list the available bundles" and WorkspaceRequest$DirectoryId as "The identifier of the Directory Service directory for the WorkSpace", but publishes no per-item ErrorType value list and no wording for ErrorMessage, so the value set here is recorded behavior only. The recorded response reports, for the element at FailedRequests[1], ErrorCode "ResourceNotFound.Bundle" with ErrorMessage "The specified bundle could not be found in the specified region." — that whole sentence is fixed text for this error class (it interpolates nothing from the request: neither the BundleId nor the region appears in it), and the identifier the element was refused for is carried only by the echoed WorkspaceRequest beside it. The sibling code/message pair for an unresolvable directory is the equally fixed "ResourceNotFound.Directory" / "The specified directory could not be found in the specified region.".

Emulator: for that same element it answers 200 with ErrorCode "ResourceNotFound.Directory" and ErrorMessage "The specified directory could not be found in the specified region." — the directory-not-found pair where AWS answers the bundle-not-found pair. The element's position, the echoed WorkspaceRequest and the HTTP status all agree; only the attributed resource differs. The handler decides this deliberately: crate::state::WorkspacesState::create_workspace resolves DirectoryId against the registered-directory map FIRST and returns ERROR_CODE_DIRECTORY_NOT_FOUND / MESSAGE_DIRECTORY_NOT_FOUND "whatever its other members resolve to", reaching the BundleId check only for an element whose directory resolved. The recording contradicts the comment that asserts this is what AWS answers when neither resolves.

Why: a client reads FailedRequests[i].ErrorCode to decide what to repair before retrying the batch — re-register or correct the directory versus pick a different bundle from DescribeWorkspaceBundles. Against the emulator it is told the container is missing when the bundle is what AWS refused, so a retry loop repairs the wrong field, resubmits the identical element and fails forever; any test asserting on ResourceNotFound.Bundle for a bad bundle id passes on AWS and fails here, and the inverse mistake hides genuine bundle-catalog gaps behind a directory error.

Hypothesis: the per-element resolution precedence is inverted — AWS resolves the BundleId the WorkSpace would be built from before the directory it would live in, so an element where neither resolves is reported against the BUNDLE. The alternative reading, that this element's DirectoryId was registered and the emulator's directory registry failed to resolve it, points at the same two call sites.

Fix: the per-item refusal path of the operation's state transition — the check order in create_workspace in the service's state module (the DirectoryId lookup against the registered-directory map and the BundleId lookup against the bundle store), not the handler's serializer: the codes and messages themselves are already the right spellings, only which one is selected is wrong. See Traces for the exact lines.

Traces: workspaces-create-workspaces-batch-start-stop-reboot#task#3 ($.FailedRequests[1].ErrorCode, $.FailedRequests[1].ErrorMessage). Code: services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs lines 1812-1875 (create_workspace: directory check at 1857-1862, bundle check at 1870-1875; constants at 203-205 and 222-227) and services/service-com-amazonaws-workspaces-workspacesservice/src/ops/create_workspaces.rs lines 178-212.

## Evidence
Replay step workspaces-create-workspaces-batch-start-stop-reboot#task#3, operation CreateWorkspaces, verdict mismatch, expected status 200 / actual status 200.

Expected (recorded AWS):
  $.FailedRequests[1].ErrorCode    = "ResourceNotFound.Bundle"
  $.FailedRequests[1].ErrorMessage = "The specified bundle could not be found in the specified region."

Actual (emulator):
  $.FailedRequests[1].ErrorCode    = "ResourceNotFound.Directory"
  $.FailedRequests[1].ErrorMessage = "The specified directory could not be found in the specified region."

Both messages are fixed text for their error class: no part is interpolated from the request or from state, so the divergence is entirely in which error class the element was assigned. Every other member of that FailedRequests entry, the entry's position in the list, the sibling entries and the 200 status all matched.

Source of the behavior: services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs:1857-1862 returns ERROR_CODE_DIRECTORY_NOT_FOUND before the BundleId is ever looked up at :1870-1875, and the doc comment at :1822-1828 states that precedence as intended AWS behavior.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture workspaces-create-workspaces-batch-start-stop-reboot.
2. Let the fixture run through its directory/bundle setup steps, then observe step task#3, a CreateWorkspaces batch containing an element that names both a directory the store does not hold and a bundle the store does not hold.
3. Read $.FailedRequests[1] of the 200 response: the emulator reports ErrorCode "ResourceNotFound.Directory" / ErrorMessage "The specified directory could not be found in the specified region." where the recording reports "ResourceNotFound.Bundle" / "The specified bundle could not be found in the specified region.".
4. Equivalently, without the fixture: submit a CreateWorkspaces batch whose element carries an unregistered DirectoryId together with an unknown BundleId; the emulator always attributes the refusal to the directory, never to the bundle.
