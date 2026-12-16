Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: networkmanager.connect-peer-association-unknown-peer-rejected
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager.connect-peer-association-unknown-peer-rejected|_refusal#59|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: 2dd4b8e582ecd43aeea5a74c46e5d786daa0f7a8

# networkmanager: AssociateTransitGatewayConnectPeer accepts a Connect peer ARN that names no existing Connect peer, returning 200 with a PENDING association instead of 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `2dd4b8e582ecd43aeea5a74c46e5d786daa0f7a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateTransitGatewayConnectPeer

## Description
One net-new root cause found by the behavioral replay against the networkmanager emulator.

Cause 1 of 1: AssociateTransitGatewayConnectPeer does not establish that the Connect peer named by TransitGatewayConnectPeerArn exists, so a well-formed ARN naming a peer that was never created is accepted and a phantom association is stored.

AWS: Smithy (services/service-com-amazonaws-networkmanager-networkmanager/smithy-model/com-amazonaws-networkmanager-networkmanager.json): AssociateTransitGatewayConnectPeer — POST /global-networks/{GlobalNetworkId}/transit-gateway-connect-peer-associations, success 200; TransitGatewayConnectPeerArn is required (length 0..500, permissive pattern ^[\s\S]*$, so the model constrains nothing about the resource it names); modeled errors include ResourceNotFoundException (HTTP 404), ValidationException (400), ConflictException (409). Its documentation: "You can only associate transit gateway Connect peers that have been created on a transit gateway that's registered in your global network." Recorded behavior: when the ARN has the shape of a Connect peer ARN in a Region where a registered transit gateway does exist, but no such Connect peer exists, AWS refuses the call 404 ResourceNotFoundException with the fixed message "Resource not found." — that message is entirely fixed text; it names neither the ARN nor the global network. The same check also requires DisassociateTransitGatewayConnectPeer on that unknown ARN to be refused with the same ('ResourceNotFoundException', 'Resource not found.') pair, and requires that neither refusal change the real peer's association; those assertions sit after the failing one and were never reached.

Emulator: answers HTTP 200 with TransitGatewayConnectPeerAssociation = {TransitGatewayConnectPeerArn: <the unknown ARN, echoed back>, GlobalNetworkId: <the request's global network>, DeviceId: <the request's device>, State: 'PENDING'} — and stores that association plus a telemetry resource record for it. In services/service-com-amazonaws-networkmanager-networkmanager/src/ops/associate_transit_gateway_connect_peer.rs the only peer-side precondition is the region/account check at lines 275-294 (store.carries_transit_gateway_in(global_network_id, peer_region, peer_account)); nothing resolves the ARN to an actual Connect peer, so any syntactically valid peer ARN in a Region carrying a registration is associated (lines 364-399 insert the record and register telemetry).

Why: a client that typo'd a peer id, or that names a peer already deleted in EC2, is told the association succeeded. It then polls GetTransitGatewayConnectPeerAssociations and sees a PENDING→AVAILABLE association, and GetNetworkTelemetry reports a BGP session, for a resource that does not exist — the error path AWS uses to tell the caller the peer is gone (404 ResourceNotFoundException) is never taken, so reconciliation and cleanup logic converge on phantom state and the global network's inventory diverges permanently from EC2's.

Fix: the AssociateTransitGatewayConnectPeer handler's precondition checks (the peer-side lookup in associate_transit_gateway_connect_peer.rs) must resolve TransitGatewayConnectPeerArn against the Connect peers that actually exist on this global network's registered gateways and raise the service's shared not-found refusal (ResourceNotFoundException, 404, message "Resource not found.") when it names none, before any record is stored; DisassociateTransitGatewayConnectPeer needs the same resolution so an unknown ARN is refused there too rather than treated as nothing-to-do.

Relation to other open issues: no open issue covers this. 20261209T093216Z-networkmanager-8-net-new-causes-a-registered-transit.md lists this check id under its cause 2 (GetNetworkResources never discovering a registered gateway's EC2 resources, which made the check time out before reaching the association calls); the check now gets past that poll and the positive control association succeeds, and it fails at a later, different point — the unknown-peer refusal — which that issue's cause 1 does not cover either (cause 1 is the UNREGISTERED-gateway case, which the emulator refuses as ValidationException; here a gateway IS registered and the PEER is the thing that does not exist). 20261024T052551Z-networkmanager-listcorenetworks-stub.md is the ListCoreNetworks scaffold stub.

Traces: networkmanager.connect-peer-association-unknown-peer-rejected.

## Evidence
Suite simparity-behavioral-aws-v1 — networkmanager 39/45 (87%).

Check networkmanager.connect-peer-association-unknown-peer-rejected, at check_networkmanager_connect_peer_association_unknown_peer_rejected.py line 286 (_refusal at line 46):

Expected: the call is refused, with (Code, Message) == ('ResourceNotFoundException', 'Resource not found.') — _NOT_FOUND in the check.

Actual: AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'TransitGatewayConnectPeerAssociation': {'TransitGatewayConnectPeerArn': 'arn:aws:ec2:us-west-2:000000000000:transit-gateway-connect-peer/tgw-connect-peer-0123456789abcdef0', 'GlobalNetworkId': 'global-network-00000000000000001', 'DeviceId': 'device-00000000000000003', 'State': 'PENDING'}}

(The account, region, global-network id, device id and the literal peer id tgw-connect-peer-0123456789abcdef0 are that run's values and the environment's; the requirement is that ANY Connect peer ARN naming no existing peer is refused 404 ResourceNotFoundException "Resource not found.", whose text is wholly fixed.)

The positive control in the same check passed: the real peer created on the registered gateway associated with the device and settled AVAILABLE, so the failure is specific to the non-existent peer. Handler evidence: services/service-com-amazonaws-networkmanager-networkmanager/src/ops/associate_transit_gateway_connect_peer.rs lines 151-171 parse the ARN for a Region only, lines 275-294 check only that SOME transit gateway is registered in that Region/account, and lines 364-399 then store the association and telemetry record unconditionally.

## Steps to Reproduce
Run the simparity-behavioral-aws-v1 suite and replay networkmanager.connect-peer-association-unknown-peer-rejected. Manually:
1. Create an EC2 transit gateway with TransitGatewayCidrBlocks, a VPC + subnet, a transit gateway VPC attachment, a transit gateway Connect attachment on that VPC attachment, and a Connect peer on the Connect attachment; wait for each to read 'available'.
2. Create a global network with a site and a device; RegisterTransitGateway(GlobalNetworkId, TransitGatewayArn=<tgw arn>) and wait for the registration to read AVAILABLE.
3. Positive control: AssociateTransitGatewayConnectPeer(GlobalNetworkId, TransitGatewayConnectPeerArn=<the real peer's ARN>, DeviceId) and wait for the association to read AVAILABLE.
4. Call AssociateTransitGatewayConnectPeer(GlobalNetworkId, TransitGatewayConnectPeerArn="arn:aws:ec2:<region>:<account>:transit-gateway-connect-peer/tgw-connect-peer-<16 hex>" for a peer id that was never created, DeviceId=<same device>) — expect 404 ResourceNotFoundException with message "Resource not found."; the emulator answers 200 with a PENDING association.
5. GetTransitGatewayConnectPeerAssociations(GlobalNetworkId) — expect only the real peer's association; and GetTransitGatewayConnectPeerAssociations(GlobalNetworkId, TransitGatewayConnectPeerArns=[<the unknown ARN>]) — expect [].
6. Call DisassociateTransitGatewayConnectPeer(GlobalNetworkId, TransitGatewayConnectPeerArn=<the unknown ARN>) — expect 404 ResourceNotFoundException "Resource not found.", and the real peer's association unchanged (AVAILABLE on the same device).
