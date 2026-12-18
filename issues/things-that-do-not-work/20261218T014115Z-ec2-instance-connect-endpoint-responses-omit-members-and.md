Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-instance-connect-endpoint-ip-address-type-values
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-instance-connect-endpoint-ip-address-type-values
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceConnectEndpoints|2xx->2xx|$.DescribeInstanceConnectEndpointsResponse.instanceConnectEndpointSet.item.createdAt
Issue-Key: ec2|DescribeInstanceConnectEndpoints|2xx->2xx|$.DescribeInstanceConnectEndpointsResponse.instanceConnectEndpointSet.item.dnsName
Issue-Key: ec2|DescribeInstanceConnectEndpoints|2xx->2xx|$.DescribeInstanceConnectEndpointsResponse.instanceConnectEndpointSet.item.fipsDnsName
Issue-Key: ec2|DescribeInstanceConnectEndpoints|2xx->2xx|$.DescribeInstanceConnectEndpointsResponse.instanceConnectEndpointSet.item.networkInterfaceIdSet
Issue-Key: ec2|DescribeInstanceConnectEndpoints|2xx->2xx|$.DescribeInstanceConnectEndpointsResponse.instanceConnectEndpointSet.item.publicDnsNames
Issue-Key: ec2|DescribeInstanceConnectEndpoints|2xx->2xx|$.DescribeInstanceConnectEndpointsResponse.instanceConnectEndpointSet.item.stateMessage
Issue-Key: ec2|DeleteInstanceConnectEndpoint|2xx->2xx|$.DeleteInstanceConnectEndpointResponse.instanceConnectEndpoint.createdAt
Issue-Key: ec2|DeleteInstanceConnectEndpoint|2xx->2xx|$.DeleteInstanceConnectEndpointResponse.instanceConnectEndpoint.dnsName
Issue-Key: ec2|DeleteInstanceConnectEndpoint|2xx->2xx|$.DeleteInstanceConnectEndpointResponse.instanceConnectEndpoint.fipsDnsName
Issue-Key: ec2|DeleteInstanceConnectEndpoint|2xx->2xx|$.DeleteInstanceConnectEndpointResponse.instanceConnectEndpoint.networkInterfaceIdSet
Issue-Key: ec2|DeleteInstanceConnectEndpoint|2xx->2xx|$.DeleteInstanceConnectEndpointResponse.instanceConnectEndpoint.stateMessage
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: e4680371faf9cf08582b146c48ee5d1ccf5c9056

# ec2 Instance Connect endpoint responses omit members and publish AWS hostnames

> _Note: this issue was identified against the code base at commit `e4680371faf9cf08582b146c48ee5d1ccf5c9056`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceConnectEndpoints

## Description
3 causes, one per operation that serialises an InstanceConnectEndpoint. All three return HTTP 200 with the right top-level element; the endpoint structure inside it is incomplete and its DNS members name hosts the emulator does not serve. Smithy: Ec2InstanceConnectEndpoint members networkInterfaceIds (xml networkInterfaceIdSet), publicDnsNames (dualstack/ipv4 -> dnsName + fipsDnsName), stateMessage, dnsName, fipsDnsName, createdAt; the error/status side matches, so this is a serializer/state-fidelity defect.

Cause 1 of 3: DescribeInstanceConnectEndpoints for a live endpoint.
  AWS: 200; each instanceConnectEndpointSet item carries networkInterfaceIdSet (the interface(s) the endpoint was created with), publicDnsNames with the dualstack and ipv4 sub-structures (each with dnsName and fipsDnsName), stateMessage (empty string while the endpoint is healthy) and createdAt as an ISO-8601 instant in EC2's recorded precision. dnsName/fipsDnsName are host names the serving endpoint actually answers on.
  Emulator: 200, but networkInterfaceIdSet, publicDnsNames and stateMessage are absent from the item altogether; createdAt is emitted with a fractional-second precision the recording's shape check rejects; dnsName and fipsDnsName are emitted as 'eice-<id>.ec2-instance-connect-endpoint.<region>.amazonaws.com' and 'eice-<id>.ec2-instance-connect-endpoint-fips.<region>.amazonaws.com' - real AWS hosts that this emulator is not reached on (host_not_own).
  Why: a client that reads networkInterfaceIdSet or publicDnsNames to build a tunnel gets nothing, and one that dials the advertised dnsName leaves the emulator entirely and talks to (or fails to resolve) amazonaws.com.
  Fix: the DescribeInstanceConnectEndpoints serializer plus the endpoint state record that backs it (store the interface ids and state message at create time; derive the DNS members from the address the emulator is served on).
  Traces: ec2-instance-connect-endpoint-ip-address-type-values#task#9.

Cause 2 of 3: DeleteInstanceConnectEndpoint.
  AWS: 200; the returned instanceConnectEndpoint still carries networkInterfaceIdSet and stateMessage, and - per the recording - carries NO dnsName/fipsDnsName once the endpoint is being deleted.
  Emulator: 200 with networkInterfaceIdSet and stateMessage missing, and with dnsName/fipsDnsName still populated with the amazonaws.com host names (host_not_own) that AWS omits here.
  Why: a client cannot distinguish a deleting endpoint from a live one, and is still handed a host name to dial.
  Fix: the DeleteInstanceConnectEndpoint response builder (echo the stored record, drop the DNS members on the delete transition).
  Traces: ec2-instance-connect-endpoint-ip-address-type-values#task#10.

Cause 3 of 3: DescribeInstanceConnectEndpoints after the delete.
  AWS: 200; the item for the deleted endpoint keeps networkInterfaceIdSet and stateMessage and reports no dnsName/fipsDnsName.
  Emulator: same omissions as cause 1 and the same amazonaws.com dnsName/fipsDnsName where AWS reports none.
  Why: the post-delete read of the same resource is inconsistent with AWS in both directions - members AWS sends are missing and members AWS drops are present.
  Fix: same serializer/state path as cause 1, on the post-delete branch.
  Traces: ec2-instance-connect-endpoint-ip-address-type-values#task#11.

## Evidence
Replay of simparity-wire-aws-v1 (service ec2, 3 mismatch clusters, all in fixture ec2-instance-connect-endpoint-ip-address-type-values). task#9: $.DescribeInstanceConnectEndpointsResponse.instanceConnectEndpointSet.item.networkInterfaceIdSet missing (expected an item list, got None); .publicDnsNames missing (expected {dualstack:{dnsName,fipsDnsName}, ipv4:{dnsName,fipsDnsName}}, got None); .stateMessage missing (expected '', got None); .createdAt value_mismatch against the recorded shape (got '2026-12-18T01:24:40.02475Z'); .dnsName and .fipsDnsName verdict host_not_own ('eice-000000000000000ab.ec2-instance-connect-endpoint.us-west-2.amazonaws.com' / '...-fips.us-west-2.amazonaws.com'). task#10 (DeleteInstanceConnectEndpoint) and task#11 (re-describe) report the same missing members, and report dnsName/fipsDnsName present where the recording expects None. Status is 200 in all three - only the body diverges.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. CreateInstanceConnectEndpoint on a subnet, then call DescribeInstanceConnectEndpoints and inspect instanceConnectEndpointSet.item: networkInterfaceIdSet, publicDnsNames, stateMessage are absent and dnsName/fipsDnsName name *.amazonaws.com hosts. 3. Call DeleteInstanceConnectEndpoint and re-call DescribeInstanceConnectEndpoints: the same members are missing and the DNS members are still populated. 4. Compare each body with fixture ec2-instance-connect-endpoint-ip-address-type-values steps task#9, task#10 and task#11.
