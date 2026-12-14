Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-core.network-connector-create-nonexistent-subnet-rejected
Issue-Shape-Id: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Key: lambda-core.network-connector-create-nonexistent-subnet-rejected|_poll_until#4|AssertionError|raise AssertionError(f"condition not met within {timeout_s}s (last={last!r})")
Issue-Finder-Service: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Trace-Services: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Commit: 5668b4038900cc3d3171007f5a3b25fb5093bfd4

# lambda-core: a freshly created network connector never reports ACTIVE to a polling client — the PENDING→ACTIVE settle window is unobservable on the first GetNetworkConnector

> _Note: this issue was identified against the code base at commit `5668b4038900cc3d3171007f5a3b25fb5093bfd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetworkConnector

## Description
Cause 1 of 1: CreateNetworkConnector accepts a valid VPC-egress connector and answers State=PENDING, but a client that follows the documented poll loop never sees the connector reach ACTIVE, because the emulator owes the ACTIVE transition at a fixed offset AFTER the create and materialises it only on a read that arrives past that instant. A poller whose first probe is issued immediately after the create (the normal shape of "poll until ACTIVE") gets PENDING, and if its probe interval is wider than the budget it has left, no second probe ever lands — the loop ends with the connector still PENDING and the check's positive control fails before it can exercise the rejection it is really about.

AWS: CreateNetworkConnector is documented in this service's Smithy model as asynchronous — "The network connector starts in PENDING state while ENIs are provisioned in your VPC (provisioning typically takes up to 10 minutes). Use GetNetworkConnector to poll the connector state until it reaches ACTIVE." NetworkConnectorState models ACTIVE | DELETE_FAILED | DELETING | FAILED | INACTIVE | PENDING; CreateNetworkConnector is POST /2026-04-04/network-connectors with success status 202, GetNetworkConnector is GET /2026-04-04/network-connectors/{Identifier}. The model states no duration for the emulator's side of the window; it states only the CLIENT's side — the poll of GetNetworkConnector must converge on ACTIVE. Recorded behavior only for any concrete timing.

Emulator: GetNetworkConnector keeps answering State=PENDING, StateReason="Initial creation" (HTTP 200) for the whole life of the client's poll loop, so the loop never observes a terminal state. The connector record is created with a pending transition due at create-time + a fixed emulator-chosen span, and nothing materialises it except a later read that arrives after that instant; a client that probes once, immediately, and then has no budget left for a second probe only ever sees the transient. The emulator's own state module states the requirement it is failing: the span must be "narrower than the budget a client gives the loop it is told to run, so a client that 'polls the connector state until it reaches ACTIVE' sees that loop converge inside the budget — however short that budget is and whatever interval it probes at." With the span the emulator currently uses, that is false for any client whose probe interval exceeds its remaining budget.

Why: a client that does exactly what the documentation prescribes — create, then poll GetNetworkConnector until ACTIVE — hangs on PENDING and then fails. Every downstream behaviour gated on an ACTIVE connector (attaching it to a MicroVM or WebFunction, UpdateNetworkConnector, which the model refuses unless the connector is ACTIVE) is unreachable, so the connector is created but never usable.

Fix: the network-connector state module and the GetNetworkConnector/CreateNetworkConnector handlers — the asynchronous settle window and the point at which a pending transition is materialised, so that the ACTIVE outcome is observable to the FIRST read that follows the create rather than only to a read that arrives after a fixed delay. The create response itself must still carry PENDING (that is modeled and the check asserts it); it is the first subsequent GetNetworkConnector that must be able to report the settled state.

Traces: lambda-core.network-connector-create-nonexistent-subnet-rejected (the positive control: condition not met, last response State='PENDING', StateReason='Initial creation'). Note for the fixer: this check's second half — CreateNetworkConnector against a well-formed but non-existent subnet must be refused synchronously with InvalidParameterValueException and the message "Error occurred while DescribeSubnets. EC2 Error Code: InvalidSubnetID.NotFound. EC2 Error Message: The subnet ID '<the SubnetIds entry from the request>' does not exist" (fixed text as quoted, with the subnet id taken from the request) and must persist no connector — was never reached, so it is unverified and must be re-replayed too. Related but NOT the same cause: the open issue 20261109T163455Z-cloudformation-ec2-lambda-core-aws-lambda-networkconnector-is.md covers CloudFormation not registering AWS::Lambda::NetworkConnector; it does not cover the connector state machine on the lambda-core API itself.

## Evidence
Check lambda-core.network-connector-create-nonexistent-subnet-rejected, [mismatch].

Expected (model + check): after CreateNetworkConnector returns State=PENDING for a connector over a real subnet/security group with a valid OperatorRole, a poll of GetNetworkConnector(Identifier=<id>) converges on State in {ACTIVE, FAILED}; the positive control must end ACTIVE.

Actual: every GetNetworkConnector in the poll window answered HTTP 200 with the connector still transient —
  AssertionError: condition not met within 1.0s (last={... 'Arn': 'arn:aws:lambda:us-west-2:000000000000:network-connector:nc-0000000000000001', 'Id': 'nc-0000000000000001', 'Version': 1, 'LatestVersion': 1, 'Configuration': {'VpcEgressConfiguration': {...'NetworkProtocol': 'IPv4', 'AssociatedComputeResourceTypes': ['MicroVm']}}, 'State': 'PENDING', 'StateReason': 'Initial creation', ...})
(the ARN, connector id, generated name, timestamps and request id above are per-run values and are not part of the requirement; the requirement is that State becomes ACTIVE on a read the polling client can actually issue.)

Source grounding: services/service-com-amazonaws-lambdacore-lambdacoreapiservice/src/ops/create_network_connector.rs lines 347-354 record the PENDING→ACTIVE change as a PendingTransition due at crate::state::settles_at(now); services/service-com-amazonaws-lambdacore-lambdacoreapiservice/src/state.rs lines 190-192 define settles_at(started) = started + ASYNCHRONOUS_WORK_TAKES and line 224 fixes that span, materialised only by a later reporting call (state.rs lines 186-191, NetworkConnector::settle). A client whose first probe is immediate and whose interval exceeds its remaining budget therefore only ever observes PENDING.

## Steps to Reproduce
1. Create the supporting VPC/subnet/security group and an operator role (as the check's _setup_operator_role_and_vpc does).
2. lambda-core CreateNetworkConnector(Name=<unique>, Configuration={VpcEgressConfiguration:{SubnetIds:[<real subnet>], SecurityGroupIds:[<real sg>], NetworkProtocol:'IPv4', AssociatedComputeResourceTypes:['MicroVm']}}, OperatorRole=<role arn>) -> 202, State=PENDING (correct).
3. Immediately call GetNetworkConnector(Identifier=<Id>) once, then poll again on an interval wider than the time left in the client's budget (the check uses interval 2 s with a 1 s budget).
4. Observe every response reports State='PENDING' / StateReason='Initial creation'; the loop never sees ACTIVE and the client fails. Expected: the first GetNetworkConnector that follows the create is able to report the settled State='ACTIVE'.
5. Re-replay lambda-core.network-connector-create-nonexistent-subnet-rejected to confirm, including its second half (synchronous InvalidParameterValueException for a non-existent subnet, and no connector persisted), which the positive-control failure prevented from running.
