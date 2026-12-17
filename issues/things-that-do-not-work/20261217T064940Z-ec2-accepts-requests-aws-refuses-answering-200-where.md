Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-access-scope-packet-header-ports-and-addresses
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-access-scope-packet-header-ports-and-addresses ec2-describe-address-transfers-max-results-range ec2-describe-fast-snapshot-restores-max-results-bounds ec2-describe-ipv6-pools-max-results-range-bounds ec2-describe-instance-credit-specifications-max-results-range ec2-ena-queue-count-attach-and-modify-on-m6i-large ec2-modify-encryption-control-egress-only-exclusion-enum ec2-modify-vpc-encryption-control-vgw-exclusion-enum-refused ec2-vpc-encryption-control-exclusion-enum ec2-vpc-encryption-control-exclusion-state-enum ec2-vpc-encryption-control-global-accelerator-exclusion-outside-enum-rejected ec2-vpc-encryption-control-lambda-exclusion-outside-enable-disable-refused ec2-vpc-encryption-control-peering-exclusion-enum ec2-network-insights-path-source-filter-address-pattern ec2-network-insights-path-source-ip-length ec2-network-insights-path-source-ip-pattern ec2-security-group-ingress-port-bounds-by-protocol ec2-security-group-ingress-protocol-cidr-and-duplicate-validation ec2-sql-ha-standby-detection-credentials-arn-pattern
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateNetworkInsightsAccessScope|4xx->2xx|$.Response
Issue-Key: ec2|CreateNetworkInsightsAccessScope|4xx->2xx|status
Issue-Key: ec2|DescribeAddressTransfers|4xx->2xx|$.Response
Issue-Key: ec2|DescribeAddressTransfers|4xx->2xx|status
Issue-Key: ec2|DescribeFastSnapshotRestores|4xx->2xx|$.Response
Issue-Key: ec2|DescribeFastSnapshotRestores|4xx->2xx|status
Issue-Key: ec2|DescribeIpv6Pools|4xx->2xx|$.Response
Issue-Key: ec2|DescribeIpv6Pools|4xx->2xx|status
Issue-Key: ec2|DescribeInstanceCreditSpecifications|4xx->2xx|$.Response
Issue-Key: ec2|DescribeInstanceCreditSpecifications|4xx->2xx|status
Issue-Key: ec2|AttachNetworkInterface|4xx->2xx|$.Response
Issue-Key: ec2|AttachNetworkInterface|4xx->2xx|status
Issue-Key: ec2|ModifyVpcEncryptionControl|4xx->2xx|$.Response
Issue-Key: ec2|ModifyVpcEncryptionControl|4xx->2xx|status
Issue-Key: ec2|CreateNetworkInsightsPath|4xx->2xx|$.Response
Issue-Key: ec2|CreateNetworkInsightsPath|4xx->2xx|status
Issue-Key: ec2|AuthorizeSecurityGroupIngress|4xx->2xx|$.Response
Issue-Key: ec2|AuthorizeSecurityGroupIngress|4xx->2xx|status
Issue-Key: ec2|EnableInstanceSqlHaStandbyDetections|4xx->2xx|$.Response
Issue-Key: ec2|EnableInstanceSqlHaStandbyDetections|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ec2 accepts requests AWS refuses, answering 200 where the recording carries a 400

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkInsightsAccessScope

## Description
10 causes, one fault class: the emulator has no check at all for these inputs, so it answers 200 with a success body where EC2 answers 400 and a refusal. Every cause below reports '$.Response: missing (expected {...}, got None)' -- i.e. no error element was served.

Smithy: the bounds that exist in the model are cited per cause; where the rule is semantic (port ranges per protocol, ENA queue totals, monitor-mode exclusions) the model says nothing and the status, code and message are recorded behavior only, read from each fixture's recorded response.

Cause 1 of 10: CreateNetworkInsightsAccessScope accepts a DestinationPorts entry that is neither a port number nor a port range. AWS: 400, 'InvalidParameterValue', 'DestinationPorts can either be a valid port number or a port range' (entirely fixed text). Traces: ec2-access-scope-packet-header-ports-and-addresses#task#1 (cluster of 4, also covering the address members).

Cause 2 of 10: DescribeAddressTransfers accepts MaxResults above its ceiling. AWS: 400, 'InvalidMaxResults', 'Value ( 11 ) for parameter maxResults is invalid. Expecting a value less than or equal to 10.' Traces: ec2-describe-address-transfers-max-results-range#task#4 (cluster of 2).

Cause 3 of 10: DescribeFastSnapshotRestores accepts MaxResults=0. AWS: 400, 'InvalidMaxResults', 'Value (0) for parameter MaxResults is invalid. Parameter must be a positive integer.' Traces: ec2-describe-fast-snapshot-restores-max-results-bounds#task#4.

Cause 4 of 10: DescribeIpv6Pools accepts MaxResults above its ceiling. AWS: 400, 'InvalidMaxResults', 'The specified maximum results (11) must be greater than 0 and less than or equal to 10.' Traces: ec2-describe-ipv6-pools-max-results-range-bounds#task#3 (cluster of 2).

Cause 5 of 10: DescribeInstanceCreditSpecifications accepts an instance id that does not exist and answers an empty 200. AWS: 400, 'InvalidInstanceID.NotFound', 'The instance ID <id> does not exist or has been terminated. Change the ID and try again.' -- fixed text with the id from the request. Traces: ec2-describe-instance-credit-specifications-max-results-range#task#1 (cluster of 2).

Cause 6 of 10: AttachNetworkInterface accepts an ENA queue count that pushes an interface over the instance type's per-card maximum. AWS: 400, 'InvalidParameterValue', 'The ENA queue count for an interface on network card <card-index> exceeds the maximum allowed value of <max>' -- fixed text with the card index and the type's limit interpolated. Traces: ec2-ena-queue-count-attach-and-modify-on-m6i-large#task#6.

Cause 7 of 10: ModifyVpcEncryptionControl accepts an exclusion being enabled while the control is in monitor mode. AWS: 400, 'InvalidParameterValue', 'Exclusions cannot be enabled in monitor mode.' (entirely fixed text). Traces: ec2-modify-encryption-control-egress-only-exclusion-enum#task#6 (cluster of 7, covering the egress-only, VGW, peering, lambda, global-accelerator and state exclusions).

Cause 8 of 10: CreateNetworkInsightsPath accepts a FilterAtSource.SourceAddress / Source that is not a valid address. AWS: 400, 'InvalidParameterValue', 'FilterAtSource.SourceAddress (198.51.100) is not valid' -- fixed text '<member path> (', ') is not valid' with the member and the value as sent. Traces: ec2-network-insights-path-source-filter-address-pattern#task#6 (cluster of 3, also covering the source-ip length and pattern).

Cause 9 of 10: AuthorizeSecurityGroupIngress accepts a TCP/UDP rule whose FromPort/ToPort is outside 0-65535 (and duplicate/protocol-CIDR combinations). AWS: 400, 'InvalidParameterValue', 'TCP/UDP (from) port (-1) out of range' -- fixed text 'TCP/UDP (', ' port (', ') out of range' with which endpoint and the value from the request. Traces: ec2-security-group-ingress-port-bounds-by-protocol#task#3 (cluster of 4).

Cause 10 of 10: EnableInstanceSqlHaStandbyDetections accepts a SecretArn that is not a Secrets Manager secret ARN. AWS: 400, 'InvalidParameterValue', and the message is the Smithy-style report naming the member and the required pattern: "1 validation error detected: Value '<arn>' at 'secretArn' failed to satisfy constraint: Member must satisfy regular expression pattern: (?=.{20,2048}$)arn:aws[a-z-]*:secretsmanager:[a-z0-9-]+:\\d{12}:secret:[a-zA-Z0-9/_+=.@-]+.*". Traces: ec2-sql-ha-standby-detection-credentials-arn-pattern#task#4 (cluster of 2).

Why: a client uses these refusals as its validation oracle. Under the emulator a security-group rule with an out-of-range port, a reachability path with a malformed address, an access scope with a bad port spec, an interface over the ENA queue limit, an exclusion in monitor mode and a secret ARN pointing at SSM are all accepted and recorded into state -- so a configuration that real EC2 rejects outright appears to deploy cleanly, and the divergence only surfaces against AWS. Causes 2-5 additionally make paginated reads silently succeed where AWS fails, hiding both bad page sizes and absent instance ids.

Fix: the missing validation belongs in each named operation's request-validation layer (and, for cause 5, in DescribeInstanceCreditSpecifications' id resolution against the ec2 crate's instance state); the page-size checks in causes 2-4 belong with the pagination-input validation shared with the companion MaxResults issues.

## Evidence
Every cause reports status 'expected 400, got 200' and '$.Response: missing (expected {'Errors': {'Error': {'Code': ..., 'Message': ...}}, 'RequestID': '<shaped-not-asserted>'}, got None)'. Representative (ec2-access-scope-packet-header-ports-and-addresses#task#1): expected Code 'InvalidParameterValue', Message 'DestinationPorts can either be a valid port number or a port range'; actual HTTP 200 with a CreateNetworkInsightsAccessScope success body and no error element. Expected codes across the bundle: InvalidParameterValue (causes 1, 6, 7, 8, 9, 10), InvalidMaxResults (2, 3, 4), InvalidInstanceID.NotFound (5). Cluster sizes 4, 2, 1, 2, 2, 1, 7, 3, 4, 2.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Fixture ec2-access-scope-packet-header-ports-and-addresses, step task#1: CreateNetworkInsightsAccessScope with a DestinationPorts entry that is neither a port nor a range.
3. The call answers 200 and creates the scope; the recording answers 400 'InvalidParameterValue'.
4. Repeat for each fixture#step in trace_ids.
