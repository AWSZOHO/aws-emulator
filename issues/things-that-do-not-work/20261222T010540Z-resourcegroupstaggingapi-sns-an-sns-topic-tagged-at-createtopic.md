Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one
Issue-Key: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one|_get_resources#14|Timeout|time.sleep(poll_s)
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: bc2a4f074b9aa0e26399532c00cdab56600a3169

# resourcegroupstaggingapi__sns: an SNS topic tagged at CreateTopic is never returned by GetResources TagFilters

> _Note: this issue was identified against the code base at commit `bc2a4f074b9aa0e26399532c00cdab56600a3169`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResources

## Description
One net-new cause in the Resource Groups Tagging API's cross-service tag index, for SNS topic tags.

Cause 1 of 1: a tag applied to an SNS topic (through sns:CreateTopic's Tags, and equally through sns:TagResource) never becomes visible to rgt:GetResources, so a TagFilters query on that exact key/value returns nothing at all.

AWS: Smithy (com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126): GetResources takes TagFilters (TagFilterList, @length 0..50) and returns ResourceTagMappingList of ResourceTagMapping{ResourceARN, Tags, ComplianceDetails}; it is @paginated (PaginationToken/ResourceTagMappingList/ResourcesPerPage) and models InvalidParameterException, PaginationTokenExpiredException, ThrottledException (client, 400) and InternalServiceException (server, 500). Recorded behavior: after sns:CreateTopic(Name, Tags=[{Key: k, Value: v}]), a GetResources(TagFilters=[{Key: k, Values: [v]}]) query lists the topic's ARN in ResourceTagMappingList (eventually consistent — it appears within the poll budget); a query for the SAME key with a value the topic was never tagged with does NOT list it; and after sns:UntagResource(TagKeys=[k]) the topic stops matching the original key/value query. The topic is the resource whose tags are being indexed, so every one of those three answers is about the SNS tag store, not about an rgt write.

Emulator: the first of the three assertions never gets a chance to succeed — GetResources(TagFilters=[{Key: k, Values: [v]}]) returns an empty ResourceTagMappingList on every page, repeatedly, for the full 60 s poll budget, so the check is killed by the harness: "Check timed out after 60.0s". No paginated page ever contains the topic ARN. (The negative-value and post-UntagResource legs are consequently unreached, so they are not separately evidenced here; the fix must satisfy all three.)

Why: GetResources is the only account-wide tag inventory API. A client that tags SNS topics at creation and then audits, bills, or authorizes on tags (cost allocation reports, tag-policy compliance sweeps, "find everything tagged owner=X" tooling, IaC drift detection) sees the topic as untagged and therefore invisible, while sns:ListTagsForResource reports the tag — the two views disagree permanently. Because the emulator answers 200 with an empty list rather than an error, the client cannot tell "no such resource" from "index not populated" and silently under-reports.

Fix: the resourcegroupstaggingapi GetResources handler and the tag state it reads — SNS topic tags written by sns:CreateTopic(Tags)/sns:TagResource must land in (or be read from) the same store GetResources queries, and removal by sns:UntagResource must retract the match. Note the open issue 20261216T213337Z-resourcegroupstaggingapi-a-de-tagged-resource-is-dropped-from.md covers the opposite direction for other services (an rgt:TagResources write not reaching apigatewayv2/MediaConvert native tags, plus the de-tagged-resource and ResourceARNList message causes); it does not cover SNS topic tags being absent from GetResources, so this is net-new.

Traces: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one

## Evidence
Cause 1 — expected: sns:CreateTopic(Name=<unique topic>, Tags=[{Key: <unique key>, Value: <unique value>}]) returns a TopicArn; polling rgt:GetResources(TagFilters=[{Key: <unique key>, Values: [<unique value>]}]) through the get_resources paginator yields a ResourceTagMappingList whose ResourceARN set CONTAINS that TopicArn. Then GetResources with the same key and a different, never-applied value does NOT contain it, and after sns:UntagResource(ResourceArn=TopicArn, TagKeys=[<unique key>]) the original key/value query no longer contains it.
Actual: every paginated GetResources call for the matching key/value returns an empty ResourceTagMappingList; the harness polls (poll_s=2.0, budget_s=60.0) until the 60 s check budget is exhausted.
  Error: Check timed out after 60.0s
(The topic name, key and value are per-run unique names and are not part of the requirement; the requirement is that whatever tag SNS recorded is matchable by TagFilters.)

## Steps to Reproduce
1. sns:CreateTopic(Name=<unique topic name>, Tags=[{Key: <unique key>, Value: <unique value>}]) and read TopicArn.
2. Page rgt:GetResources(TagFilters=[{Key: <unique key>, Values: [<unique value>]}]) with the get_resources paginator and collect every ResourceTagMappingList[].ResourceARN; AWS eventually includes TopicArn, the emulator returns an empty list forever.
3. Page rgt:GetResources(TagFilters=[{Key: <unique key>, Values: [<a different, never-applied value>]}]) — TopicArn must be absent.
4. sns:UntagResource(ResourceArn=TopicArn, TagKeys=[<unique key>]), then repeat step 2 — TopicArn must now be absent.
Replay: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one
