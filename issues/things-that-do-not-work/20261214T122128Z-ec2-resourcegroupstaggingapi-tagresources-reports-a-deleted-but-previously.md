Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__resourcegroupstaggingapi.tag-resources-nonexistent-vpc-rejected-per-resource
Issue-Key: ec2__resourcegroupstaggingapi.tag-resources-nonexistent-vpc-rejected-per-resource|run#15|AssertionError|assert detail["ErrorCode"] == "InvalidVpcID.NotFound", (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Commit: 2a167f49c08d31703aa77bef30473ba9514a7f78

# ec2__resourcegroupstaggingapi: TagResources reports a deleted-but-previously-existing EC2 VPC in FailedResourcesMap with the generic InvalidID instead of EC2's InvalidVpcID.NotFound

> _Note: this issue was identified against the code base at commit `2a167f49c08d31703aa77bef30473ba9514a7f78`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResources

## Description
Cause 1 of 1: the Resource Groups Tagging API collapses two distinct EC2 refusals into one per-resource code — it answers the generic ID-format code InvalidID for an id that EC2 once issued and has since deleted, where EC2's tagging path answers its own not-found code with a not-found message.

AWS: Smithy (com.amazonaws.resourcegroupstaggingapi): TagResources answers 200 with FailedResourcesMap, a map of ResourceARN -> FailureInfo{StatusCode:Integer, ErrorCode:ErrorCode, ErrorMessage:ErrorMessage}. FailureInfo.ErrorCode is documented as "the code of the common error. Valid values include InternalServiceException, InvalidParameterException, and any valid error code returned by the Amazon Web Services service that hosts the resource that you want to tag" — i.e. the hosting service's own per-resource code, and the modelled enum itself carries only InternalServiceException and InvalidParameterException, so the EC2 code is passed through verbatim. Recorded behavior: for a batch naming one live VPC ARN and one ARN whose vpc id EC2 really issued and then deleted, AWS answers 200, tags the live resource, keys FailedResourcesMap by exactly the absent ARN, and that entry carries StatusCode 400, ErrorCode 'InvalidVpcID.NotFound' and ErrorMessage "The vpc ID '<vpc-id>' does not exist". The fixed text of the message is "The vpc ID '" ... "' does not exist"; the vpc id inside it is the value from the request. This is distinct from a well-formed id EC2 never issued, which fails EC2's own ID-format validation with the generic 'InvalidID' — the two cases are different refusals with different codes, and an open issue 20261208T084530Z-ec2-resourcegroupstaggingapi-tagresources-untagresources-report-an-absent-ec2.md covers the never-issued arm only (its check now passes, and this one does not).

Emulator: the batch is partially applied as AWS does and FailedResourcesMap is keyed by exactly the absent ARN, but the FailureInfo for an id EC2 issued and then deleted carries ErrorCode 'InvalidID' instead of 'InvalidVpcID.NotFound'. Replay: AssertionError: the per-resource ErrorCode for an absent VPC was 'InvalidID', expected EC2's own InvalidVpcID.NotFound.

Why: FailureInfo.ErrorCode is the only machine-readable discriminator inside a 200 batch response. A client branches on it to tell a resource that never existed (a caller bug in ARN construction — do not retry, do not re-resolve) from a resource that has been deleted since the inventory was taken (re-resolve the ARN, drop it from the batch and continue). Collapsing the deleted case onto InvalidID makes a routine deleted-resource race look like a malformed ARN, so tag-reconciliation jobs report a permanent client error instead of converging, and the accompanying not-found message a human operator would read is lost.

Fix: the per-resource failure mapping in the resourcegroupstaggingapi TagResources handler — where the hosting service's refusal is turned into a FailedResourcesMap FailureInfo — must preserve EC2's distinction between a never-issued id (InvalidID) and a deleted id (InvalidVpcID.NotFound, StatusCode 400, message "The vpc ID '<vpc-id>' does not exist") rather than normalising both onto one code. The same mapping is shared with UntagResources.

Traces: ec2__resourcegroupstaggingapi.tag-resources-nonexistent-vpc-rejected-per-resource.

## Evidence
Expected (recorded AWS behavior): rgt.tag_resources(ResourceARNList=[<live vpc arn>, <deleted vpc arn>], Tags={<key>: 'partial'}) -> 200; FailedResourcesMap keyed by exactly the deleted ARN; that entry's FailureInfo.ErrorCode == 'InvalidVpcID.NotFound', StatusCode == 400, ErrorMessage == "The vpc ID '<vpc-id>' does not exist"; the live VPC is tagged.

Actual: FailedResourcesMap is keyed by exactly the deleted ARN (correct) but its FailureInfo.ErrorCode is 'InvalidID'.
  AssertionError: the per-resource ErrorCode for an absent VPC was 'InvalidID', expected EC2's own InvalidVpcID.NotFound

Fixed text vs values: 'InvalidVpcID.NotFound' and the message frame "The vpc ID '" ... "' does not exist" are fixed; the vpc id and the ARN in the entry are taken from the request. Note the complementary arm — a well-formed id EC2 never issued — correctly yields 'InvalidID', so the emulator answers one code for both cases.

## Steps to Reproduce
1. ec2:CreateVpc with CidrBlock 10.81.0.0/16 and a Name tag; build its ARN arn:aws:ec2:<region>:<account>:vpc/<vpc-id> (the live resource).
2. ec2:CreateVpc a second VPC (e.g. CidrBlock 10.83.0.0/16), then ec2:DeleteVpc it immediately; build the ARN of that now-deleted id (the absent resource). Using an id EC2 really issued is what separates this from a never-issued id.
3. Call resourcegroupstaggingapi:TagResources with ResourceARNList=[live arn, deleted arn] and one tag.
4. Assert 200 and inspect FailedResourcesMap[deleted arn]: AWS returns ErrorCode 'InvalidVpcID.NotFound', StatusCode 400 and ErrorMessage "The vpc ID '<vpc-id>' does not exist"; the emulator returns ErrorCode 'InvalidID'.
5. Confirm the live VPC still received the tag via ec2:DescribeTags filtered on resource-id. Repeat with UntagResources and TagKeys, which shares the mapping.
Replay: behavioral check ec2__resourcegroupstaggingapi.tag-resources-nonexistent-vpc-rejected-per-resource.
