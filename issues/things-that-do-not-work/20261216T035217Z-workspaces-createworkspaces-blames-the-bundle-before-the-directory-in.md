Issue-Source: trace-sweep-divergence
Issue-Trace: workspaces-create-and-migrate-workspace-to-new-bundle
Issue-Step: setup#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workspaces-create-and-migrate-workspace-to-new-bundle workspaces-create-and-rebuild-workspace workspaces-create-and-restore-workspace workspaces-create-primary-and-standby-workspace-dr workspaces-create-workspaces-batch-start-stop-reboot workspaces-operate-on-terminated-workspace-errors
Issue-Shape-Id: com.amazonaws.workspaces#WorkspacesService
Issue-Key: workspaces|CreateWorkspaces|2xx->2xx|$.FailedRequests[*].ErrorCode
Issue-Key: workspaces|CreateWorkspaces|2xx->2xx|$.FailedRequests[*].ErrorMessage
Issue-Finder-Service: com.amazonaws.workspaces#WorkspacesService
Issue-Trace-Services: com.amazonaws.workspaces#WorkspacesService
Issue-Commit: 669e23d02bb7f9e09fdef4cf6e0ae4c72e2eecab

# CreateWorkspaces blames the bundle before the directory in per-item FailedRequests ErrorCode

> _Note: this issue was identified against the code base at commit `669e23d02bb7f9e09fdef4cf6e0ae4c72e2eecab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkspaces

## Description
Cause 1 of 1: CreateWorkspaces attributes a per-item create refusal to the wrong resource when a WorkspaceRequest element names both a bundle the store cannot resolve and a directory that is not registered. (fixture workspaces-create-and-migrate-workspace-to-new-bundle, step setup#3)

AWS: CreateWorkspaces judges every element of Workspaces on its own and reports an element it cannot satisfy inside a 200 response as a FailedRequests entry (Smithy: CreateWorkspaces -> CreateWorkspacesResult.FailedRequests : FailedCreateWorkspaceRequests; FailedCreateWorkspaceRequest.ErrorCode targets com.amazonaws.workspaces#ErrorType, "The error code that is returned if the WorkSpace cannot be created", a free-form string with no enum; the operation models only InvalidParameterValuesException and ResourceLimitExceededException, so a missing resource is never a top-level error). The model does not publish the per-item code vocabulary or its precedence, so this is recorded behavior only: for an element whose DirectoryId names no directory registered with WorkSpaces, the recorded response carries ErrorCode "ResourceNotFound.Directory" and ErrorMessage "The specified directory could not be found in the specified region." — i.e. the DIRECTORY the WorkSpace would live in is resolved and reported before the BUNDLE it would be built from. Both strings are fixed text for this error class: the code and the sentence carry no values from the request or from state (the identifier that could not be found is not interpolated into the message), so the whole message is the requirement.

Emulator: the same element comes back with ErrorCode "ResourceNotFound.Bundle" and ErrorMessage "The specified bundle could not be found in the specified region." The HTTP status is 200 in both, the FailedRequests entry is present in both at the same position, and the echoed WorkspaceRequest matches; only the attributed resource differs. The handler's own doc comment asserts the opposite precedence ("an element whose BundleId names no stored bundle is reported as ERROR_CODE_BUNDLE_NOT_FOUND whatever its DirectoryId resolves to ... That is what AWS answers for an element where neither resolves"), which the recording contradicts. The same cluster reproduces across six fixtures (affected_count 6).

Why: a client branching on FailedCreateWorkspaceRequest.ErrorCode gets the wrong diagnosis and the wrong remediation. A caller told "ResourceNotFound.Bundle" goes and inspects DescribeWorkspaceBundles and re-submits with a different BundleId, when the actual fault is an unregistered directory that only RegisterWorkspaceDirectory / DescribeWorkspaceDirectories can fix; the retry fails identically forever. Any automation that keys remediation off the dotted code (or off the message sentence) takes the wrong branch, and a human reading the batch result is pointed at a healthy resource.

Hypothesis: this may equally be an unseeded-catalog fault rather than pure ordering — if the fixture's BundleId is a real Amazon-provided bundle that the emulator's seeded bundle catalog does not hold, AWS resolved the bundle and refused only on the directory. Either way the observed per-item code is wrong, and resolving the directory before the bundle (or seeding the bundle the recording uses) makes the element report what AWS reports.

Fix: the per-element validation order in the WorkSpaces state store's create_workspace transition — resolve the registered directory before the bundle so an element whose directory is not registered is reported as ResourceNotFound.Directory regardless of whether its bundle resolves, and keep the paired fixed message with it. The CreateWorkspaces handler itself only forwards the (code, message) pair the store returns and needs no change. Not covered by any open issue: the three open workspaces issues concern DescribeWorkspaceBundles NextToken, workspaces-instances GetWorkspaceInstance, and WorkSpaces CloudFormation resources.

## Evidence
Step workspaces-create-and-migrate-workspace-to-new-bundle#setup#3, operation CreateWorkspaces, verdict mismatch, expected_status 200, actual_status 200.

  $.FailedRequests[0].ErrorCode:    expected 'ResourceNotFound.Directory', got 'ResourceNotFound.Bundle'
  $.FailedRequests[0].ErrorMessage: expected 'The specified directory could not be found in the specified region.', got 'The specified bundle could not be found in the specified region.'

Fixed text vs variable parts: for this error class AWS's ErrorCode ('ResourceNotFound.Directory') and ErrorMessage ('The specified directory could not be found in the specified region.') are both entirely fixed text — no name, id, value or limit from the request or from emulator state appears in either, so nothing in them is a per-run value.

Same cluster (divergence_key service=workspaces|CreateWorkspaces|status=200->200|keys=$.FailedRequests[0].ErrorCode,$.FailedRequests[0].ErrorMessage), 6 affected steps:
  workspaces-create-and-migrate-workspace-to-new-bundle#setup#3
  workspaces-create-and-rebuild-workspace#task#3
  workspaces-create-and-restore-workspace#setup#3
  workspaces-create-primary-and-standby-workspace-dr#setup#3
  workspaces-create-workspaces-batch-start-stop-reboot#task#3
  workspaces-operate-on-terminated-workspace-errors#setup#3

Emulator source backing the diagnosis: services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs lines 1849-1874 resolve self.bundle_ids before self.directories and return ERROR_CODE_BUNDLE_NOT_FOUND (line 1858) ahead of ERROR_CODE_DIRECTORY_NOT_FOUND (line 1871); the codes and messages are defined at lines 203-226. The handler that forwards the pair is services/service-com-amazonaws-workspaces-workspacesservice/src/ops/create_workspaces.rs lines 178-212.

Model evidence: smithy_query(operation="CreateWorkspaces") -> output FailedRequests : FailedCreateWorkspaceRequests, errors [InvalidParameterValuesException (400), ResourceLimitExceededException (400)]; smithy_query(shape="FailedCreateWorkspaceRequest") -> ErrorCode : ErrorType, ErrorMessage : Description, with no enumerated value list (hence "recorded behavior only" for the code vocabulary and its precedence).

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay fixture workspaces-create-and-migrate-workspace-to-new-bundle and stop at step setup#3 (the CreateWorkspaces call whose WorkspaceRequest names a DirectoryId that has not been registered with RegisterWorkspaceDirectory).
3. Read the 200 response body's FailedRequests[0].
4. Observe ErrorCode 'ResourceNotFound.Bundle' and ErrorMessage 'The specified bundle could not be found in the specified region.' where the recording carries 'ResourceNotFound.Directory' and 'The specified directory could not be found in the specified region.'
5. The same mismatch reproduces at workspaces-create-and-rebuild-workspace#task#3, workspaces-create-and-restore-workspace#setup#3, workspaces-create-primary-and-standby-workspace-dr#setup#3, workspaces-create-workspaces-batch-start-stop-reboot#task#3 and workspaces-operate-on-terminated-workspace-errors#setup#3.
