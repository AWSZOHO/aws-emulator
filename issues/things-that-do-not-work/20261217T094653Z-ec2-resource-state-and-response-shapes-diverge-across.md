Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-associate-vpc-ipv6-cidr-without-pool-missing-parameter
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-associate-vpc-ipv6-cidr-without-pool-missing-parameter ec2-asgssh-traj-key-pair-import-format-and-lookup-mistakes ec2-copy-volumes-client-token-replay-and-mismatch ec2-create-launch-template-placement-tenancy-outside-enum-stored ec2-launch-template-market-type-stored-verbatim ec2-coip-pool-page-size-bounds ec2-public-ipv4-pool-tag-add-overwrite-remove ec2-flex-cost-allocation-instance-policy-dimensions-count ec2-networking-flex-cost-allocation-policy-dimensions-limit
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeVpcs|2xx->2xx|$.DescribeVpcsResponse.vpcSet.item.ipv6CidrBlockAssociationSet
Issue-Key: ec2|AssociateVpcCidrBlock|2xx->2xx|$.AssociateVpcCidrBlockResponse.ipv6CidrBlockAssociation.networkBorderGroup
Issue-Key: ec2|DescribeVpcs|2xx->2xx|$.DescribeVpcsResponse.vpcSet.item.ipv6CidrBlockAssociationSet.item
Issue-Key: ec2|DescribeVpcs|2xx->2xx|$.DescribeVpcsResponse.vpcSet.item.ipv6CidrBlockAssociationSet.item.ipv6CidrBlockState.state
Issue-Key: ec2|ImportKeyPair|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeVolumeStatus|2xx->2xx|$
Issue-Key: ec2|DescribeVolumeStatus|2xx->2xx|$.DescribeVolumeStatusResponse.volumeStatusSet.item.initializationStatusDetails
Issue-Key: ec2|DescribeVolumeStatus|2xx->2xx|$.DescribeVolumeStatusResponse.volumeStatusSet.item.initializationStatusDetails.progress
Issue-Key: ec2|DescribeVolumeStatus|2xx->2xx|$.DescribeVolumeStatusResponse.volumeStatusSet.item.volumeStatus.details.item[*]
Issue-Key: ec2|CreateLaunchTemplate|2xx->4xx|$.CreateLaunchTemplateResponse
Issue-Key: ec2|CreateLaunchTemplate|2xx->4xx|status
Issue-Key: ec2|DescribeCoipPools|4xx->2xx|$.Response
Issue-Key: ec2|DescribeCoipPools|4xx->2xx|status
Issue-Key: ec2|CreateTags|2xx->4xx|$.CreateTagsResponse
Issue-Key: ec2|CreateTags|2xx->4xx|status
Issue-Key: ec2|DeleteTags|2xx->4xx|$.DeleteTagsResponse
Issue-Key: ec2|DeleteTags|2xx->4xx|status
Issue-Key: ec2|CreateNetworkingFlexCostAllocationPolicy|2xx->4xx|$.CreateNetworkingFlexCostAllocationPolicyResponse
Issue-Key: ec2|CreateNetworkingFlexCostAllocationPolicy|2xx->4xx|status
Issue-Related: 20261209T142827Z-ec2-responses-omit-modeled-members-and-return-non.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 resource state and response shapes diverge across VPC, volume and tag paths

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeVpcs

## Description
10 causes in state-keeping and response shaping. Generated ids, timestamps and hostnames are not requirements here; the presence/absence of members and of state entries is.

Cause 1 of 10: DescribeVpcs shows an IPv6 association the failed AssociateVpcCidrBlock should not have made.
  AWS: after a refused association (IPv6 CIDR without its pool) the VPC has no ipv6CidrBlockAssociationSet.
  Emulator: an association in state 'associating' with ipSource 'byoip' is present.
  Why: a refused mutation leaves state behind, so the retry collides with a phantom association.
  Fix: AssociateVpcCidrBlock must validate before mutating VPC state.
  Traces: ec2-associate-vpc-ipv6-cidr-without-pool-missing-parameter#task#3

Cause 2 of 10: AssociateVpcCidrBlock omits networkBorderGroup.
  AWS: ipv6CidrBlockAssociation.networkBorderGroup is the request's region/border group.
  Emulator: the member is absent.
  Fix: AssociateVpcCidrBlock serializer/state.
  Traces: ec2-associate-vpc-ipv6-cidr-without-pool-missing-parameter#task#4

Cause 3 of 10: DescribeVpcs never settles the Amazon-pool IPv6 association.
  AWS: one associated Amazon-pool association with ipv6Pool 'Amazon', networkBorderGroup set and state 'associated'.
  Emulator: two associations (the phantom byoip one from cause 1 plus the Amazon one) and no networkBorderGroup; the polled state never reaches 'associated' for the asserted item.
  Fix: the VPC CIDR-association state.
  Traces: ec2-associate-vpc-ipv6-cidr-without-pool-missing-parameter#task#5

Cause 4 of 10: ImportKeyPair missing-parameter message.
  AWS: 'PublicKeyMaterial cannot be null'.
  Emulator: 'The request must contain the parameter PublicKeyMaterial'.
  Fix: ImportKeyPair validation message.
  Traces: ec2-asgssh-traj-key-pair-import-format-and-lookup-mistakes#task#6

Cause 5 of 10: DescribeVolumeStatus omits volume-initialization facts.
  AWS: volumeStatus.details includes {name 'initialization-state', status 'completed'}, and the item carries initializationStatusDetails {initializationType 'volume-copy', progress '100'} and operator {managed 'false', hiddenByDefault 'false'}.
  Emulator: all three absent, so the fixture's poll for progress '100' never settles.
  Why: a client cannot tell when a copied volume is fully initialized.
  Fix: volume state and the DescribeVolumeStatus serializer.
  Traces: ec2-copy-volumes-client-token-replay-and-mismatch#task#5

Cause 6 of 10: CreateLaunchTemplate refuses a placement tenancy AWS stores verbatim.
  AWS: 200 — the launch template is created and the out-of-enum tenancy is stored as given (it is validated at launch, not at template creation).
  Emulator: 400, no CreateLaunchTemplateResponse.
  Why: templates that AWS accepts cannot be created.
  Fix: CreateLaunchTemplate validation (do not enforce launch-time enums at template creation).
  Traces: ec2-create-launch-template-placement-tenancy-outside-enum-stored#task#1

Cause 7 of 10: DescribeCoipPools does not enforce its page-size ceiling.
  AWS: 400 InvalidMaxResults, 'Value ( <value> ) for parameter maxResults is invalid. Expecting a value less than or equal to 255.'
  Emulator: 200 — the over-ceiling page size is accepted.
  Why: the opposite failure to the other page-size causes: an illegal request succeeds.
  Fix: DescribeCoipPools page-size validation.
  Traces: ec2-coip-pool-page-size-bounds#task#4

Cause 8 of 10: CreateTags refuses tagging a public-IPv4 pool.
  AWS: 200 with return 'true'.  Emulator: 400, no CreateTagsResponse.
  Why: the resource type is not accepted by the tag path, so the pool cannot be tagged or re-tagged.
  Fix: the CreateTags resource-type table.
  Traces: ec2-public-ipv4-pool-tag-add-overwrite-remove#task#3

Cause 9 of 10: DeleteTags refuses the same resource type.
  AWS: 200 with return 'true'.  Emulator: 400.
  Fix: the DeleteTags resource-type table.
  Traces: ec2-public-ipv4-pool-tag-add-overwrite-remove#task#7

Cause 10 of 10: CreateNetworkingFlexCostAllocationPolicy refuses a legal dimension list.
  AWS: 200 with createdAt, expectedEffectiveAt, fcaPolicyId and fcaPolicyArn.
  Emulator: 400, no response element.
  Fix: that operation's dimension-count validation.
  Traces: ec2-flex-cost-allocation-instance-policy-dimensions-count#task#3

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 10 mismatch clusters). Representative: fixture ec2-associate-vpc-ipv6-cidr-without-pool-missing-parameter step task#3 — expected $.DescribeVpcsResponse.vpcSet.item.ipv6CidrBlockAssociationSet = None; actual an association {ipv6CidrBlockState: {state: 'associating'}, ipSource: 'byoip'}. Also: AssociateVpcCidrBlock networkBorderGroup missing; DescribeVolumeStatus initializationStatusDetails/operator missing (poll exhausted at 180s); CreateTags/DeleteTags 400 vs 200; DescribeCoipPools 200 vs the recorded 400.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Run each cited step: associate an IPv6 CIDR without a pool then DescribeVpcs; copy a volume and poll DescribeVolumeStatus; CreateLaunchTemplate with an out-of-enum placement tenancy; CreateTags/DeleteTags on a public-IPv4 pool; DescribeCoipPools with MaxResults=256.
