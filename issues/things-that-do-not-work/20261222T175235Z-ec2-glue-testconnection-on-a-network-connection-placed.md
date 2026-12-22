Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__glue.test-connection-on-a-network-connection-rejected-as-not-unified
Issue-Key: ec2__glue.test-connection-on-a-network-connection-rejected-as-not-unified|run#31|AssertionError|assert (code, msg) == (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.glue#AWSGlue
Issue-Commit: a049adc128659dd8c9cd86eaca34f7ab30e802a3

# ec2__glue: TestConnection on a NETWORK connection placed in an EC2 subnet is refused InvalidInputException with the connection type echoed, not ValidationException 'This operation is only supported for the Unified Connections'

> _Note: this issue was identified against the code base at commit `a049adc128659dd8c9cd86eaca34f7ab30e802a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestConnection

## Description
Cause 1 of 1 — TestConnection against a stored Glue connection of a legacy (non-unified) type, here a NETWORK connection whose PhysicalConnectionRequirements place it in a real EC2 subnet/security group, is refused with the wrong error code and an emulator-authored message.

AWS: Smithy (com.amazonaws.glue#AWSGlue) models TestConnection with ConnectionName (NameString, @length 1..255), CatalogId and TestConnectionInput, and binds AccessDeniedException, ConflictException, EntityNotFoundException, FederationSourceException, GlueEncryptionException, InternalServiceException, InvalidInputException, OperationTimeoutException and ResourceNumberLimitExceededException; it says nothing about which connection types may be tested, so the refusal itself is recorded behavior only. Once the named connection is found, a connection that is not a Unified Connection is refused HTTP 400 with error code `ValidationException` and the message, fixed text in full and with no variable part, `This operation is only supported for the Unified Connections`. The lookup step preceding it is correct in the emulator: TestConnection on a never-created name is refused EntityNotFoundException with the template `Connection with name <ConnectionName> in account <accountId> is not found` (fixed text, with the requested name and the caller's account id substituted), proving the refusal keys on existence rather than on the name's shape.

Emulator: answers error code `InvalidInputException` with message `TestConnection is not supported for the ConnectionType: NETWORK` — an emulator-authored template `TestConnection is not supported for the ConnectionType: <ConnectionType>` that interpolates the stored connection's type, a value AWS's message does not contain.

Why: a client that catches ValidationException to mean "this connection predates Unified Connections — skip validation and carry on" instead receives InvalidInputException, the code reserved for a malformed request, and so reports its own request as bad and aborts the deployment. Code and message are both part of the contract; the check also requires the refused test to leave the connection untouched (no Status, StatusReason or LastConnectionValidationTime recorded, PhysicalConnectionRequirements and LastUpdatedTime unchanged), which cannot be reached while the refusal itself diverges.

Fix: the TestConnection handler's unified-connection gate in the Glue service crate — the refusal code mapping and its message — on the path that resolves a connection by ConnectionName.

Note: the suite lists this check under the ec2__glue heading, so it is filed as its own work item, but it shares a root cause with Cause 1 of the glue issue filed in the same sweep ("glue: 4 causes — TestConnection refuses non-unified connections with the wrong code/message ...", grounded in glue.test-connection-unknown-name-rejected). Fixing that gate once should close both; this check adds the NETWORK connection type and the cross-service EC2 placement as a second witness.

Traces: ec2__glue.test-connection-on-a-network-connection-rejected-as-not-unified.

## Evidence
ec2__glue.test-connection-on-a-network-connection-rejected-as-not-unified: a VPC, subnet and security group are created in EC2 and a Glue connection is created with ConnectionType 'NETWORK' and PhysicalConnectionRequirements {SubnetId, SecurityGroupIdList, AvailabilityZone}; it reads back with ConnectionSchemaVersion 1 and the placement intact, and TestConnection on a name nobody created is correctly refused ('EntityNotFoundException', 'Connection with name <missing> in account <account> is not found'). TestConnection(ConnectionName=<the NETWORK connection>) then answered ('InvalidInputException', 'TestConnection is not supported for the ConnectionType: NETWORK'); expected ('ValidationException', 'This operation is only supported for the Unified Connections'). 'NETWORK' here is the stored connection's type being echoed — AWS's message contains no such value.

## Steps to Reproduce
Boot the emulator and replay ec2__glue.test-connection-on-a-network-connection-rejected-as-not-unified. Minimal repro: ec2.create_vpc / create_subnet / create_security_group, then glue.create_connection(ConnectionInput={'Name': n, 'ConnectionType': 'NETWORK', 'ConnectionProperties': {}, 'PhysicalConnectionRequirements': {'SubnetId': s, 'SecurityGroupIdList': [g], 'AvailabilityZone': az}}), then glue.test_connection(ConnectionName=n) and read Error.Code and Error.Message. Afterwards glue.get_connection(Name=n) must show no Status/StatusReason/LastConnectionValidationTime and an unchanged LastUpdatedTime.
