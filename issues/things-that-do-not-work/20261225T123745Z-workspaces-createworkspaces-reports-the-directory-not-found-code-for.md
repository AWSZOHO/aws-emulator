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
Issue-Commit: 0b5b947557cc007f510d2cb842e71dfd34605320

# CreateWorkspaces reports the directory not-found code for a batch element whose bundle is unresolvable

> _Note: this issue was identified against the code base at commit `0b5b947557cc007f510d2cb842e71dfd34605320`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkspaces

## Description
Cause 1 of 1: CreateWorkspaces picks the WRONG per-item ErrorCode/ErrorMessage for a batch element that cannot be satisfied, reporting the DIRECTORY not-found condition where AWS reports the BUNDLE not-found condition.

AWS: CreateWorkspaces is a batch operation that answers 200 and reports each element it cannot satisfy, in the position it was submitted in, as a FailedRequests entry (Smithy: CreateWorkspaces -> CreateWorkspacesResult$FailedRequests : FailedCreateWorkspaceRequests of FailedCreateWorkspaceRequest{WorkspaceRequest, ErrorCode : ErrorType, ErrorMessage : Description}; the operation models only InvalidParameterValuesException and ResourceLimitExceededException, neither of which covers an unresolvable per-item resource). ErrorType is a free-form string, so the code vocabulary is recorded behavior only: the recording for this step shows, for the element at FailedRequests[1], ErrorCode 'ResourceNotFound.Bundle' with ErrorMessage 'The specified bundle could not be found in the specified region.' The whole sentence is FIXED text for this error class — it carries no value taken from the request or from state (no bundle id, no region is interpolated), so it must be reproduced verbatim, and the only request-derived content of the entry is the echoed WorkspaceRequest. The sibling condition's recorded wording, 'The specified directory could not be found in the specified region.' with code 'ResourceNotFound.Directory', is likewise fixed text and differs only in the resource noun — which is exactly the part that must track the member (BundleId vs DirectoryId) that failed to resolve.

Emulator: for that same element the emulator answers 200 with a FailedRequests entry in the right position but with ErrorCode 'ResourceNotFound.Directory' and ErrorMessage 'The specified directory could not be found in the specified region.' — the directory condition, not the bundle condition. Replay reports exactly $.FailedRequests[1].ErrorCode: expected 'ResourceNotFound.Bundle', got 'ResourceNotFound.Directory', and $.FailedRequests[1].ErrorMessage: expected 'The specified bundle could not be found in the specified region.', got 'The specified directory could not be found in the specified region.' Every other member of the response, including the echoed WorkspaceRequest and the status, matches. Hypothesis: the element's per-item verdict is decided by an UNCONDITIONAL directory-before-bundle precedence — the handler returns the directory code as soon as DirectoryId does not resolve, 'whatever its other members resolve to', and only judges BundleId for an element whose directory resolved — whereas the recording shows AWS attributing this element to the bundle. Either the precedence between the two missing-resource conditions is inverted relative to AWS, or the directory the element names does resolve at AWS and the emulator's directory registry does not hold it at this point in the fixture; the recorded response is what settles which code the element is owed.

Why: the per-item ErrorCode is the only thing a client can branch on for a batch element (the operation returns 200 and models no error for this condition). A client that retries an element after fixing the resource the code names will re-register or re-point the DIRECTORY and resubmit an element whose BundleId is still unresolvable, so the retry fails identically and forever; tooling that counts bundle-catalog misses against directory-registration misses attributes the failure to the wrong resource entirely.

Fix: the per-element refusal logic in the CreateWorkspaces state transition — the ordering and selection of the directory vs bundle not-found code, and the message paired with it — not the serializer: the entry's position, echo and status are already right.

Traces: workspaces-create-workspaces-batch-start-stop-reboot#task#3 (CreateWorkspaces, 200 vs 200, $.FailedRequests[1].ErrorCode / $.FailedRequests[1].ErrorMessage).

## Evidence
Fixture workspaces-create-workspaces-batch-start-stop-reboot, step task#3, operation CreateWorkspaces, verdict mismatch, expected_status 200, actual_status 200.

Expected (recorded AWS):
  $.FailedRequests[1].ErrorCode    = "ResourceNotFound.Bundle"
  $.FailedRequests[1].ErrorMessage = "The specified bundle could not be found in the specified region."

Actual (emulator):
  $.FailedRequests[1].ErrorCode    = "ResourceNotFound.Directory"
  $.FailedRequests[1].ErrorMessage = "The specified directory could not be found in the specified region."

No other member of the response diverges; divergence_key = service=workspaces|CreateWorkspaces|status=200->200|keys=$.FailedRequests[1].ErrorCode,$.FailedRequests[1].ErrorMessage (affected_count 1).

Code under suspicion: services/service-com-amazonaws-workspaces-workspacesservice/src/state.rs lines 1857-1875, where create_workspace returns ERROR_CODE_DIRECTORY_NOT_FOUND / MESSAGE_DIRECTORY_NOT_FOUND before it ever consults self.bundle_ids, and services/service-com-amazonaws-workspaces-workspacesservice/src/ops/create_workspaces.rs lines 178-212, which copies that (code, message) pair straight into the FailedRequests entry.

Model references: Smithy CreateWorkspaces (input Workspaces : WorkspaceRequestList, len 1..25, required; output FailedRequests/PendingRequests; errors InvalidParameterValuesException 400, ResourceLimitExceededException 400); FailedCreateWorkspaceRequest{WorkspaceRequest, ErrorCode : ErrorType, ErrorMessage : Description}; WorkspaceRequest{DirectoryId required pattern ^((d-[0-9a-f]{8,63}$)|(wsd-[0-9a-z]{8,63}$))$, BundleId required pattern ^wsb-[0-9a-z]{8,63}$}. The ErrorCode value set is prose-only in the model, so the codes and messages above are recorded behavior only.

Not covered by any open issue: the only other open workspaces wire issue, 20261108T072651Z-workspaces-describeworkspacebundles-nexttoken-is-an-internal-positional-offset-not.md, is about DescribeWorkspaceBundles pagination tokens and owns the corpus's other divergence, not this per-item error code.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture workspaces-create-workspaces-batch-start-stop-reboot and stop at step task#3 (CreateWorkspaces), i.e. after the fixture's earlier steps have registered the directory/bundle state the batch is judged against.
3. Submit that step's CreateWorkspaces batch: it contains an element whose named resource cannot be resolved and which AWS attributes to the BUNDLE.
4. Read the 200 response's FailedRequests[1].ErrorCode and .ErrorMessage.
   Expected: "ResourceNotFound.Bundle" / "The specified bundle could not be found in the specified region."
   Actual:   "ResourceNotFound.Directory" / "The specified directory could not be found in the specified region."
5. Confirm the fix by re-replaying workspaces-create-workspaces-batch-start-stop-reboot#task#3 and checking that FailedRequests[1] carries the bundle code and the bundle sentence while FailedRequests[0], PendingRequests and the 200 status stay unchanged.
