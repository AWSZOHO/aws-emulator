Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.amazon-managed-retention-storage-with-configuration-rejected bedrock.archived-project-refuses-program-enrollment-write bedrock.archived-project-refuses-retention-storage-writes bedrock.archived-project-rejects-update bedrock.archived-project-retention-storage-writes-rejected bedrock.archived-project-untag-resource-rejected bedrock.create-project-over-tag-limit-rejected bedrock.customer-managed-retention-storage-without-configuration-rejected bedrock.default-project-retention-storage-rejected bedrock.get-foundation-model-project-arn-scope-matches-id-scope bedrock.get-foundation-model-with-archived-project-rejected bedrock.get-project-resolves-id-and-arn-alike bedrock.list-inference-profiles-archived-project-rejected bedrock.list-projects-page-size-bound-rejected bedrock.list-projects-status-filter-follows-archive bedrock.list-projects-summary-agrees-with-get-project bedrock.list-trusted-access-programs-unknown-project-rejected bedrock.project-program-enrollment-round-trip bedrock.project-rename-and-archive-reflected-in-get-and-list bedrock.retention-storage-destination-mismatch-outranks-archived-project bedrock.trusted-access-program-list-item-matches-get-for-project bedrock.untag-resource-removes-only-named-project-tag-keys bedrock.update-project-name-with-data-retention-rejected
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|CreateProject|NotImplemented
Issue-Key: bedrock.create-project-over-tag-limit-rejected|run#6|AssertionError|assert got == ("TooManyTagsException", _CREATE_MESSAGE, 400), (
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# Implement bedrock CreateProject: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
`CreateProject` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/create_project.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

23 recorded unit(s) fail on their `CreateProject` call, so each one unblocks only when `CreateProject` works: `bedrock.amazon-managed-retention-storage-with-configuration-rejected`, `bedrock.archived-project-refuses-program-enrollment-write`, `bedrock.archived-project-refuses-retention-storage-writes`, `bedrock.archived-project-rejects-update`, `bedrock.archived-project-retention-storage-writes-rejected`, `bedrock.archived-project-untag-resource-rejected`, `bedrock.create-project-over-tag-limit-rejected`, `bedrock.customer-managed-retention-storage-without-configuration-rejected`, `bedrock.default-project-retention-storage-rejected`, `bedrock.get-foundation-model-project-arn-scope-matches-id-scope`, `bedrock.get-foundation-model-with-archived-project-rejected`, `bedrock.get-project-resolves-id-and-arn-alike`, `bedrock.list-inference-profiles-archived-project-rejected`, `bedrock.list-projects-page-size-bound-rejected`, `bedrock.list-projects-status-filter-follows-archive`, `bedrock.list-projects-summary-agrees-with-get-project`, `bedrock.list-trusted-access-programs-unknown-project-rejected`, `bedrock.project-program-enrollment-round-trip`, `bedrock.project-rename-and-archive-reflected-in-get-and-list`, `bedrock.retention-storage-destination-mismatch-outranks-archived-project` (+3 more).

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/create_project.rs`. Replaying the corpus, the emulator refused the `CreateProject` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateProject operation: operation CreateProject is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the bedrock emulator
Call CreateProject and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
