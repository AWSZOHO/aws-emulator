Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2.deploy-ec2-interface-vpc-endpoint-dns-entries-match-getatt-and-delete
Issue-Key: cloudformation__ec2.deploy-ec2-interface-vpc-endpoint-dns-entries-match-getatt-and-delete|run#20|AssertionError|assert len(matches) == 1, f"expected exactly one regional vpce name, got {ec2_entries!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2
Issue-Commit: 24fc62582fa041ef311e57793708327bb9e53ddb

# cloudformation__ec2: an interface AWS::EC2::VPCEndpoint reports one DnsEntry whose DnsName is the literal '127.0.0.1' under a placeholder hosted zone, instead of the regional and zonal vpce DNS names

> _Note: this issue was identified against the code base at commit `24fc62582fa041ef311e57793708327bb9e53ddb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeVpcEndpoints

## Description
One net-new root cause (Cause 1 of 1). Failing check: cloudformation__ec2.deploy-ec2-interface-vpc-endpoint-dns-entries-match-getatt-and-delete.

Cause 1 of 1: an interface VPC endpoint's DnsEntries — both as DescribeVpcEndpoints reports them and as CloudFormation's Fn::GetAtt DnsEntries republishes them — consist of a single entry whose DnsName is the loopback IP literal `127.0.0.1` under a fixed placeholder HostedZoneId, rather than the endpoint's generated regional vpce DNS name plus one zonal vpce DNS name per occupied Availability Zone, all sharing the endpoint's private hosted zone.

AWS:      Smithy (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json) declares DnsEntry with members DnsName ("The DNS name.") and HostedZoneId ("The ID of the private hosted zone."), and VpcEndpoint$DnsEntries as a list of them; DescribeVpcEndpoints declares no modelled errors, so the content is recorded behavior only. Recorded behavior: an interface endpoint on com.amazonaws.<region>.<service> placed in ONE subnet reports exactly two DnsEntries, both carrying the SAME HostedZoneId (the endpoint's private hosted zone id, a generated `Z...` value): a regional name `<vpce-id>-<suffix>.<service>.<region>.vpce.amazonaws.com` and a zonal name `<vpce-id>-<suffix>-<az>.<service>.<region>.vpce.amazonaws.com`, where <suffix> is one generated 8-character lowercase-alphanumeric string shared by both names and <az> is the Availability Zone of the subnet the endpoint's interface landed in. Only the suffix and the hosted zone id are generated; the rest of each name is derived from the endpoint id, the service name, the region and the AZ. A DnsName is a DNS name — never an IP address. CloudFormation's Fn::GetAtt DnsEntries on AWS::EC2::VPCEndpoint must be the same pair set DescribeVpcEndpoints reports.
Emulator: DescribeVpcEndpoints reports a single DnsEntry: `{('Z00000000000A1', '127.0.0.1')}` — one (HostedZoneId, DnsName) pair whose DnsName is the loopback address literal rather than a `*.vpce.amazonaws.com` name, and whose HostedZoneId is a constant placeholder rather than a per-endpoint private hosted zone. No name matches the regional pattern `<vpce-id>-<8 alnum>.<service>.<region>.vpce.amazonaws.com`, and no zonal entry exists for the occupied AZ at all. The check fails at `assert len(matches) == 1, f"expected exactly one regional vpce name, got {ec2_entries!r}"` with `AssertionError: expected exactly one regional vpce name, got {('Z00000000000A1', '127.0.0.1')}`. The particular zone id and endpoint id in the recording are per-run values; the requirement is the shape of the pair set.
Why:      DnsEntries is how a client learns which name to talk to an interface endpoint by, and which hosted zone to alias in Route 53. A client that reads the regional name (to build its own private DNS record or a Route 53 alias to the endpoint's hosted zone) finds no such entry, and one that reads the zonal name (to pin traffic to an in-AZ endpoint interface and avoid cross-AZ traffic) finds nothing at all. A DnsName of `127.0.0.1` additionally sends anything that follows it to the caller's own loopback instead of the endpoint, and the constant HostedZoneId collides across every endpoint in the account, so Route 53 aliasing cannot distinguish them.
Fix:      the VPC endpoint record in services/service-com-amazonaws-ec2-amazonec2/src/state (the endpoint must carry a generated 8-character name suffix and a generated private hosted zone id at creation time) and the DnsEntries serialization on the CreateVpcEndpoint/DescribeVpcEndpoints path — derive the regional name from the endpoint id, suffix, service short name and region, and emit one zonal name per AZ in which the endpoint has an interface, all under the endpoint's single hosted zone id. CloudFormation's AWS::EC2::VPCEndpoint DnsEntries attribute must be projected from that same record rather than computed separately.
Note:      open issues 20261202T125843Z-ec2-interface-vpc-endpoint-dnsentries-on-the-create-read.md and 20261202T101941Z-ec2-lambda-s3-sqs-interface-vpc-endpoint-dnsentries-publish-the-loopback-ip.md record the same loopback-literal DnsEntries defect reached through other services; the replay did NOT mark this check as owned by either, so it is filed here and they should be closed together.
Traces:   cloudformation__ec2.deploy-ec2-interface-vpc-endpoint-dns-entries-match-getatt-and-delete.

## Evidence
Check cloudformation__ec2.deploy-ec2-interface-vpc-endpoint-dns-entries-match-getatt-and-delete, verdict `mismatch`, from the replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (1864/2297 passed, 81.1%; bootstrap_signal false).

Actual (emulator):
  File "check_cloudformation__ec2_deploy_ec2_interface_vpc_endpoint_dns_entries_match_getatt_and_delete.py", line 216, in run
    assert len(matches) == 1, f"expected exactly one regional vpce name, got {ec2_entries!r}"
  AssertionError: expected exactly one regional vpce name, got {('Z00000000000A1', '127.0.0.1')}

So DescribeVpcEndpoints(VpcEndpointIds=[<vpce-id>])["VpcEndpoints"][0]["DnsEntries"] reduced to one pair: HostedZoneId `Z00000000000A1`, DnsName `127.0.0.1`. (The Fn::GetAtt DnsEntries comparison immediately before it passed — CloudFormation faithfully republishes the same wrong pair, so the defect is in the endpoint's DnsEntries, not in the GetAtt projection.)

Expected (AWS), for an interface endpoint on com.amazonaws.<region>.ssm with one subnet in AZ <az>, exactly:
  {(<zone>, "<vpce-id>-<suffix>.ssm.<region>.vpce.amazonaws.com"),
   (<zone>, "<vpce-id>-<suffix>-<az>.ssm.<region>.vpce.amazonaws.com")}
with <zone> one generated private hosted zone id shared by both entries and <suffix> one generated 8-character lowercase-alphanumeric string shared by both names. The endpoint id, zone id and suffix are per-run values; the two-entry shape, the single shared zone and the name templates are the requirement.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from that checkout, and replay simparity-behavioral-aws-v1.
2. Create a VPC and one subnet in an AZ that offers the service, then create an interface VPC endpoint: EC2 CreateVpcEndpoint(VpcEndpointType="Interface", ServiceName="com.amazonaws.<region>.ssm", VpcId=<vpc>, SubnetIds=[<subnet>]) — or deploy it as an AWS::EC2::VPCEndpoint and read Fn::GetAtt DnsEntries.
3. Call EC2 DescribeVpcEndpoints(VpcEndpointIds=[<vpce-id>]) and inspect VpcEndpoints[0].DnsEntries.
4. Observe a single entry {HostedZoneId: "Z00000000000A1", DnsName: "127.0.0.1"} — an IP literal, a constant placeholder zone, and no zonal entry.
5. Expected: two entries sharing one generated HostedZoneId — `<vpce-id>-<suffix>.ssm.<region>.vpce.amazonaws.com` and `<vpce-id>-<suffix>-<az>.ssm.<region>.vpce.amazonaws.com` — and Fn::GetAtt DnsEntries equal to that same set.
6. Re-replay the listed check to confirm the fix.
