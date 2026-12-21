Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-vpc-endpoint-services
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-vpc-endpoint-services ec2-gateway-vpc-endpoint-lifecycle
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeVpcEndpointServices|2xx->2xx|$.DescribeVpcEndpointServicesResponse.serviceDetailSet.item.privateDnsNameSet.item
Issue-Key: ec2|DescribeVpcEndpointServices|2xx->2xx|$.DescribeVpcEndpointServicesResponse.serviceDetailSet.item.serviceId
Issue-Key: ec2|DescribeVpcEndpointServices|2xx->2xx|$.DescribeVpcEndpointServicesResponse.serviceDetailSet.item[*]
Issue-Key: ec2|DescribeVpcEndpointServices|2xx->2xx|$.DescribeVpcEndpointServicesResponse.serviceDetailSet.item[*].privateDnsNameSet.item[*].privateDnsName
Issue-Key: ec2|DescribeVpcEndpointServices|2xx->2xx|$.DescribeVpcEndpointServicesResponse.serviceNameSet.item[*]
Issue-Key: ec2|DescribeVpcEndpointServices|2xx->2xx|$.DescribeVpcEndpointServicesResponse.serviceDetailSet.item.baseEndpointDnsNameSet.item
Issue-Related: 20261207T145149Z-ec2-describevpcendpointservices-answers-a-non-aws-dns-suffix.md
Issue-Related: 20261217T094653Z-ec2-instance-type-offering-and-endpoint-service-catalogs.md
Issue-Related: 20261220T083051Z-ec2-reference-reads-diverge-describeregions-ordering-and-describevpcendpointservices.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# ec2 DescribeVpcEndpointServices announces 127.0.0.1 base endpoint DNS names and re-minted service ids

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeVpcEndpointServices

## Description
Ten net-new DescribeVpcEndpointServices causes with one shared fault: the AWS endpoint-service catalog is re-authored per boot instead of served as published data. Three things diverge on every page — baseEndpointDnsNameSet is the emulator's own listener address, serviceId is a locally minted token, and privateDnsNameSet drops the FIPS members (and some rows also carry a fabricated fourth availability zone or the wrong serviceName altogether). All ten clusters are reported with an empty owned_by.

Shared AWS requirement (recorded behavior only; the Smithy model fixes the shape, not the catalog): for an AWS-owned interface endpoint service, baseEndpointDnsNameSet.item is an AWS DNS name of the form <service>.<region>.vpce.amazonaws.com; serviceId is the published vpce-svc-<17 hex> id for that service in that region; privateDnsNameSet lists every published private DNS name including the -fips forms; availabilityZoneSet/availabilityZoneIdSet list exactly the zones the service is offered in.
Shared emulator behavior: baseEndpointDnsNameSet.item is '127.0.0.1' (the address the emulator is reached on, not an endpoint DNS name); serviceId is a freshly minted token; privateDnsNameSet is truncated to the non-FIPS names; some rows report four zones where AWS reports three.
Why it matters: a client builds an interface-endpoint DNS target and a DescribeVpcEndpointServices-driven endpoint id from this response. A loopback literal in baseEndpointDnsName is not a name any VPC resolver can serve and is not the host the service answers on in any environment; a re-minted serviceId means a subsequent CreateVpcEndpoint/accept flow addresses an id AWS never published; a missing -fips private DNS name makes a FIPS-only client conclude the service has no FIPS endpoint.
Fix: the ec2 endpoint-service catalog data and the DescribeVpcEndpointServices handler's projection of it — baseEndpointDnsNameSet must be derived from the service/region naming rule rather than the emulator's listen address, serviceIds must come from the published catalog rather than being minted, and privateDnsNameSet/availabilityZone members must be served as recorded.

Cause 1 of 10 — cassandra-streams: privateDnsNameSet collapses the two published names ('cassandra-streams.us-west-2.api.aws' plus the -fips form) to one, serviceId diverges, and the privateDnsName members are flagged as hosts the emulator does not serve. Traces: ec2-catalog-describe-vpc-endpoint-services#task#1.
Cause 2 of 10 — the serviceId for the service queried at step task#2 is a minted token instead of the published vpce-svc id. Traces: ec2-catalog-describe-vpc-endpoint-services#task#2.
Cause 3 of 10 — emr-service-cell01: serviceId diverges and both privateDnsName and privateDnsNameSet.item.privateDnsName announce a host the emulator does not serve. Traces: ec2-catalog-describe-vpc-endpoint-services#task#3.
Cause 4 of 10 — kafka-api / kafka-api-fips rows: baseEndpointDnsNameSet.item is '127.0.0.1' where AWS publishes 'kafka-api.us-west-2.vpce.amazonaws.com', plus a minted serviceId. Traces: ec2-catalog-describe-vpc-endpoint-services#task#4.
Cause 5 of 10 — healthlake: baseEndpointDnsNameSet.item '127.0.0.1' (AWS: 'healthlake.us-west-2.vpce.amazonaws.com'), privateDnsNameSet drops the two -fips names, availabilityZone sets carry a fourth zone AWS does not list, serviceId minted. Traces: ec2-catalog-describe-vpc-endpoint-services#task#22.
Cause 6 of 10 — oam: baseEndpointDnsNameSet.item '127.0.0.1' (AWS: 'oam.us-west-2.vpce.amazonaws.com'), -fips private DNS names dropped, a fourth availability zone added, and serviceNameSet positions shift so later rows are mis-paired. Traces: ec2-catalog-describe-vpc-endpoint-services#task#28.
Cause 7 of 10 — qapps: the row answered in position 0 is a different service entirely (com.amazonaws.us-west-2.qbusiness instead of com.amazonaws.us-west-2.qapps), with '127.0.0.1' as its base endpoint DNS name and a minted serviceId. Traces: ec2-catalog-describe-vpc-endpoint-services#task#30.
Cause 8 of 10 — verifiedpermissions: '127.0.0.1' base endpoint DNS name (AWS: 'verifiedpermissions.us-west-2.vpce.amazonaws.com'), a fourth availability zone AWS does not list, minted serviceId. Traces: ec2-catalog-describe-vpc-endpoint-services#task#34.
Cause 9 of 10 — xray: '127.0.0.1' base endpoint DNS name (AWS: 'xray.us-west-2.vpce.amazonaws.com') and minted serviceId. Traces: ec2-catalog-describe-vpc-endpoint-services#task#36.
Cause 10 of 10 — the gateway-endpoint lifecycle path serves the same '127.0.0.1' base endpoint DNS name where the recording asserts an AWS-shaped name, so the defect is not confined to the catalog fixtures. Traces: ec2-gateway-vpc-endpoint-lifecycle#task#3.

Related but NOT covering: 20261217T094653Z-ec2-instance-type-offering-and-endpoint-service-catalogs.md names endpoint-service catalogs generally; it does not carry any of these replay keys, which the replay report lists with an empty owned_by.

## Evidence
Replay of trace set simparity-wire-aws-v1, every step HTTP 200/200 with body divergences:

- #task#1: serviceDetailSet.item.privateDnsNameSet.item type_mismatch (expected [{'privateDnsName':'cassandra-streams.us-west-2.api.aws'},{'privateDnsName':'cassandra-streams-fips.us-west-2.api.aws'}], got a single item); serviceId expected 'vpce-svc-0ee30985e06084f10' got 'vpce-svc-97e6b3275ede2efb5'; privateDnsName flagged host_not_own
- #task#2: serviceId expected 'vpce-svc-071d9fedb23aa1344' got 'vpce-svc-4d8f2eab55353b3c3'
- #task#3: serviceId expected 'vpce-svc-0109061b704c5f476' got 'vpce-svc-2fd9d201a4db8d072'; privateDnsName and privateDnsNameSet.item.privateDnsName flagged host_not_own ('emr-service-cell01.us-west-2.api.aws')
- #task#4: item[0] baseEndpointDnsNameSet expected {'item':'kafka-api.us-west-2.vpce.amazonaws.com'} got {'item':'127.0.0.1'}; serviceId expected 'vpce-svc-08a20d48733eddfc6' got 'vpce-svc-509cf125387ff11f0'
- #task#22: healthlake item[0] baseEndpointDnsNameSet expected 'healthlake.us-west-2.vpce.amazonaws.com' got '127.0.0.1'; privateDnsNameSet expected 4 names (incl. healthlake-fips.us-west-2.amazonaws.com / -fips.api.aws) got 2; availabilityZoneSet expected 4 zones in the recording for this row vs the emulator's fixed 4-zone set on rows AWS lists with 3; serviceId expected 'vpce-svc-07a9d3ba96a216e2d' got 'vpce-svc-61e43dcd6394a53be'
- #task#28: oam item[0] baseEndpointDnsNameSet expected 'oam.us-west-2.vpce.amazonaws.com' got '127.0.0.1'; availabilityZoneIdSet expected ['usw2-az2','usw2-az1','usw2-az3'] got 4 zones; privateDnsNameSet expected 4 names got 2; serviceId expected 'vpce-svc-05e5d665e94a30033' got 'vpce-svc-768128028304a3fec'; 8 serviceDetailSet positions and 5 serviceNameSet positions diverge
- #task#30: expected item[0] serviceName 'com.amazonaws.us-west-2.qapps' (serviceId 'vpce-svc-07983f228f851e117', baseEndpointDnsName 'data.qapps.us-west-2.vpce.amazonaws.com'), got 'com.amazonaws.us-west-2.qbusiness' with baseEndpointDnsNameSet {'item':'127.0.0.1'}
- #task#34: verifiedpermissions item[0] baseEndpointDnsNameSet expected 'verifiedpermissions.us-west-2.vpce.amazonaws.com' got '127.0.0.1'; availabilityZoneIdSet expected 3 zones got 4; serviceId expected 'vpce-svc-014963b6667fb61ca' got 'vpce-svc-534e4630a59530229'
- #task#36: xray item[0] baseEndpointDnsNameSet expected 'xray.us-west-2.vpce.amazonaws.com' got '127.0.0.1'; serviceId expected 'vpce-svc-0f878867e4db7c228' got 'vpce-svc-82d1d6d3c183afbf1'
- ec2-gateway-vpc-endpoint-lifecycle#task#3: serviceDetailSet.item.baseEndpointDnsNameSet.item expected an AWS-shaped name (shaped assertion), got '127.0.0.1'

(The individual vpce-svc ids above are the recorded per-region published ids; the requirement is that the id come from the published catalog, not that any one run mint these digits.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Fixture ec2-catalog-describe-vpc-endpoint-services, steps task#1, task#2, task#3, task#4, task#22, task#28, task#30, task#34, task#36: DescribeVpcEndpointServices for the named service and compare baseEndpointDnsNameSet, serviceId, privateDnsNameSet and availabilityZone sets with the recorded page.
3. Fixture ec2-gateway-vpc-endpoint-lifecycle, step task#3: the same baseEndpointDnsNameSet divergence on the gateway-endpoint lifecycle path.
