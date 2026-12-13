Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: networkmanager.route-analysis-follows-propagated-transit-gateway-routes
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager.route-analysis-follows-propagated-transit-gateway-routes|_wait#33|Timeout|time.sleep(delay)
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: 91e8dca0b2a68dff181a4e8c90e577e0343c20a9

# networkmanager: a route analysis over a registered transit gateway never gets past the global network's resource inventory — the check hangs instead of reaching StartRouteAnalysis/GetRouteAnalysis

> _Note: this issue was identified against the code base at commit `91e8dca0b2a68dff181a4e8c90e577e0343c20a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetworkResources, StartRouteAnalysis, GetRouteAnalysis

## Description
One root cause, grounded in the single surviving networkmanager failure that the replay report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: after RegisterTransitGateway settles AVAILABLE, the global network never reports the registered gateway's EC2-side resources, so the happy-path route-analysis flow can never be driven: the check's poll for the two VPC attachments never converges and the check is cut off at its 60 s budget, before StartRouteAnalysis is ever called.
AWS: Smithy: GetNetworkResources (GET /global-networks/{GlobalNetworkId}/network-resources) takes RegisteredGatewayArn and ResourceType filters, and ResourceType enumerates the Amazon VPC kinds it reports (transit-gateway, transit-gateway-attachment, transit-gateway-route-table, transit-gateway-connect-peer, customer-gateway, vpn-connection); StartRouteAnalysis identifies Source/Destination by TransitGatewayAttachmentArn. Recorded behavior: once the registration reads State.Code AVAILABLE, a read filtered by RegisteredGatewayArn=<tgw arn>, ResourceType=transit-gateway-attachment eventually lists each of the gateway's VPC attachment ARNs; StartRouteAnalysis then answers RUNNING (or SUCCEEDED) echoing GlobalNetworkId, OwnerAccountId, the Source/Destination (each enriched with TransitGatewayArn), IncludeReturnPath=false and UseMiddleboxes=false, and GetRouteAnalysis settles Status "SUCCEEDED" with ForwardPath.CompletionStatus {"ResultCode": "CONNECTED"} and a three-hop Path (attachment, route table, destination attachment carrying the destination VPC's propagated DestinationCidrBlock) — no ReturnPath when it was not asked for.
Emulator: the check reports "Check timed out after 60.0s" with nothing after the inventory poll executed. The earliest wait that cannot settle is the GetNetworkResources discovery poll: the inventory is built only from records the networkmanager store itself minted, so a registered gateway's EC2-created attachments never appear and the predicate {src_arn, dst_arn} <= listed ARNs is never true. Hypothesis: the join between a live registration and the EC2 service's transit gateway attachments is absent, so no inventory rows are ever written.
Why: Route Analyzer and every Cloud WAN console/CLI flow name endpoints by the attachment ARNs this listing reports. A client that waits for a registered gateway's attachments to appear hangs forever rather than failing, and the whole route-analysis surface (StartRouteAnalysis/GetRouteAnalysis path and CompletionStatus) stays unreachable and therefore ungraded.
Fix: the state backing GetNetworkResources — the service's network-resource inventory, fed by the RegisterTransitGateway path — must report the registered gateway's EC2-side resources (ResourceArn, ResourceType, RegisteredGatewayArn) for as long as the registration is live; with that in place the StartRouteAnalysis/GetRouteAnalysis path and completion-status assertions can be exercised and must match the recorded shape above.
Note for the fixer: the open issue 20261209T093216Z-networkmanager-8-net-new-causes-a-registered-transit.md describes this same missing discovery as its cause 2 and even lists this check id in its text, but the replay report does NOT mark this check as OWNED by it (its recorded replay key no longer matches this failure), so it is filed here to keep the failing check attached to a work item. If that issue's cause 2 is fixed, re-replay this check to confirm — and if it then passes, close this as the same root cause.
Traces: networkmanager.route-analysis-follows-propagated-transit-gateway-routes.

## Evidence
Suite: simparity-behavioral-aws-v1 — networkmanager 32/45 (71%), 13 failed; 11 are marked OWNED/ALREADY FILED, leaving this one.

[mismatch] networkmanager.route-analysis-follows-propagated-transit-gateway-routes — "Error: Check timed out after 60.0s". The check (a) creates two VPCs/subnets and an EC2 transit gateway, (b) creates a global network and RegisterTransitGateway, (c) creates two transit gateway VPC attachments and waits for both to read available, (d) waits for the registration to read State.Code AVAILABLE and for the destination CIDR to be active in the gateway's default association route table, then (e) polls `known_attachments()` = GetNetworkResources(GlobalNetworkId, RegisteredGatewayArn=<tgw arn>, ResourceType="transit-gateway-attachment") across all pages until {src attachment arn, dst attachment arn} is a subset of what it lists. Only after (e) does it call StartRouteAnalysis and grade GetRouteAnalysis (Status SUCCEEDED, ForwardPath.CompletionStatus {"ResultCode": "CONNECTED"}, hops [(0, transit-gateway-attachment, src), (1, transit-gateway-route-table, default table), (2, transit-gateway-attachment, dst, destination CIDR)], no ReturnPath). The emulator's GetNetworkResources returns empty pages for a registered gateway's EC2 resources, so (e) cannot terminate and the harness cuts the check off; the StartRouteAnalysis/GetRouteAnalysis assertions are never reached.

## Steps to Reproduce
1. Create two VPCs with a subnet each (distinct CIDRs) and an EC2 transit gateway; wait for it to read available.
2. CreateGlobalNetwork, then RegisterTransitGateway(GlobalNetworkId, TransitGatewayArn=<tgw arn>) and wait for GetTransitGatewayRegistrations to read State.Code == AVAILABLE.
3. Create a transit gateway VPC attachment for each VPC and wait for both to read available.
4. Poll GetNetworkResources(GlobalNetworkId, RegisteredGatewayArn=<tgw arn>, ResourceType="transit-gateway-attachment") across every page — expect both attachment ARNs to appear; the emulator returns empty pages indefinitely.
5. Then StartRouteAnalysis(GlobalNetworkId, Source={TransitGatewayAttachmentArn: src, IpAddress: 10.21.1.10}, Destination={TransitGatewayAttachmentArn: dst, IpAddress: 10.22.1.10}) and poll GetRouteAnalysis — expect Status "SUCCEEDED", ForwardPath.CompletionStatus {"ResultCode": "CONNECTED"}, the three-hop path above and no ReturnPath.
