Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one
Issue-Key: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one|_get_resources#14|Timeout|time.sleep(poll_s)
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: a32f948afc90d47aa7afdf32746503337ccc1e1b

# resourcegroupstaggingapi: GetResources never returns an SNS topic tagged at CreateTopic, so a TagFilters lookup by key/value yields nothing

> _Note: this issue was identified against the code base at commit `a32f948afc90d47aa7afdf32746503337ccc1e1b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResources

## Description
Cause 1 of 1: the Resource Groups Tagging API's GetResources does not report SNS topics as tagged resources, so a TagFilters query for the exact key/value a topic was created with returns an empty ResourceTagMappingList forever and the tag-inventory scenario never reaches a verdict (it is still polling when its deadline arrives). Failing check: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one.

AWS: Smithy (com.amazonaws.resourcegroupstaggingapi) GetResources — awsJson1.1 POST /GetResources, 200, output ResourceTagMappingList + PaginationToken, paginated (inputToken/outputToken PaginationToken, items ResourceTagMappingList, pageSize ResourcesPerPage); modeled errors are InvalidParameterException (400), PaginationTokenExpiredException (400), ThrottledException (400), InternalServiceException (500). GetResourcesInput.TagFilters is documented as "Specifies a list of TagFilters (keys and values) to restrict the output to only those resources that have tags with the specified keys and, if included, the specified values", and "If you specify a filter that contains more than one value for a key, the response returns resources that match any of the specified values for that key." An SNS topic carries tags (sns:CreateTopic accepts Tags, and sns:TagResource/UntagResource maintain them), so on AWS GetResources(TagFilters=[{Key: k, Values: [v]}]) returns a ResourceTagMapping whose ResourceARN is the topic ARN arn:aws:sns:<region>:<account>:<topic-name> together with its Tags; the same call with a value the topic was never tagged with returns a page that does not contain that ARN; and after sns:UntagResource removes the key, the key/value query stops returning the ARN.

Emulator: GetResources answers 200 with an empty ResourceTagMappingList (no page ever contains the topic ARN) for TagFilters=[{Key: <the key just used in CreateTopic Tags>, Values: [<that value>]}]. The check paginates GetResources in a loop for its whole budget and never sees the ARN, so the run ends with 'Check timed out after 60.0s' before the first assertion ("expected to include the topic") can be graded, and the two negative legs (a non-matching value, and the post-UntagResource disappearance) are never exercised at all. The call itself is not refused — no error code, no non-2xx — the inventory is simply empty, so the emulator's tagging API and SNS's tag store are not joined.

Why: a client that tags resources at creation and then discovers them account-wide through the Tagging API — the standard cost-allocation / inventory / tag-compliance path, and what `aws resourcegroupstaggingapi get-resources` and every tag-driven automation does — sees an empty inventory and concludes no tagged SNS topics exist. Worse, because an empty answer is indistinguishable from "no match", a tag-compliance sweep silently passes, and a tag-based cleanup job finds nothing to act on.

Fix: the GetResources handler of the resourcegroupstaggingapi service — its resource-inventory source must include SNS topics (and read their live tag set from SNS's tag state rather than a private copy), and its TagFilters evaluation must match a key with a listed value exactly, so an untagged key or a different value does not match. The ARN reported in ResourceTagMappingList.ResourceARN must be the topic's own ARN.

Traces: resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one.

## Evidence
Expected (AWS): after sns.CreateTopic(Name=<name>, Tags=[{Key: k, Value: v}]) -> TopicArn, a GetResources(TagFilters=[{Key: k, Values: [v]}]) pagination returns a ResourceTagMappingList containing {ResourceARN: <TopicArn>, Tags: [{Key: k, Value: v}]}; GetResources(TagFilters=[{Key: k, Values: [<other value>]}]) does not contain <TopicArn>; after sns.UntagResource(ResourceArn=<TopicArn>, TagKeys=[k]), GetResources(TagFilters=[{Key: k, Values: [v]}]) no longer contains <TopicArn>.

Actual (emulator): every GetResources page for TagFilters=[{Key: k, Values: [v]}] is empty — <TopicArn> never appears. The suite reports, under '### resourcegroupstaggingapi__sns', '[mismatch] resourcegroupstaggingapi__sns.get-resources-tag-filter-matches-an-sns-topic-by-value-not-a-different-one — Error: Check timed out after 60.0s', i.e. the positive assertion is never satisfied and the two negative legs are never reached. No error code and no non-2xx status is involved; the response is a well-formed but empty inventory.

## Steps to Reproduce
1. sns.create_topic(Name='<unique-topic-name>', Tags=[{'Key': '<unique-key>', 'Value': '<unique-value>'}]) and keep the returned TopicArn.
2. resourcegroupstaggingapi.get_paginator('get_resources').paginate(TagFilters=[{'Key': '<unique-key>', 'Values': ['<unique-value>']}]) and collect every page's ResourceTagMappingList[].ResourceARN. Expected: the set contains the TopicArn. Observed: the set is empty on every page, for as long as the caller keeps polling.
3. Repeat step 2 with Values=['<a-value-the-topic-was-never-tagged-with>']: expected a page set that does not contain the TopicArn.
4. sns.untag_resource(ResourceArn=<TopicArn>, TagKeys=['<unique-key>']), then repeat step 2: expected the TopicArn to be absent.
