Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__mq.deploy-amazonmq-broker-storage-type-outside-enum-rejected
Issue-Key: cloudformation__mq.deploy-amazonmq-broker-storage-type-outside-enum-rejected|run#4|AssertionError|assert got == _EXPECTED, f"refusals by StorageType {got!r}"
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.mq#mq
Issue-Commit: 434091a74bc857bdc626e9dc020a3b9b34074749

# cloudformation__mq: an out-of-enum AWS::AmazonMQ::Broker StorageType is passed to the Mq resource handler instead of failing CloudFormation's property validation, so no VALIDATION_ERROR operation event is emitted

> _Note: this issue was identified against the code base at commit `434091a74bc857bdc626e9dc020a3b9b34074749`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
ONE root cause: CloudFormation does not validate a resource property value against the resource type's schema before invoking the resource handler, so an AWS::AmazonMQ::Broker whose StorageType is outside the allowed enum is reported as a handler refusal rather than as a property-validation failure.

Cause 1 of 1: a StorageType outside the AWS::AmazonMQ::Broker schema enum produces no VALIDATION_ERROR operation event and instead a resource-handler CREATE_FAILED reason.
AWS: the Amazon MQ model constrains the broker's storage type to the enum BrokerStorageType with values EBS and EFS (services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json), and the CloudFormation resource type schema carries the same enum. Recorded behavior: a stack whose Broker names StorageType 'NFS' ends CREATE_FAILED and CloudFormation reports the refusal as early property validation — DescribeEvents lists an OperationEvent with EventType 'VALIDATION_ERROR', ValidationName 'PROPERTY_VALIDATION', ValidationStatus 'FAILED' and ValidationPath '/Resources/Broker/Properties/StorageType' (the path is the template location of the offending property) — and there is NO resource-handler CREATE_FAILED reason for Broker, because the Mq API is never called. The control case in the same check confirms the contrast: with StorageType 'EFS' (an enum member) the template does reach the handler and the Broker's CREATE_FAILED reason is the handler diagnostic 'Resource handler returned message: "Specify at least one user. (Service: Mq, Status Code: 400, Request ID: <id>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)' — that case matched.
Emulator: for StorageType 'NFS' the stack also ends CREATE_FAILED, but DescribeEvents lists no VALIDATION_ERROR operation event at all, and the Broker's CREATE_FAILED reason is a handler diagnostic wrapping the Mq message 'Broker storage type [NFS] is invalid. Valid values are: [EBS, EFS]' with HandlerErrorCode 'InvalidRequest' — i.e. the out-of-enum value was handed to the Mq handler, which refused it, instead of CloudFormation refusing it from the schema.
Why: a client that reads DescribeEvents to tell a template defect (fix the template) from a service refusal (fix the request or the account) sees the wrong classification and gets no ValidationPath pointing at the offending property, so template linters, CI gates and console surfaces built on PROPERTY_VALIDATION events report nothing. The handler is also invoked for a request AWS never sends it.
Fix: the CreateStack/stack-operation property-validation stage — validate every resource property against its resource type schema (enums first) before provisioning, emitting a VALIDATION_ERROR operation event with ValidationName PROPERTY_VALIDATION, ValidationStatus FAILED and the JSON pointer of the property, and do not call the resource handler for that resource.
Traces: cloudformation__mq.deploy-amazonmq-broker-storage-type-outside-enum-rejected. Related but distinct open issues, which do NOT cover this one: 20261211T013219Z-cloudformation-mq-an-amazon-mq-resource-refused-by.md (the SDK diagnostic/HandlerErrorCode of refused MQ resources) and 20261216T150251Z-cloudformation-mq-a-valid-aws-amazonmq-broker-stack.md (a valid broker stack rolled back) — those own the other two failing cloudformation__mq checks in this run.

## Evidence
Behavioral suite: service cloudformation__mq 1/4 (25%), 3 failed (two of them owned by existing issues).

[mismatch] cloudformation__mq.deploy-amazonmq-broker-storage-type-outside-enum-rejected:
  AssertionError: refusals by StorageType {'NFS': ('CREATE_FAILED', set(), (('Broker storage type [NFS] is invalid. Valid values are: [EBS, EFS]', 'InvalidRequest'),)), 'EFS': ('CREATE_FAILED', set(), (('Specify at least one user.', 'InvalidRequest'),))}
  Expected: {'NFS': ('CREATE_FAILED', {('Broker', 'PROPERTY_VALIDATION', 'FAILED', '/Resources/Broker/Properties/StorageType')}, ()), 'EFS': ('CREATE_FAILED', set(), (('Specify at least one user.', 'InvalidRequest'),))}
  i.e. for NFS the expected (LogicalResourceId, ValidationName, ValidationStatus, ValidationPath) row from DescribeEvents' VALIDATION_ERROR OperationEvents is absent (empty set), and a handler CREATE_FAILED reason is present where AWS has none. The EFS control case matched exactly.
  The handler reason the emulator does emit matches the recorded handler format 'Resource handler returned message: "<message> (Service: Mq, Status Code: 400, Request ID: <id>)" (RequestToken: <uuid>, HandlerErrorCode: <code>)'; only the request id/token vary per run and are not requirements.

Smithy (services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json): BrokerStorageType is an enum with values EBS, EFS (doc: 'EFS is not supported for RabbitMQ engine type'); CreateBroker.StorageType targets BrokerStorageType.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from that checkout, and replay the behavioral suite (simparity-behavioral-aws-v1).
2. CreateStack with OnFailure=DO_NOTHING and a template holding one resource: {"Broker": {"Type": "AWS::AmazonMQ::Broker", "Properties": {"BrokerName": "<name>", "EngineType": "ACTIVEMQ", "DeploymentMode": "SINGLE_INSTANCE", "HostInstanceType": "mq.t3.micro", "StorageType": "NFS", "PubliclyAccessible": false}}}.
3. Poll DescribeStacks until terminal (CREATE_FAILED), then page DescribeEvents(StackName=<StackId>) for OperationEvents with EventType 'VALIDATION_ERROR'. Expect one with LogicalResourceId 'Broker', ValidationName 'PROPERTY_VALIDATION', ValidationStatus 'FAILED', ValidationPath '/Resources/Broker/Properties/StorageType'; the emulator lists none.
4. Page DescribeStackEvents(StackName=<StackId>) for Broker CREATE_FAILED rows. Expect none for the NFS stack; the emulator emits one whose ResourceStatusReason wraps the Mq message 'Broker storage type [NFS] is invalid. Valid values are: [EBS, EFS]'.
5. Repeat with StorageType 'EFS' as the control: the stack must still end CREATE_FAILED with no VALIDATION_ERROR event and the handler reason 'Specify at least one user.' / HandlerErrorCode InvalidRequest (this already matches).
6. Re-replay cloudformation__mq.deploy-amazonmq-broker-storage-type-outside-enum-rejected after the fix.
