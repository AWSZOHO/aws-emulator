Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__resourcegroupstaggingapi.tag-resources-past-a-vpc-fifty-tag-limit-rejected-per-resource ec2__resourcegroupstaggingapi.tag-resources-past-fifty-tags-on-security-group-rejected
Issue-Key: ec2__resourcegroupstaggingapi.tag-resources-past-a-vpc-fifty-tag-limit-rejected-per-resource|run#16|AssertionError|assert detail.get("ErrorCode") == "TagLimitExceeded", (
Issue-Key: ec2__resourcegroupstaggingapi.tag-resources-past-fifty-tags-on-security-group-rejected|run#22|AssertionError|assert refusals and all(r == expected_refusal for r in refusals), (
Issue-Finder-Service: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Commit: f5b2b13e2ee51cd66d3e5b80b367ed1e0dfc83c1

# ec2__resourcegroupstaggingapi: the per-resource tag-limit refusal carries ErrorCode InvalidParameterException and an emulator-authored message instead of EC2's TagLimitExceeded sentence

> _Note: this issue was identified against the code base at commit `f5b2b13e2ee51cd66d3e5b80b367ed1e0dfc83c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResources

## Description
Cause 1 of 1: when a TagResources batch would push an EC2 resource past EC2's 50-user-tag limit, the emulator correctly refuses that ARN alone and keeps the resource's tags unchanged, but the FailureInfo it reports is not the one EC2 returns on the tagging path.

AWS: Smithy (resourcegroupstaggingapi): TagResources answers 200 with FailedResourcesMap, a map ResourceARN -> FailureInfo{StatusCode:int, ErrorCode:ErrorCode, ErrorMessage}; FailureInfo.ErrorCode is documented as "InternalServiceException, InvalidParameterException, and any valid error code returned by the Amazon Web Services service that hosts the resource that you want to tag", i.e. the hosting service's own code. Recorded behavior: for an EC2 resource (VPC or security group) whose resultant tag set would exceed EC2's limit of 50 user tags, the entry is {StatusCode: 400, ErrorCode: "TagLimitExceeded", ErrorMessage: "The resultant tag set must not have more than 50 user tags."}. Fixed text: the code "TagLimitExceeded", status 400, and the sentence "The resultant tag set must not have more than <limit> user tags." — the only variable part is the limit (50 for EC2); the message names neither the ARN nor the requested count. The same entry is returned for every refused batch, whatever its size, and once a tag is freed the same request succeeds.

Emulator: the entry is {StatusCode: 400, ErrorCode: "InvalidParameterException", ErrorMessage: "<arn> would hold <n> tags; each resource can have up to 50 tags"} — a generic code and a message of the emulator's own wording that embeds the ARN and the would-be count. Replay on a VPC at the limit: AssertionError: "the per-resource ErrorCode was 'InvalidParameterException', expected TagLimitExceeded". Replay on a security group, over six successively halved batches: every refusal was {'StatusCode': 400, 'ErrorCode': 'InvalidParameterException', 'ErrorMessage': 'arn:...:security-group/sg-... would hold 66 tags; each resource can have up to 50 tags'} (then 58, 54, 52, 51 tags) where AWS returns the one fixed TagLimitExceeded sentence each time. The 50-tag ceiling itself IS enforced, and the partial-batch semantics are right — only the code and the message diverge.

Why: FailureInfo.ErrorCode is the only machine-readable discriminator inside a 200 batch. A client branches on "TagLimitExceeded" to free a tag and retry, and treats the generic "InvalidParameterException" as a malformed request that retrying cannot help — so a recoverable quota failure is reported to the operator as a bug in the request. Clients and log scrapers that match on the documented sentence also see no match, and the emulator's message leaks a per-request count AWS never puts there.

Fix: the per-resource failure mapping in the resourcegroupstaggingapi TagResources handler (and UntagResources, which shares it) — where an EC2 tag-limit refusal becomes a FailedResourcesMap FailureInfo, emit ErrorCode "TagLimitExceeded" with StatusCode 400 and the message "The resultant tag set must not have more than 50 user tags." rather than the generic InvalidParameterException and a locally composed sentence.

Note: the two open ec2__resourcegroupstaggingapi issues (20261208T084530Z-… and 20261214T122128Z-…) both concern the code reported for an ABSENT EC2 VPC (InvalidID vs InvalidVpcID.NotFound); neither covers the tag-limit refusal, which is a different per-resource code path.

Traces: ec2__resourcegroupstaggingapi.tag-resources-past-a-vpc-fifty-tag-limit-rejected-per-resource, ec2__resourcegroupstaggingapi.tag-resources-past-fifty-tags-on-security-group-rejected.

## Evidence
Expected (recorded AWS behavior), VPC at the limit: rgt.tag_resources(ResourceARNList=[<vpc at 50 tags>, <vpc with room>], Tags={"limit-probe": "one-more"}) -> 200; FailedResourcesMap keyed by the full VPC alone with {StatusCode: 400, ErrorCode: "TagLimitExceeded", ErrorMessage: "The resultant tag set must not have more than 50 user tags."}; the roomy VPC is tagged; after ec2:DeleteTags frees one key the same call succeeds.
Actual: FailedResourcesMap is keyed correctly and the tags are untouched, but the entry is {StatusCode: 400, ErrorCode: "InvalidParameterException", ErrorMessage: "<arn> would hold <n> tags; each resource can have up to 50 tags"}.
  AssertionError: the per-resource ErrorCode was 'InvalidParameterException', expected TagLimitExceeded

Expected, security group probed with halving batches: every refusal entry identical to {StatusCode: 400, ErrorCode: "TagLimitExceeded", ErrorMessage: "The resultant tag set must not have more than 50 user tags."}.
Actual (six refusals, all with the generic code and a per-request count):
  [{'StatusCode': 400, 'ErrorCode': 'InvalidParameterException', 'ErrorMessage': 'arn:aws:ec2:<region>:<account>:security-group/<sg-id> would hold 66 tags; each resource can have up to 50 tags'}, … 58 …, … 54 …, … 52 …, … 51 tags …]

Fixed text: "TagLimitExceeded", 400, and "The resultant tag set must not have more than <limit> user tags."; the only variable is the limit (50). The ARN, sg id, region, account and tag counts in the emulator's message are per-request values AWS does not include at all.

## Steps to Reproduce
VPC path:
1. ec2:CreateVpc with 50 create-time tags (the full VPC) and a second VPC with none (the roomy one).
2. resourcegroupstaggingapi:TagResources(ResourceARNList=[arn of full vpc, arn of roomy vpc], Tags={limit-probe: one-more}).
3. Read FailedResourcesMap[arn of full vpc]: emulator gives ErrorCode InvalidParameterException with its own sentence; AWS gives TagLimitExceeded / "The resultant tag set must not have more than 50 user tags."
Replay: ec2__resourcegroupstaggingapi.tag-resources-past-a-vpc-fifty-tag-limit-rejected-per-resource

Security-group path:
1. ec2:CreateVpc, then ec2:CreateSecurityGroup in it with 2 create-time tags.
2. Call TagResources on the group's ARN with batches of 32, then halving after each refusal, until a single extra tag is refused.
3. Every refusal entry should be the identical TagLimitExceeded FailureInfo above; the emulator returns InvalidParameterException with a count-bearing message per batch.
Replay: ec2__resourcegroupstaggingapi.tag-resources-past-fifty-tags-on-security-group-rejected
