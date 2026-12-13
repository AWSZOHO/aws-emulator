Issue-Source: trace-sweep-divergence
Issue-Trace: networkmanager-customer-gateway-association-lifecycle
Issue-Step: teardown#35
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmanager-customer-gateway-association-lifecycle
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: ec2|DescribeTransitGatewayAttachments|2xx->2xx|$
Issue-Key: ec2|DescribeTransitGatewayAttachments|2xx->2xx|$.DescribeTransitGatewayAttachmentsResponse.transitGatewayAttachments.item.state
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: 47cb512a999f5d38cbbe29e83725bfac7ab642de

# ec2 DescribeTransitGatewayAttachments never reports the vpn attachment of a transit-gateway-attached VPN connection

> _Note: this issue was identified against the code base at commit `47cb512a999f5d38cbbe29e83725bfac7ab642de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTransitGatewayAttachments

## Description
Cause 1 of 1: a Site-to-Site VPN connection created against a transit gateway is never represented as a transit-gateway attachment, so DescribeTransitGatewayAttachments reports an empty attachment list for it — before, during and after the connection is deleted.

AWS: EC2 models a VPN connection terminated on a transit gateway as a transit-gateway attachment of its own. Smithy (services/service-com-amazonaws-ec2-amazonec2): TransitGatewayAttachmentResourceType admits "vpn"; TransitGatewayAttachment carries ResourceType/ResourceId/State; TransitGatewayAttachmentState admits the full lifecycle "pending", "available", "deleting", "deleted"; DescribeTransitGatewayAttachments documents "Describes one or more attachments between resources and transit gateways. By default, all attachments are described" and publishes the filters resource-type, resource-id and state. So on AWS, creating the VPN connection makes a resourceType=vpn attachment visible to this listing (pending then available), deleting the VPN connection moves that attachment to deleting and then to the terminal deleted state, and the attachment is still reportable in state 'deleted' — which is exactly what a teardown that waits for the attachment to reach 'deleted' observes.

Emulator: the listing holds no such attachment at any point. The recorded teardown step polls DescribeTransitGatewayAttachments for an attachment whose state becomes 'deleted' and never sees one: every one of 19 attempts over the 180s poll window answered HTTP 200 with an empty transitGatewayAttachments element (replay detail: "$: poll capped at 180s"; "$.DescribeTransitGatewayAttachmentsResponse.transitGatewayAttachments.item.state: poll: not in ['deleted'] after 19 attempt(s)" — the observed state is absent, not a wrong value). The handler itself is faithful to its store: src/ops/describe_transit_gateway_attachments.rs projects whatever the attachment store holds (attachment_report) and filters/pages it, so the gap is upstream of it — CreateVpnConnection (src/ops/create_vpn_connection.rs) records only the VPN connection and its tunnels and registers no transit-gateway attachment record for the Amazon-side transit gateway it names, so there is nothing for this listing to report and nothing for the VPN-connection delete path to move to deleting/deleted. Note by contrast that DeleteTransitGatewayVpcAttachment does model this correctly for VPC attachments: it leaves the record in 'deleting' with the clock owing 'deleted' and keeps the record in the store once terminal.

Why: a client that uses the transit-gateway attachment listing as the authority on what is attached to a gateway — the normal way to discover and to wait out VPN attachments, and the only cross-resource view of them — sees a gateway with no VPN attachment even while the VPN connection exists and reports it. Any wait for the attachment to reach 'deleted' (or 'available') never terminates, teardown and orchestration loops hang until their own timeout, and filters resource-type=vpn / resource-id=<vpn-connection-id> / state=deleted select nothing. Deletion ordering built on that signal (delete the attachment-bearing VPN connection, then the transit gateway) cannot be sequenced.

Fix: the transit-gateway attachment state owned by crate::state (the TransitGatewayAttachmentRecord store) and the two handlers that must write it — CreateVpnConnection must create a resourceType=vpn attachment record for the transit gateway the request names (pending, with the clock owing available), and the VPN-connection delete path must move that record through deleting to the terminal deleted state and keep it in the store, the way the VPC attachment delete path already does. DescribeTransitGatewayAttachments' own projection/filtering/paging needs no change.

Traces: networkmanager-customer-gateway-association-lifecycle#teardown#35 (ec2 DescribeTransitGatewayAttachments, expected 200 with the attachment reaching state 'deleted', got 200 with an empty transitGatewayAttachments list for the whole poll window).

## Evidence
Fixture networkmanager-customer-gateway-association-lifecycle, step teardown#35, service ec2, operation DescribeTransitGatewayAttachments, verdict mismatch (expected status 200, actual status 200).

Expected (recorded AWS): the polled listing eventually reports the transit-gateway attachment of the VPN connection with transitGatewayAttachments.item.state == 'deleted'.

Actual (emulator): DescribeTransitGatewayAttachmentsResponse carries an empty transitGatewayAttachments element on every poll — replay detail verbatim:
  $: poll capped at 180s (expected None, got {'DescribeTransitGatewayAttachmentsResponse': {'transitGatewayAttachments': '', 'requestId': '...'}})
  $.DescribeTransitGatewayAttachmentsResponse.transitGatewayAttachments.item.state: poll: not in ['deleted'] after 19 attempt(s) (expected None, got None)

No attachment of any state is ever listed, so the divergence is an absent attachment record rather than a wrong state value. Model evidence: TransitGatewayAttachmentResourceType includes "vpn"; TransitGatewayAttachmentState includes "deleting" and "deleted"; TransitGatewayAttachment.State/ResourceType/ResourceId are the members this listing must carry. Code evidence: src/ops/describe_transit_gateway_attachments.rs reports only what the attachment store holds; src/ops/create_vpn_connection.rs stores the connection and tunnels only; src/ops/delete_transit_gateway_vpc_attachment.rs shows the intended deleting→deleted retention for the VPC attachment kind.

No open issue covers this step — the replay report lists it with an empty owned_by. The nearest existing issues are unrelated: 20261022T235108Z-ec2-describetransitgatewayattachments-stub.md (resolved: the operation is now implemented) and 20261201T164352Z-ec2-gettransitgatewayattachmentnatconfiguration-stub.md (a different, still-unimplemented operation).

## Steps to Reproduce
1. Replay fixture networkmanager-customer-gateway-association-lifecycle against the emulator; it fails at step teardown#35.
2. Equivalently, by hand against the emulator's ec2 endpoint:
   a. CreateTransitGateway, then CreateCustomerGateway.
   b. CreateVpnConnection with Type=ipsec.1, the customer gateway from (a) and TransitGatewayId=<the transit gateway from (a)>.
   c. DescribeTransitGatewayAttachments (no filters, or Filters=[{Name=transit-gateway-id,Values=[<tgw-id>]}]) — AWS lists an attachment with resourceType=vpn, resourceId=<vpn-connection-id> and state pending→available; the emulator answers 200 with an empty transitGatewayAttachments list.
   d. DeleteVpnConnection, then poll DescribeTransitGatewayAttachments — AWS shows that attachment move to 'deleting' and then stay reportable in 'deleted'; the emulator's listing stays empty, so a poll for state 'deleted' never resolves and is capped at the 180s poll budget.
