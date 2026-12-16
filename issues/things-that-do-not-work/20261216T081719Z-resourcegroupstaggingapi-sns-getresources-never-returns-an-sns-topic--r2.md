Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one
Issue-Key: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one|_get_resources#14|Timeout|time.sleep(poll_s)
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 1f5ab4e59a8989d7dbac808e1536533b7e40f3d3

# resourcegroupstaggingapi__sns: GetResources never returns an SNS topic matched by its own tag, so the tag-filter scenario reaches no verdict in its 60 s budget

> _Note: this issue was identified against the code base at commit `1f5ab4e59a8989d7dbac808e1536533b7e40f3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResources

## Description
Cause 1 of 1: GetResources with a TagFilters entry matching a tag an SNS topic was just created with returns no ResourceTagMappingList entry for that topic; the check polls GetResources for its whole 60 s budget and is killed with no verdict. Failing check: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one.

AWS: a resource tagged through its own service's tagging surface is discoverable through the Resource Groups Tagging API. CreateTopic(Name=N, Tags=[{Key:K, Value:V}]) makes the topic's ARN appear in GetResources(TagFilters=[{Key:K, Values:[V]}]).ResourceTagMappingList[].ResourceARN, and it does NOT appear for a value the topic was never tagged with; after UntagResource(ResourceArn=<topic>, TagKeys=[K]) it stops appearing. Smithy: GetResources input TagFilters (TagFilterList, @length 0..50), output ResourceTagMappingList, paginated (PaginationToken/ResourcesPerPage); the semantics of matching are recorded behavior only (reference: https://docs.aws.amazon.com/sns/latest/dg/sns-tags.html).

Emulator: the paginated GetResources call answers (no error is raised — the check loops on an empty result set, not on an exception) but never contains the tagged topic's ARN, so the poll loop runs to the end of its budget and the check is terminated: "Check timed out after 60.0s". The two later legs of the check (the non-matching value must NOT match, and the topic must disappear after UntagResource) are therefore never reached.

Why: a client using the tagging API as its cross-service inventory — cost allocation, tag-compliance sweeps, resource-group membership, bulk TagResources/UntagResources driven off GetResources — sees an empty estate. Tags written on SNS topics are invisible to tag-based discovery, so every such workflow silently finds nothing instead of finding the resource it just tagged.

Fix: the GetResources handler in the resourcegroupstaggingapi crate / the tag index it reads — SNS topic tags (written by CreateTopic's Tags and TagResource, removed by UntagResource) must be registered in the account-wide tag inventory GetResources answers from, and TagFilters must match on exact Key plus exact Value.

Traces: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one.

## Evidence
Check resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one — verdict: mismatch, "Error: Check timed out after 60.0s".

The check creates the topic with sns.create_topic(Name=name, Tags=[{"Key": key, "Value": value}]) and then calls _get_resources(rgta, key, value) with budget_s=60.0, poll_s=2.0. That helper paginates get_resources(TagFilters=[{"Key": key, "Values": [value]}]) and returns as soon as any ARN is collected; it only keeps polling while the result set is EMPTY. The check exhausting its 60 s budget inside that first loop shows GetResources returned an empty ResourceTagMappingList for the topic's own tag on every poll.

Expected (AWS): the first (or an early) poll returns a ResourceTagMappingList containing the topic ARN, the assertion `topic_arn in matching` passes, and the check goes on to verify a different tag value does not match and that UntagResource removes the match.
Actual (emulator): no poll ever returns the topic ARN; the check is killed at 60 s with no verdict.

## Steps to Reproduce
1. topic_arn = sns.create_topic(Name=<unique>, Tags=[{"Key": K, "Value": V}])["TopicArn"] with unique K and V.
2. Paginate resourcegroupstaggingapi.get_resources(TagFilters=[{"Key": K, "Values": [V]}]) and collect every ResourceTagMappingList[].ResourceARN.
3. Observe the collected set never contains topic_arn (it stays empty), however long it is polled.
4. (Unreached on the emulator) the same call for a value the topic was never tagged with must not contain topic_arn, and after sns.untag_resource(ResourceArn=topic_arn, TagKeys=[K]) the original filter must stop returning it.
