Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__resourcegroupstaggingapi.tag-resources-absent-alarm-rejected-beside-live-alarm cloudwatch__resourcegroupstaggingapi.tag-resources-alarm-at-tag-ceiling-rejected-for-that-arn-only
Issue-Key: cloudwatch__resourcegroupstaggingapi.tag-resources-absent-alarm-rejected-beside-live-alarm|run#16|AssertionError|assert set(failed) == {ghost_arn}, (
Issue-Key: cloudwatch__resourcegroupstaggingapi.tag-resources-alarm-at-tag-ceiling-rejected-for-that-arn-only|run#10|AssertionError|assert set(failed) == {full_arn}, (
Issue-Finder-Service: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Commit: f5b2b13e2ee51cd66d3e5b80b367ed1e0dfc83c1

# cloudwatch__resourcegroupstaggingapi: TagResources reports an empty FailedResourcesMap for CloudWatch alarm ARNs that must fail per-resource — absent alarm and alarm at the 50-tag ceiling (2 causes)

> _Note: this issue was identified against the code base at commit `f5b2b13e2ee51cd66d3e5b80b367ed1e0dfc83c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResources

## Description
Two net-new causes, both in the Resource Groups Tagging API's per-ARN dispatch to CloudWatch: a TagResources batch that names a CloudWatch alarm ARN CloudWatch itself would refuse is answered as a complete success, with no entry at all in FailedResourcesMap.

Cause 1 of 2: a well-formed CloudWatch alarm ARN naming an alarm that was never created is not reported in FailedResourcesMap.
AWS: Smithy (resourcegroupstaggingapi): TagResources answers 200 with FailedResourcesMap, a map ResourceARN -> FailureInfo{StatusCode:int, ErrorCode:ErrorCode, ErrorMessage}. FailureInfo.ErrorCode is documented as "InternalServiceException, InvalidParameterException, and any valid error code returned by the Amazon Web Services service that hosts the resource that you want to tag" — i.e. the hosting service's own per-resource code. Recorded behavior: for a batch naming one live alarm ARN and one alarm ARN in the same account/region/partition that names no alarm, AWS tags the live alarm and reports ONLY the absent ARN, with the entry {StatusCode: 404, ErrorCode: "ResourceNotFoundException"} — the status 404 and the fixed code text "ResourceNotFoundException", and no ErrorMessage member at all; the map key is the ARN taken from the request. No alarm comes into being under the absent name, and CloudWatch's own ListTagsForResource for that ARN is refused with code ResourceNotFoundException and an empty message.
Emulator: the call returns 200 with FailedResourcesMap == {} — zero ARNs, the absent alarm not among them. Replay: AssertionError: "FailedResourcesMap names 0 ARN(s); the absent alarm listed: False".
Why: FailedResourcesMap is the only per-resource verdict a caller gets inside a 200 batch. A client that tags a list of alarm ARNs and finds the map empty concludes every ARN was tagged; a typo'd or already-deleted alarm then silently reads as tagged, and the client never re-resolves the ARN or reports the failure.
Fix: the resourcegroupstaggingapi TagResources handler's per-ARN dispatch — an alarm ARN must be resolved against CloudWatch's alarm state and, when it resolves to nothing, converted into a FailureInfo entry instead of being treated as applied (and never as an implicit alarm create).
Traces: cloudwatch__resourcegroupstaggingapi.tag-resources-absent-alarm-rejected-beside-live-alarm.

Cause 2 of 2: an alarm already holding CloudWatch's maximum of 50 tags accepts a new key through TagResources instead of being refused for that ARN alone.
AWS: same FailureInfo contract as above; CloudWatch caps a resource at 50 user tags. Recorded behavior: for a batch naming an alarm holding 50 tags and a sibling alarm with room, adding a key the full alarm does not already hold tags the sibling and reports only the full alarm, with the entry {StatusCode: 400, ErrorCode: "InvalidParameterValue"} — status 400 and the fixed code text "InvalidParameterValue", with no ErrorMessage member; the key is the full alarm's ARN from the request. The refused alarm's tag set is unchanged (the new key never appears, then or later), and REPLACING the value of a key the alarm already holds is accepted, because it does not raise the tag count.
Emulator: FailedResourcesMap == {} — the full alarm is not listed. Replay: AssertionError: "FailedResourcesMap names 0 ARN(s); the full alarm listed: False".
Why: the ceiling is a real quota a client is expected to discover from this per-resource failure. With no failure reported, a client believes a 51st tag landed; any later read of the alarm's tags disagrees with what the client recorded, and a tag it relies on for cost allocation or access control is simply absent.
Fix: the resourcegroupstaggingapi TagResources handler's per-ARN validation for CloudWatch alarms — compute the resultant tag set per ARN, refuse that ARN alone when it would exceed 50 user tags (an overwrite of an existing key is not an increase), and leave that resource's stored tags untouched.
Note: no open issue names cloudwatch__resourcegroupstaggingapi; the two open ec2__resourcegroupstaggingapi issues concern EC2 per-resource error codes, not CloudWatch, and do not cover these.

## Evidence
Cause 1 — expected (recorded AWS behavior): rgt.tag_resources(ResourceARNList=[<live alarm arn>, <arn of an alarm never created>], Tags={"team": "ledger"}) -> 200 with FailedResourcesMap == {<absent arn>: {"StatusCode": 404, "ErrorCode": "ResourceNotFoundException"}}; the live alarm then reads back its create-time tag plus team=ledger; DescribeAlarms for the absent name returns []; cloudwatch.ListTagsForResource(<absent arn>) is refused ResourceNotFoundException with an empty message.
Actual: 200 with FailedResourcesMap == {}.
  AssertionError: FailedResourcesMap names 0 ARN(s); the absent alarm listed: False

Cause 2 — expected (recorded AWS behavior): with alarm A holding 50 tags and alarm B holding 1, rgt.tag_resources(ResourceARNList=[A, B], Tags={"overflow": "yes"}) -> 200 with FailedResourcesMap == {A: {"StatusCode": 400, "ErrorCode": "InvalidParameterValue"}}; B gains overflow=yes; A's 50 tags are unchanged; a follow-up TagResources on A overwriting an existing key returns FailedResourcesMap == {}.
Actual: 200 with FailedResourcesMap == {}; A is not listed.
  AssertionError: FailedResourcesMap names 0 ARN(s); the full alarm listed: False

(404/"ResourceNotFoundException" and 400/"InvalidParameterValue" are the fixed parts; the ARNs, alarm names and tag keys are values from the request and from the emulator's state.)

## Steps to Reproduce
Cause 1:
1. cloudwatch:PutMetricAlarm for a no-action metric alarm with Tags=[{sim2real: <check>}]; read its AlarmArn from DescribeAlarms.
2. Build a second alarm ARN in the same partition/region/account for a name that was never created.
3. resourcegroupstaggingapi:TagResources(ResourceARNList=[live arn, absent arn], Tags={team: ledger}).
4. Inspect FailedResourcesMap: the emulator returns {}, AWS returns exactly {absent arn: {StatusCode: 404, ErrorCode: ResourceNotFoundException}}.
Replay: cloudwatch__resourcegroupstaggingapi.tag-resources-absent-alarm-rejected-beside-live-alarm

Cause 2:
1. PutMetricAlarm for alarm A with 50 tags (1 marker + 49 slot tags) and alarm B with 1 tag; confirm via cloudwatch:ListTagsForResource that A reads back 50 tags.
2. resourcegroupstaggingapi:TagResources(ResourceARNList=[A arn, B arn], Tags={overflow: yes}).
3. Inspect FailedResourcesMap: the emulator returns {}, AWS returns exactly {A arn: {StatusCode: 400, ErrorCode: InvalidParameterValue}} and leaves A's tags unchanged.
4. TagResources(ResourceARNList=[A arn], Tags={<an existing key>: replaced}) must still succeed with FailedResourcesMap == {}.
Replay: cloudwatch__resourcegroupstaggingapi.tag-resources-alarm-at-tag-ceiling-rejected-for-that-arn-only
