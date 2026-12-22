Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-network-interface-permission-grant-and-revoke
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-network-interface-permission-grant-and-revoke ec2-network-interface-permission-lifecycle ec2-dry-run-delete-validation-across-network-resources
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateNetworkInterfacePermission|2xx->4xx|$.CreateNetworkInterfacePermissionResponse
Issue-Key: ec2|CreateNetworkInterfacePermission|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 8771d35588552b2c1c703eca19741b5ee651f961

# CreateNetworkInterfacePermission always refuses a valid grant with HTTP 400

> _Note: this issue was identified against the code base at commit `8771d35588552b2c1c703eca19741b5ee651f961`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkInterfacePermission

## Description
CreateNetworkInterfacePermission has no success path at all: every well-formed grant is refused, so a cross-account interface permission can never be created, described or revoked. 2 causes, both in this operation.

Cause 1 of 2: a well-formed grant over an interface the account owns is refused instead of granted (fixture ec2-network-interface-permission-grant-and-revoke, step task#4; same cluster also covers ec2-network-interface-permission-lifecycle#task#5).
AWS: Smithy: CreateNetworkInterfacePermission input NetworkInterfaceId (@required) + Permission (InterfacePermissionType, one of EIP-ASSOCIATE | INSTANCE-ATTACH) + AwsAccountId; output CreateNetworkInterfacePermissionResult$InterfacePermission (xmlName interfacePermission) of shape NetworkInterfacePermission; the operation models NO errors. Doc: "Grants an Amazon Web Services-authorized account permission to attach the specified network interface to an instance in their account." The recorded response is HTTP 200 carrying CreateNetworkInterfacePermissionResponse.interfacePermission with networkInterfaceId echoed from the request, awsAccountId echoed from the request, permission echoed from the request, a server-assigned networkInterfacePermissionId, and permissionState.state = GRANTED. (The concrete account id and eni id in the recording are request/state values, not part of the requirement.)
Emulator: HTTP 400, no CreateNetworkInterfacePermissionResponse body at all. services/service-com-amazonaws-ec2-amazonec2/src/ops/create_network_interface_permission.rs ends its handle() with an unconditional Err(state::network_interface_permission_grantee_not_permitted(aws_account_id)) (its own module doc: "this operation RECORDS nothing ... then refuses the grantee", refusal OperationNotPermitted) — the request is resolved as far as the interface and then always refused, and crate::state::ComAmazonawsEc2Amazonec2State::network_interface_permissions is never written.
Why: a client that shares an ENI with another account gets a hard failure on a request AWS accepts, and because nothing is recorded the whole downstream workflow breaks too: DescribeNetworkInterfacePermissions reports no grant and DeleteNetworkInterfacePermission has nothing to revoke. Any grant/revoke trajectory is unusable, and the 400 is unretryable.
Fix: the operation's handler (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_network_interface_permission.rs) plus the permission store it must write — after the existing request and interface validation, record a NetworkInterfacePermission in state and answer 200 with it (permissionState.state = GRANTED, a generated networkInterfacePermissionId, the request's networkInterfaceId/awsAccountId/permission echoed). The unconditional grantee refusal must go; keep the refusals that are genuinely request-shaped (MissingParameter / InvalidParameterCombination / UnsupportedOperation / InvalidParameterValue / InvalidNetworkInterfaceId.Malformed / InvalidNetworkInterfaceID.NotFound).
Traces: ec2-network-interface-permission-grant-and-revoke#task#4, ec2-network-interface-permission-lifecycle#task#5.

Cause 2 of 2: the same refusal fires in a setup step that merely seeds a permission (fixture ec2-dry-run-delete-validation-across-network-resources, step setup#6).
AWS: as above — the recorded step expects HTTP 200 for the create; the fixture then exercises the DryRun delete paths over the resulting grant.
Emulator: HTTP 400 (status: expected 200, got 400), so the grant the rest of the fixture depends on never exists.
Why: the failure is not confined to the grant operation — it poisons every trajectory that needs an existing interface permission, including the dry-run/delete validation paths over it.
Fix: same component as cause 1; once the handler records grants, this step succeeds and the dependent delete/describe steps become reachable.
Traces: ec2-dry-run-delete-validation-across-network-resources#setup#6.

No open issue owns either cluster (the replay report lists owned_by = [] for both), and list_existing_issues finds no issue mentioning NetworkInterfacePermission.

## Evidence
Cause 1 (ec2-network-interface-permission-grant-and-revoke#task#4, cluster also covers ec2-network-interface-permission-lifecycle#task#5):
  expected: HTTP 200, $.CreateNetworkInterfacePermissionResponse = {requestId, interfacePermission: {awsAccountId '123456789012', networkInterfaceId 'eni-00000000000000094', networkInterfacePermissionId <shaped>, permission 'INSTANCE-ATTACH', permissionState: {state: 'GRANTED'}}}
  actual:   HTTP 400, $.CreateNetworkInterfacePermissionResponse missing (None)
  (the account id, eni id and permission value above are the request's own values; the requirement is that they are echoed and that permissionState.state is GRANTED)

Cause 2 (ec2-dry-run-delete-validation-across-network-resources#setup#6):
  expected: HTTP 200
  actual:   HTTP 400

Source: services/service-com-amazonaws-ec2-amazonec2/src/ops/create_network_interface_permission.rs lines 212-226 — unconditional `Err(state::network_interface_permission_grantee_not_permitted(aws_account_id))` on every request that gets past id validation.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture ec2-network-interface-permission-grant-and-revoke, step task#4: CreateNetworkInterfacePermission with NetworkInterfaceId = an eni the account owns, AwsAccountId = a well-formed 12-digit account id, Permission = INSTANCE-ATTACH.
2. Observe HTTP 400 instead of HTTP 200 with CreateNetworkInterfacePermissionResponse.interfacePermission (permissionState.state = GRANTED).
3. Replay ec2-network-interface-permission-lifecycle#task#5 and ec2-dry-run-delete-validation-across-network-resources#setup#6 for the same refusal (status 200 expected, 400 observed).
4. Follow with DescribeNetworkInterfacePermissions: no grant exists, because the handler writes nothing.
