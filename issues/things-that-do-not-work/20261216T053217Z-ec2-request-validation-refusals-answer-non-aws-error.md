Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-instance-type-offerings-max-results-out-of-range-rejected
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-instance-type-offerings-max-results-out-of-range-rejected ec2-asgssh-traj-key-pair-import-format-and-lookup-mistakes ec2-ipam-trajwire-create-vpc-parameter-mistakes ec2-vvd-traj-vpc-tag-spec-mistakes-and-filter-lookup ec2-ipam-trajwire-vpc-from-top-pool-then-child ec2-subnet-ipv6-cidr-associate-and-disassociate ec2-vpce-traj-endpoint-lookup-mistakes
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypeOfferings|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ImportKeyPair|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateVpc|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateVpc|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|AssociateSubnetCidrBlock|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateVpcEndpoint|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateVpcEndpoint|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7909e9ee003e5e76a1218050976e481c6d9394f8

# ec2 request-validation refusals answer non-AWS error codes and message templates (6 causes)

> _Note: this issue was identified against the code base at commit `7909e9ee003e5e76a1218050976e481c6d9394f8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpc

## Description
Six net-new replay clusters share one root cause: EC2 request validation in this emulator authors its own refusal text (and in three cases its own error code) instead of answering the code and message template AWS uses for that error class. The HTTP status is right in all six; the Code and/or Message element inside $.Response.Errors.Error is not. None of these six clusters is owned by an open issue and none is blocked by a stub. The open issue 20261208T104503Z-ec2-input-validation-refusals-carry-the-wrong-error.md describes the same general family but does not carry these clusters' replay keys, so it does not cover them.

Cause 1 of 6 - DescribeInstanceTypeOfferings, maxResults below the modeled floor (fixture ec2-instance-type-offerings-max-results-out-of-range-rejected, step task#1).
AWS: Smithy: DescribeInstanceTypeOfferings.MaxResults targets DITOMaxResults with @range min 5 max 1000. On a value outside that window AWS answers HTTP 400 with Code InvalidParameterValue and a message that states the whole permitted interval: fixed text "Value ( <value> ) for parameter maxResults is invalid. Expecting a value from ( <min> ) to  ( <max> )." (note the two spaces before the max group, which is AWS's own spacing); the variable parts are the value taken from the request and the two modeled bounds 5 and 1000.
Emulator: answers 400 but the message is "Value ( 4 ) for parameter maxResults is invalid. Expecting a value greater than or equal to 5." - a one-sided template that never names the ceiling.
Why: a client that parses the refusal to discover the legal page-size window reads only a floor and cannot learn the ceiling; a client asserting on AWS's message text does not match.
Fix: the DescribeInstanceTypeOfferings handler's MaxResults validation - emit the interval template for a @range violation rather than a one-sided bound message.
Traces: ec2-instance-type-offerings-max-results-out-of-range-rejected#task#1 (also task#2).

Cause 2 of 6 - ImportKeyPair with KeyName absent (fixture ec2-asgssh-traj-key-pair-import-format-and-lookup-mistakes, step task#5).
AWS: Smithy: ImportKeyPair.KeyName is @required (clientOptional) with ec2QueryName KeyName. For an absent required query parameter AWS answers 400 with the fixed text "The request must contain the parameter " followed by the modeled member name - here "KeyName".
Emulator: answers 400 but with "The request must include the KeyName parameter. Add the required parameter and retry the request." - emulator-authored prose, not AWS's template.
Why: a client or SDK test that matches EC2's uniform missing-parameter sentence to decide which member to supply does not match this wording.
Fix: the ImportKeyPair handler's required-member validation (and the shared missing-required-parameter message helper it uses).
Traces: ec2-asgssh-traj-key-pair-import-format-and-lookup-mistakes#task#5 (also task#6).

Cause 3 of 6 - CreateVpc with an out-of-range Ipv4NetmaskLength (fixture ec2-ipam-trajwire-create-vpc-parameter-mistakes, step task#12).
AWS: recorded behavior only - the model constrains no netmask length. The recorded response is HTTP 400, Code InvalidParameterValue, Message fixed text "Value (<value>) for parameter ipv4NetmaskLength is invalid" with the value taken from the request. AWS classifies this as a bad value for a named parameter, not as a CIDR-range fault.
Emulator: answers 400 with Code InvalidVpc.Range and Message "The CIDR '/8' is invalid." - it reclassifies a parameter-value fault as a VPC CIDR-range fault and re-renders the value as a CIDR fragment.
Why: InvalidVpc.Range and InvalidParameterValue are different branches in every client's error handling, and the message no longer names the parameter the caller must correct.
Fix: CreateVpc's input validation - keep the netmask-length check on the parameter-value path and name ipv4NetmaskLength in the message.
Traces: ec2-ipam-trajwire-create-vpc-parameter-mistakes#task#12 (also task#13 and ec2-vvd-traj-vpc-tag-spec-mistakes-and-filter-lookup#task#3).

Cause 4 of 6 - CreateVpc with both Ipv4NetmaskLength and CidrBlock (fixture ec2-ipam-trajwire-create-vpc-parameter-mistakes, step task#14).
AWS: recorded behavior only - HTTP 400 with the fixed sentence "The parameter 'ipv4NetmaskLength' may not be used in combination with 'cidrBlock'." The only variable parts are the two wire member names, which AWS quotes in their lowerCamel wire spelling.
Emulator: answers 400 with "The request cannot contain both CIDR and Netmask Length. Exactly one of them should be provided." - emulator-authored prose that names neither wire member.
Why: the caller cannot map the complaint back to the request members it sent, and message assertions fail.
Fix: CreateVpc's mutually-exclusive-parameter validation.
Traces: ec2-ipam-trajwire-create-vpc-parameter-mistakes#task#14 (also ec2-ipam-trajwire-vpc-from-top-pool-then-child#task#11).

Cause 5 of 6 - AssociateSubnetCidrBlock onto a CIDR already in use (fixture ec2-subnet-ipv6-cidr-associate-and-disassociate, step task#6).
AWS: recorded behavior only - HTTP 400 with the fixed text "The CIDR '<cidr>' conflicts with another subnet", the CIDR taken from the request. AWS uses the same address-family-neutral sentence for an IPv6 association.
Emulator: answers 400 but injects the family into the sentence: "The IPv6 CIDR '<cidr>' conflicts with another subnet".
Why: an exact-match assertion on AWS's conflict sentence fails even though the refusal is otherwise correct.
Fix: the AssociateSubnetCidrBlock handler's conflict message.
Traces: ec2-subnet-ipv6-cidr-associate-and-disassociate#task#6.

Cause 6 of 6 - CreateVpcEndpoint passing SubnetIds for a Gateway endpoint (fixture ec2-vpce-traj-endpoint-lookup-mistakes, step task#15).
AWS: recorded behavior only - HTTP 400 with Code InvalidParameter and the fixed sentence "Subnet IDs are only supported for Interface and GatewayLoadBalancer type VPC Endpoints." AWS states which endpoint types DO accept the member rather than which one does not.
Emulator: answers 400 with Code InvalidParameterCombination and "SubnetIds cannot be specified for a Gateway endpoint".
Why: the error code a client branches on is wrong, and the message omits the GatewayLoadBalancer case, so a caller cannot learn that the member is legal for that type.
Fix: CreateVpcEndpoint's VpcEndpointType/SubnetIds validation - classify as InvalidParameter and emit the permitted-types sentence.
Traces: ec2-vpce-traj-endpoint-lookup-mistakes#task#15 (also task#16, task#17).

## Evidence
All six clusters are mismatch verdicts from the simparity-wire-aws-v1 replay with owned_by empty and stub_path empty.

1) DescribeInstanceTypeOfferings - expected 400, got 400. $.Response.Errors.Error.Message: expected 'Value ( 4 ) for parameter maxResults is invalid. Expecting a value from ( 5 ) to  ( 1000 ).', got 'Value ( 4 ) for parameter maxResults is invalid. Expecting a value greater than or equal to 5.'

2) ImportKeyPair - expected 400, got 400. $.Response.Errors.Error.Message: expected 'The request must contain the parameter KeyName', got 'The request must include the KeyName parameter. Add the required parameter and retry the request.'

3) CreateVpc (netmask value) - expected 400, got 400. $.Response.Errors.Error.Code: expected 'InvalidParameterValue', got 'InvalidVpc.Range'. $.Response.Errors.Error.Message: expected 'Value (8) for parameter ipv4NetmaskLength is invalid', got "The CIDR '/8' is invalid."

4) CreateVpc (netmask + cidr) - expected 400, got 400. $.Response.Errors.Error.Message: expected "The parameter 'ipv4NetmaskLength' may not be used in combination with 'cidrBlock'.", got 'The request cannot contain both CIDR and Netmask Length. Exactly one of them should be provided.'

5) AssociateSubnetCidrBlock - expected 400, got 400. $.Response.Errors.Error.Message: expected "The CIDR '2600:1f00:0:9000::/56' conflicts with another subnet", got "The IPv6 CIDR '2600:1f00:0:9000::/56' conflicts with another subnet"

6) CreateVpcEndpoint - expected 400, got 400. $.Response.Errors.Error.Code: expected 'InvalidParameter', got 'InvalidParameterCombination'. $.Response.Errors.Error.Message: expected 'Subnet IDs are only supported for Interface and GatewayLoadBalancer type VPC Endpoints.', got 'SubnetIds cannot be specified for a Gateway endpoint'

Model citations: DescribeInstanceTypeOfferings.MaxResults -> DITOMaxResults @range {min:5,max:1000}; ImportKeyPair.KeyName @required, ec2QueryName KeyName (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json).

## Steps to Reproduce
1. git clone the project and boot the emulator built from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Re-replay the six bound steps: ec2-instance-type-offerings-max-results-out-of-range-rejected#task#1; ec2-asgssh-traj-key-pair-import-format-and-lookup-mistakes#task#5; ec2-ipam-trajwire-create-vpc-parameter-mistakes#task#12; ec2-ipam-trajwire-create-vpc-parameter-mistakes#task#14; ec2-subnet-ipv6-cidr-associate-and-disassociate#task#6; ec2-vpce-traj-endpoint-lookup-mistakes#task#15.
4. For each, compare $.Response.Errors.Error.Code and $.Response.Errors.Error.Message against the recorded response. All six still answer the emulator-authored code/message shown in the evidence.
