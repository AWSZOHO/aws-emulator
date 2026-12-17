Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-security-group-vpc-associations-max-results-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-security-group-vpc-associations-max-results-bounds ec2-stale-security-groups-max-results-bounds ec2-transit-gateway-attachments-max-results-bounds ec2-vpc-encryption-blockers-max-results-range ec2-vpc-peering-describe-page-size-bounds ec2-sql-ha-history-states-page-size-bounds ec2-list-snapshots-in-recycle-bin-max-results-range ec2-describe-metric-categories-max-results-range
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeSecurityGroupVpcAssociations|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeSecurityGroupVpcAssociations|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeStaleSecurityGroups|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeStaleSecurityGroups|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeTransitGatewayAttachments|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeTransitGatewayAttachments|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|GetVpcResourcesBlockingEncryptionEnforcement|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|GetVpcResourcesBlockingEncryptionEnforcement|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeVpcPeeringConnections|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeVpcPeeringConnections|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeInstanceSqlHaHistoryStates|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeInstanceSqlHaHistoryStates|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ListSnapshotsInRecycleBin|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeMetricCategories|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 page-size ceiling refusals reuse one canned maxResults body across ten more operations

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSecurityGroupVpcAssociations

## Description
10 causes, same defect as the ten in the companion issue but on ten further operations: the pagination refusal body is generated once for all of EC2 instead of per operation. Status 400 is right everywhere; Error.Code and/or Error.Message are not. Variable parts of each message (the rejected value, the bound) come from the request and the operation's @range; the rest is AWS's fixed text. Related open issue that does not carry these replay keys: 20261217T064940Z-ec2-pagination-refusals-carry-a-canned-invalidmaxresults-body.md.

Cause 1 of 10: DescribeSecurityGroupVpcAssociations, floor case.
  AWS: 400 InvalidParameterValue.  Emulator: 400 InvalidMaxResults.
  Why: the code a client branches on is undocumented.  Fix: DescribeSecurityGroupVpcAssociations validation.
  Traces: ec2-security-group-vpc-associations-max-results-bounds#task#3

Cause 2 of 10: DescribeSecurityGroupVpcAssociations, ceiling case.
  AWS: 400 InvalidParameterValue, 'Value ( <value> ) for parameter maxResults is invalid. Expecting a value less than or equal to 1000.'
  Emulator: 400 InvalidMaxResults, '... smaller than or equal to 1000.'  Fix: same handler.
  Traces: ec2-security-group-vpc-associations-max-results-bounds#task#5

Cause 3 of 10: DescribeStaleSecurityGroups, floor case.
  AWS: 400 InvalidParameterValue.  Emulator: 400 InvalidMaxResults.  Fix: DescribeStaleSecurityGroups validation.
  Traces: ec2-stale-security-groups-max-results-bounds#task#4

Cause 4 of 10: DescribeStaleSecurityGroups, ceiling case.
  AWS: 400 InvalidParameterValue, 'Value ( <value> ) for parameter maxResults is invalid. Expecting a value less than or equal to 255.'
  Emulator: 400 InvalidMaxResults, '... smaller than or equal to 255.'  Fix: same handler.
  Traces: ec2-stale-security-groups-max-results-bounds#task#5

Cause 5 of 10: DescribeTransitGatewayAttachments.
  AWS: 400 InvalidParameterValue, 'Value (<value>) for parameter MaxResults is invalid.' — AWS states no bound here.
  Emulator: 400 InvalidMaxResults, 'Value ( 1001 ) for parameter maxResults is invalid. Expecting a value smaller than or equal to 1000.'
  Why: the emulator invents a sentence AWS does not send.  Fix: DescribeTransitGatewayAttachments validation.
  Traces: ec2-transit-gateway-attachments-max-results-bounds#task#4

Cause 6 of 10: GetVpcResourcesBlockingEncryptionEnforcement.
  AWS: 400 InvalidParameterValue, 'Value (<value>) for parameter MaxResults is invalid'.
  Emulator: 400 InvalidMaxResults with the canned floor sentence.  Fix: that operation's validation.
  Traces: ec2-vpc-encryption-blockers-max-results-range#task#4

Cause 7 of 10: DescribeVpcPeeringConnections.
  AWS: 400 InvalidParameterValue, 'Value ( <value> ) for parameter MaxResults is invalid. Expecting a value greater than or equal to 5.' (capitalised MaxResults).
  Emulator: 400 InvalidMaxResults, lower-camel 'maxResults'.  Fix: DescribeVpcPeeringConnections validation.
  Traces: ec2-vpc-peering-describe-page-size-bounds#task#6

Cause 8 of 10: DescribeInstanceSqlHaHistoryStates.
  AWS: 400 InvalidParameterValue, "1 validation error detected: Value '<value>' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000".
  Emulator: 400 InvalidMaxResults with the canned sentence.  Fix: that operation's validation.
  Traces: ec2-sql-ha-history-states-page-size-bounds#task#3

Cause 9 of 10: ListSnapshotsInRecycleBin.
  AWS: 400 with message 'MaxResults should be between 5 and 1000 .' (AWS's text, including its trailing space before the period).
  Emulator: canned 'Value ( 4 ) for parameter maxResults is invalid. Expecting a value greater than or equal to 5.'  Fix: ListSnapshotsInRecycleBin validation.
  Traces: ec2-list-snapshots-in-recycle-bin-max-results-range#task#3

Cause 10 of 10: DescribeMetricCategories.
  AWS: 400 with message '`maxResults` must be between 5 and 100.' (backticked member name is AWS's fixed text).
  Emulator: the canned sentence.  Fix: DescribeMetricCategories validation.
  Traces: ec2-describe-metric-categories-max-results-range#task#1

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 10 mismatch clusters). Representative: fixture ec2-security-group-vpc-associations-max-results-bounds step task#3 — expected Error.Code 'InvalidParameterValue', actual 'InvalidMaxResults' (status 400 on both). Nine further clusters carry nine distinct AWS messages against the same canned body; each is quoted in the description.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Send the named operation with the out-of-bound MaxResults from the cited step and compare $.Response.Errors.Error.Code/.Message with the recorded response.
