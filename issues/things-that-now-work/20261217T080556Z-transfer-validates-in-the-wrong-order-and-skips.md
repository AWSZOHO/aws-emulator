Issue-Source: trace-sweep-divergence
Issue-Trace: import-host-key-length-bound
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: import-host-key-length-bound transfer-create-server-certificate-and-host-key-length-bounds transfer-describe-execution-id-length-ceilings transfer-create-workflow-description-pattern-edge
Issue-Shape-Id: com.amazonaws.transfer#TransferService
Issue-Key: transfer|ImportHostKey|4xx->4xx|$.Message
Issue-Key: transfer|ImportHostKey|4xx->4xx|$.Resource
Issue-Key: transfer|ImportHostKey|4xx->4xx|$.ResourceType
Issue-Key: transfer|ImportHostKey|4xx->4xx|$.__type
Issue-Key: transfer|CreateServer|4xx->4xx|$.Message
Issue-Key: transfer|DescribeExecution|4xx->4xx|$.Message
Issue-Key: transfer|DescribeExecution|4xx->4xx|$.Resource
Issue-Key: transfer|DescribeExecution|4xx->4xx|$.ResourceType
Issue-Key: transfer|CreateWorkflow|4xx->2xx|$.__type
Issue-Key: transfer|CreateWorkflow|4xx->2xx|$.message
Issue-Key: transfer|CreateWorkflow|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.transfer#TransferService
Issue-Trace-Services: com.amazonaws.transfer#TransferService
Issue-Commit: e2340b522d52ec248df99f027c0cb52c793289aa

# Transfer validates in the wrong order and skips the CreateWorkflow description pattern

> _Note: this issue was identified against the code base at commit `e2340b522d52ec248df99f027c0cb52c793289aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportHostKey

## Description
Four handlers decide WHICH check fails first, and all four decide it differently from AWS: three run their checks in the wrong precedence, so a request that is invalid for several reasons is reported against the wrong one, and the fourth omits a modelled @pattern check entirely. The status is right in three of the four; what diverges is the error identity a client branches on. 4 causes.

Cause 1 of 4: ImportHostKey reports a host-key format error for a request whose ServerId does not exist.
  AWS: resolves ServerId before inspecting HostKeyBody, so an unknown server is HTTP 400 with __type 'ResourceNotFoundException', Message 'Unknown server', Resource = the request's ServerId and ResourceType 'Server'. Smithy: ImportHostKey binds ResourceNotFoundException (client, httpError 404) and InvalidRequestException (client, httpError 400); ServerId @pattern ^s-([0-9a-f]{17})$, HostKeyBody @length min 0 max 4096.
  Emulator: HTTP 400 with __type 'InvalidRequestException' and Message 'Invalid host key format', and no Resource / ResourceType members.
  Why: a client that creates the server then imports a key distinguishes 'server not ready yet' (retry or create) from 'my key is malformed' (do not retry, fix the input). The emulator reports the non-retryable class for the retryable condition and omits Resource/ResourceType, so the client cannot even name the missing server.
  Fix: the ImportHostKey handler's validation ordering — resolve the server before validating the key material — and the ResourceNotFoundException it populates.
  Traces: import-host-key-length-bound#task#3.

Cause 2 of 4: CreateServer reports a missing-EndpointDetails error for a request whose HostKey is malformed.
  AWS: validates the supplied HostKey before the VPC endpoint configuration, so this request is HTTP 400 with Message 'Invalid host key format'. Smithy: CreateServer.HostKey @length min 0 max 4096, EndpointDetails -> EndpointDetails; the operation binds InvalidRequestException (client, 400).
  Emulator: HTTP 400 with Message 'EndpointDetails required for VPC' — the later check's message.
  Why: the client is told to supply endpoint configuration it already has an opinion about; it adds EndpointDetails, retries, and then hits the host-key error it should have been told about first. Every multi-fault CreateServer takes an extra round trip and the first message misdirects the fix.
  Fix: the CreateServer handler's validation ordering — host-key material before endpoint-configuration consistency.
  Traces: transfer-create-server-certificate-and-host-key-length-bounds#task#4.

Cause 3 of 4: DescribeExecution reports the execution as unknown when it is the workflow that is unknown.
  AWS: resolves WorkflowId before ExecutionId, so an unknown workflow is HTTP 400 with Message 'Unknown workflow', Resource = the request's WorkflowId and ResourceType 'Workflow'. Smithy: DescribeExecution.WorkflowId @required @pattern ^w-([a-z0-9]{17})$, ExecutionId @required @pattern ^[0-9a-fA-F]{8}\\-[0-9a-fA-F]{4}\\-[0-9a-fA-F]{4}\\-[0-9a-fA-F]{4}\\-[0-9a-fA-F]{12}$; binds ResourceNotFoundException and InvalidRequestException.
  Emulator: HTTP 400 with Message 'Unknown execution', Resource = the request's ExecutionId and ResourceType 'Execution'.
  Why: the Resource/ResourceType pair is how a client decides what to re-create or re-poll. Told the execution is missing, it keeps polling a workflow that does not exist instead of failing fast on the workflow.
  Fix: the DescribeExecution handler's lookup ordering, and the Resource/ResourceType it reports.
  Traces: transfer-describe-execution-id-length-ceilings#task#1.

Cause 4 of 4: CreateWorkflow does not enforce the Description @pattern.
  AWS: Description -> WorkflowDescription, @length min 0 max 256, @pattern ^[\\w- ]*$. A description containing a character outside that class is HTTP 400 with __type 'ValidationException' and message "1 validation error detected: Value at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w- ]*" — fixed text '1 validation error detected: Value at ' / "' failed to satisfy constraint: Member must satisfy regular expression pattern: ", with the member name 'description' and the pattern as the variable parts.
  Emulator: HTTP 200 — the workflow is created and no error is returned.
  Why: a rejection becomes a success, and the emulator's state now holds a workflow whose Description AWS could not store; a client that round-trips the workflow definition to the real service fails there instead of here, which is the opposite of what an emulator is for.
  Fix: CreateWorkflow input validation — the Description @pattern check is absent and must run before the workflow is created.
  Traces: transfer-create-workflow-description-pattern-edge#task#1.

Note: the open issue 20261022T202037Z-transfer-input-validation-authorization-and-reference-data-diverge.md covers other Transfer input-validation gaps (connector Url, LOGICAL home directory) and does not carry these four replay keys.

## Evidence
Cause 1: status 400 both sides; $.__type expected 'ResourceNotFoundException', got 'InvalidRequestException'; $.Message expected 'Unknown server', got 'Invalid host key format'; $.Resource expected the request's ServerId, got None; $.ResourceType expected 'Server', got None. Cause 2: status 400 both sides; $.Message expected 'Invalid host key format', got 'EndpointDetails required for VPC'. Cause 3: status 400 both sides; $.Message expected 'Unknown workflow', got 'Unknown execution'; $.Resource expected the request's WorkflowId, got the request's ExecutionId; $.ResourceType expected 'Workflow', got 'Execution'. Cause 4: status expected 400, got 200; $.__type expected 'ValidationException', got None; $.message expected "1 validation error detected: Value at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w- ]*", got None.

## Steps to Reproduce
Replay fixtures import-host-key-length-bound (task#3), transfer-create-server-certificate-and-host-key-length-bounds (task#4), transfer-describe-execution-id-length-ceilings (task#1) and transfer-create-workflow-description-pattern-edge (task#1). The first three send a request that violates two conditions at once and compare which error the response names ($.__type, $.Message, $.Resource, $.ResourceType); the fourth sends a CreateWorkflow Description outside ^[\\w- ]*$ and checks that it is rejected at all.
