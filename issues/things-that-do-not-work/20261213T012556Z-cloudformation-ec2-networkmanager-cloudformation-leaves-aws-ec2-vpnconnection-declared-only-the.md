Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__networkmanager.deploy-customer-gateway-association-round-trip-and-delete
Issue-Key: cloudformation__ec2__networkmanager.deploy-customer-gateway-association-round-trip-and-delete|run#28|AssertionError|assert got_vpn == [(out["VpnConnId"], cgw_id, tgw_id, "ipsec.1", "available")], (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.networkmanager#NetworkManager
Issue-Commit: 72f88eec0b448b96c19e09b6e127932ca74a4385

# CloudFormation leaves AWS::EC2::VPNConnection declared-only: the stack completes but EC2 holds no VPN connection

> _Note: this issue was identified against the code base at commit `72f88eec0b448b96c19e09b6e127932ca74a4385`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a stack that declares AWS::EC2::VPNConnection reaches CREATE_COMPLETE without the connection ever being created in Amazon EC2, so EC2 reports nothing for it. Failing check ids: cloudformation__ec2__networkmanager.deploy-customer-gateway-association-round-trip-and-delete.

AWS: CloudFormation calls the owning service's own create API once per resource a template's Resources section declares. AWS::EC2::VPNConnection is owned by Amazon EC2 and is created by CreateVpnConnection (Smithy: CreateVpnConnection input CustomerGatewayId required, Type required, VpnGatewayId | TransitGatewayId, TagSpecifications -> TagSpecificationList; output VpnConnection). Ref on the resource returns the vpn-... VPN connection id EC2 minted. The type is taggable, and CreateStack's stack-level Tags propagate to every taggable resource of the stack, so the created connection carries them. A client that then reads EC2 directly with DescribeVpnConnections and the documented tag:<key> filter (Smithy: DescribeVpnConnectionsRequest$Filters documents 'tag: - The key/value combination of a tag assigned to the ...') therefore gets exactly one row for that stack, whose CustomerGatewayId and TransitGatewayId are the ones the template declared, whose Type is 'ipsec.1' and whose State settles to 'available'.

Emulator: the type is left declared-only. No provisioning arm owns it: the CloudFormation crate's per-type catalogue (state/provisioner.rs) names no AWS::EC2::VPNConnection, and neither does any per-type module under state/provisioning/ - ec2_vpc_network.rs (route tables, gateways, EIPs, VPC endpoints), ec2_network_plumbing.rs (which DOES own AWS::EC2::CustomerGateway), ec2_transit_gateway.rs or ec2_ipam.rs. The stack still reports CREATE_COMPLETE and still publishes a Ref/Outputs value for the resource. In the replay the same stack's AWS::EC2::TransitGateway and AWS::EC2::CustomerGateway were both found in EC2 by the stack's propagated tag filter and read back exactly as declared, and then DescribeVpnConnections with that same tag filter answered HTTP 200 with an EMPTY VpnConnections list (the check reports 'AssertionError: vpn connections []') where one connection (the declared customer gateway, the declared transit gateway, Type 'ipsec.1', State 'available') is required. There is no error code and no refusal - the absence is silent.

Why: a client that deploys a Site-to-Site VPN with CloudFormation is told the stack succeeded while the VPN does not exist. The value Ref/Fn::GetAtt and the stack Output hand back is a CloudFormation-generated physical name, not a vpn-... id, so every later EC2 call that names it fails (DescribeVpnConnections(VpnConnectionIds=[...]) answers InvalidVpnConnectionID.NotFound, and CreateVpnConnectionRoute / ModifyVpnConnection / DeleteVpnConnection have nothing to act on), tag-scoped inventory and drift reads of the estate report the VPN missing, and any flow that depends on the customer gateway's VPN attachment on a registered transit gateway (AWS Network Manager AssociateCustomerGateway / GetCustomerGatewayAssociations) can never make progress. No existing open issue covers this type: the nearest ones are 20261206T234542Z-cloudformation-ec2-a-deleted-vpn-gateway-stays-in-state-deleting.md (AWS::EC2::VPNGateway deletion state) and 20261114T033033Z-ec2-vpn-and-client-vpn-refusal-paths-10.md (EC2 VPN modify refusals), and the EC2 data path itself is already implemented.

Fix: add the missing per-type provisioning arm for AWS::EC2::VPNConnection in the CloudFormation service's provisioning layer - a module beside the sibling EC2 arms, reached through the same owner seam the other EC2 types use - that creates the resource with EC2 CreateVpnConnection carrying CustomerGatewayId, Type, whichever of VpnGatewayId/TransitGatewayId the template declares, and the stack's propagated tag set in TagSpecifications; holds the resource's creation open until DescribeVpnConnections reports it 'available'; publishes the minted vpn-... id as the resource's physical id (what Ref resolves to); and deletes it with DeleteVpnConnection when the resource is removed or the stack is deleted, holding the deletion open until EC2 reports it 'deleted'. The EC2 side needs no change: CreateVpnConnection already applies TagSpecifications and DescribeVpnConnections already matches the tag:<key> filter against the stored tags.

Traces: cloudformation__ec2__networkmanager.deploy-customer-gateway-association-round-trip-and-delete. Citations: services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner.rs (per-type catalogue, no AWS::EC2::VPNConnection arm); services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioning.rs lines 214-571 (the per-type module list, no VPN-connection module); services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioning/ec2_network_plumbing.rs lines 85 and 119 (AWS::EC2::CustomerGateway is owned here, its sibling VPN connection is not); services/service-com-amazonaws-ec2-amazonec2/src/ops/create_vpn_connection.rs line 214 (EC2 already applies TagSpecifications); services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_vpn_connections.rs lines 333-372 (the tag:<key> filter already matches stored tags).

## Evidence
Expected (AWS): after a stack tagged at the stack level declares Cgw (AWS::EC2::CustomerGateway), Tgw (AWS::EC2::TransitGateway) and VpnConn (AWS::EC2::VPNConnection, Type 'ipsec.1', CustomerGatewayId {Ref: Cgw}, TransitGatewayId {Ref: Tgw}) and reaches CREATE_COMPLETE, ec2.describe_vpn_connections(Filters=[{'Name': 'tag:<stack tag key>', 'Values': ['<stack tag value>']}]) returns one VpnConnections entry whose (VpnConnectionId, CustomerGatewayId, TransitGatewayId, Type, State) equals (the stack Output's VpnConnId, the Ref'd cgw-... id, the Ref'd tgw-... id, 'ipsec.1', 'available'), the VpnConnectionId being the vpn-... id EC2 minted.

Actual (emulator): the same stack reaches CREATE_COMPLETE and publishes a VpnConnId Output; DescribeVpnConnections with the identical tag filter answers HTTP 200 with VpnConnections = [] (check failure: 'AssertionError: vpn connections []'). The sibling resources in the SAME stack are present and correct through the SAME tag filter: DescribeTransitGateways returned (tgw id, tgw arn, declared description, 'available') and DescribeCustomerGateways returned (cgw id, declared IpAddress, declared BgpAsn, 'ipsec.1', 'available'), so stack-tag propagation and the tag: filter both work - only the VPN connection was never created in EC2. No error code or non-2xx status is involved; the divergence is a silently empty result set.

## Steps to Reproduce
1. CreateStack with Tags=[{Key: 'sim2real', Value: '<unique stack name>'}] and a template declaring:
   - GlobalNetwork: AWS::NetworkManager::GlobalNetwork
   - Tgw: AWS::EC2::TransitGateway (Description set)
   - TgwRegistration: AWS::NetworkManager::TransitGatewayRegistration over GlobalNetwork + Fn::GetAtt Tgw.TransitGatewayArn
   - Cgw: AWS::EC2::CustomerGateway (Type 'ipsec.1', BgpAsn 65000, IpAddress 203.0.113.1)
   - VpnConn: AWS::EC2::VPNConnection (Type 'ipsec.1', CustomerGatewayId {Ref: Cgw}, TransitGatewayId {Ref: Tgw})
   - Device: AWS::NetworkManager::Device
   with Outputs exporting Ref VpnConn as VpnConnId, Ref Cgw as CgwId and Ref Tgw as TgwId.
2. Wait for the stack to reach CREATE_COMPLETE and read its Outputs.
3. Call ec2 DescribeVpnConnections with Filters=[{'Name': 'tag:sim2real', 'Values': ['<the stack name>']}].
   Observed: VpnConnections is empty. Expected: one connection, (VpnConnId, CgwId, TgwId, 'ipsec.1', 'available').
4. Call ec2 DescribeVpnConnections with VpnConnectionIds=[<the VpnConnId Output>]: the published id is not a vpn-... id EC2 holds, so it resolves to nothing.
5. For contrast, run step 3's filter against DescribeTransitGateways and DescribeCustomerGateways: both return the stack's resources, showing the stack's tags did propagate to the resources that ARE provisioned.
