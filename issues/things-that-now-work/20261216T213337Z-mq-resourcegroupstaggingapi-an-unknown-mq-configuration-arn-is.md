Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mq__resourcegroupstaggingapi.tag-resources-unknown-configuration-rejected-beside-tagged-own-configuration mq__resourcegroupstaggingapi.configuration-tags-cross-between-mq-and-tagging-api-both-ways
Issue-Key: mq__resourcegroupstaggingapi.tag-resources-unknown-configuration-rejected-beside-tagged-own-configuration|run#13|AssertionError|assert set(failed) == {missing}, f"FailedResourcesMap keys {sorted(failed)!r}, expected the unknown ARN only"
Issue-Key: mq__resourcegroupstaggingapi.configuration-tags-cross-between-mq-and-tagging-api-both-ways|_until#11|Timeout|time.sleep(2.0)
Issue-Finder-Service: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Trace-Services: com.amazonaws.mq#mq com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Commit: f5b2b13e2ee51cd66d3e5b80b367ed1e0dfc83c1

# mq__resourcegroupstaggingapi: an unknown MQ configuration ARN is reported as tagged instead of failing per-resource, and the MQ/Tagging-API tag crossover never settles (2 causes)

> _Note: this issue was identified against the code base at commit `f5b2b13e2ee51cd66d3e5b80b367ed1e0dfc83c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResources

## Description
Two net-new causes in the Resource Groups Tagging API's handling of Amazon MQ configuration ARNs. MQ CreateConfiguration itself works (both checks create a configuration, get a c-<uuid> Id and a well-formed arn:<partition>:mq:<region>:<account>:configuration:<id>), so this is not a bootstrap gap.

Cause 1 of 2: a well-formed MQ configuration ARN that names no configuration is not reported in FailedResourcesMap.
AWS: Smithy (resourcegroupstaggingapi): TagResources answers 200 with FailedResourcesMap, a map ResourceARN -> FailureInfo{StatusCode:int, ErrorCode:ErrorCode, ErrorMessage}; ErrorCode is documented as "InternalServiceException, InvalidParameterException, and any valid error code returned by the Amazon Web Services service that hosts the resource that you want to tag". Recorded behavior: for a batch naming the caller's own configuration and a configuration ARN that was never created, AWS tags the real one and reports ONLY the unknown ARN, with the entry {StatusCode: 404, ErrorCode: "NotFoundException", ErrorMessage: "Resource was not found"} — status 404, the fixed code text "NotFoundException" and the fixed sentence "Resource was not found" (MQ's own refusal wording, which mq:ListTags on the same ARN also returns); the map key is the ARN from the request. The unknown ARN is never listed by a later GetResources tag query.
Emulator: the call returns 200 with FailedResourcesMap == {}. Replay: AssertionError: "FailedResourcesMap keys [], expected the unknown ARN only".
Why: the caller reads an empty failure map as "every ARN tagged", so a stale or mistyped configuration ARN silently reads as tagged and is never re-resolved or reported.
Fix: the resourcegroupstaggingapi TagResources handler's per-ARN dispatch for mq configuration ARNs — resolve the ARN against MQ's configuration state and turn a miss into the FailureInfo above instead of treating the ARN as applied.

Cause 2 of 2: the MQ <-> Tagging API tag crossover never reaches a verdict, so the whole scenario exhausts its 60 s budget.
AWS: recorded behavior only — a tag MQ writes at CreateConfiguration is listed by resourcegroupstaggingapi:GetResources under a TagFilters {Key,Values} query for that configuration's ARN with both of MQ's tags; a tag rgt:TagResources adds is then what mq:ListTags returns for the same ARN; an rgt:UntagResources removal likewise disappears from mq:ListTags and stops matching the GetResources query, while the key the Tagging API added keeps matching.
Emulator: the check times out after 60 s without reaching any of its assertions — some leg of that crossover never settles. Hypothesis: the first unmet wait is GetResources listing the MQ configuration under the tag MQ wrote (i.e. mq configurations are not in the tagging index at all), which would also explain Cause 1 — an ARN the index does not know cannot be refused per-resource either; the replay output records only the timeout, not which poll stalled.
Why: no MQ configuration can be found, tagged or untagged through the Tagging API in this emulator, so cost-allocation and inventory tooling that reaches MQ resources only through resourcegroupstaggingapi sees them as nonexistent, and a client waiting for a write to show through MQ's own ListTags waits forever.
Fix: the resourcegroupstaggingapi GetResources/TagResources/UntagResources state — the tagging index must cover mq:configuration resources and share one tag store with MQ's own CreateConfiguration/ListTags path, in both directions.

Note: the open issue "Implement mq CreateConfiguration: unimplemented scaffold stub" does not apply — CreateConfiguration answered both checks successfully; and no open mq issue mentions the Tagging API.

## Evidence
Cause 1 — expected (recorded AWS behavior): mq:CreateConfiguration(Name, EngineType=ACTIVEMQ, Tags={sim2real: <name>}) -> Arn; missing = same prefix + "c-<fresh uuid>"; rgt.tag_resources(ResourceARNList=[own, missing], Tags={batch: <name>}) -> 200 with FailedResourcesMap == {missing: {StatusCode: 404, ErrorCode: "NotFoundException", ErrorMessage: "Resource was not found"}}; mq:ListTags(own) then shows {sim2real, batch}; GetResources under batch=<name> lists own and not missing; mq:ListTags(missing) is refused NotFoundException / "Resource was not found".
Actual: 200 with FailedResourcesMap == {}.
  AssertionError: FailedResourcesMap keys [], expected the unknown ARN only

Cause 2 — expected: the crossover completes (MQ-written tags visible to GetResources; TagResources/UntagResources visible to mq:ListTags; the removed key stops matching while the added key keeps matching).
Actual: Error: Check timed out after 60.0s — no assertion in the check was reached.

(404, "NotFoundException" and "Resource was not found" are fixed text; the configuration id, ARN, name and tag values are values from the request and the emulator's state.)

## Steps to Reproduce
Cause 1:
1. mq:CreateConfiguration(Name=<unique>, EngineType=ACTIVEMQ, Tags={sim2real: <name>}); keep Arn and Id.
2. Build missing = "arn:<partition>:mq:<region>:<account>:configuration:c-<fresh uuid>".
3. resourcegroupstaggingapi:TagResources(ResourceARNList=[own arn, missing], Tags={batch: <name>}).
4. Inspect FailedResourcesMap: the emulator returns {}, AWS returns exactly {missing: {StatusCode: 404, ErrorCode: NotFoundException, ErrorMessage: "Resource was not found"}}.
Replay: mq__resourcegroupstaggingapi.tag-resources-unknown-configuration-rejected-beside-tagged-own-configuration

Cause 2:
1. mq:CreateConfiguration with Tags={sim2real: <name>, sim2real-probe: <name>}.
2. Poll resourcegroupstaggingapi:GetResources with TagFilters=[{Key: sim2real-probe, Values: [<name>]}] until the configuration ARN appears with both tags — this is where the emulator stops making progress.
3. Then rgt:TagResources(ResourceARNList=[arn], Tags={stage: blue}) and poll mq:ListTags(ResourceArn=arn) for the new tag; rgt:UntagResources the probe key and poll mq:ListTags and GetResources again.
Replay: mq__resourcegroupstaggingapi.configuration-tags-cross-between-mq-and-tagging-api-both-ways
