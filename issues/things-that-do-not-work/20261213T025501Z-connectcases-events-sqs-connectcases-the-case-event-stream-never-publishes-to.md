Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connectcases__events__sqs.case-comment-event-carries-comment-body-to-queue connectcases__events__sqs.case-comment-event-omits-body-until-content-included connectcases__events__sqs.case-update-event-carries-post-change-title-to-queue connectcases__events__sqs.case-update-refused-for-wrong-value-type-publishes-no-event-rejected
Issue-Key: connectcases__events__sqs.case-comment-event-carries-comment-body-to-queue|run#26|AssertionError|assert warm is not None, f"no RELATED_ITEM.CREATED event reached the queue; received {events!r}"
Issue-Key: connectcases__events__sqs.case-comment-event-omits-body-until-content-included|run#32|AssertionError|assert bare is not None, f"no RELATED_ITEM.CREATED event reached the queue; received {inbox!r}"
Issue-Key: connectcases__events__sqs.case-update-event-carries-post-change-title-to-queue|run#28|AssertionError|assert live is not None, f"no CASE.UPDATED event reached the queue; received {received!r}"
Issue-Key: connectcases__events__sqs.case-update-refused-for-wrong-value-type-publishes-no-event-rejected|run#29|AssertionError|assert arrival(text) is not None, f"no CASE.UPDATED event reached the queue; received {events!r}"
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.connectcases#AmazonConnectCases com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 4c93387a0b1084072c0255ca25b1225ad8c8a84d

# connectcases: the case event stream never publishes to EventBridge — no CASE.UPDATED or RELATED_ITEM.CREATED event is emitted after PutCaseEventConfiguration enables it

> _Note: this issue was identified against the code base at commit `4c93387a0b1084072c0255ca25b1225ad8c8a84d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutCaseEventConfiguration

## Description
Cause 1 of 1: Connect Cases accepts PutCaseEventConfiguration with eventBridge.enabled=true but never emits any case event stream event onto the EventBridge default bus, so no case mutation is observable downstream. Failing checks: connectcases__events__sqs.case-comment-event-carries-comment-body-to-queue, connectcases__events__sqs.case-comment-event-omits-body-until-content-included, connectcases__events__sqs.case-update-event-carries-post-change-title-to-queue, connectcases__events__sqs.case-update-refused-for-wrong-value-type-publishes-no-event-rejected.

AWS: PutCaseEventConfiguration takes a required `eventBridge` of shape EventBridgeConfiguration, whose required member `enabled` the model documents as "Indicates whether the to broadcast case event data to the customer", and whose `includedData` (EventIncludedData -> caseData: CaseEventIncludedData{fields, autoIncludeFields}, relatedItemData: RelatedItemEventIncludedData{includeContent}) the model documents as "Details of what case and related item data is published through the case event stream" (Smithy: com.amazonaws.connectcases#EventBridgeConfiguration, #EventIncludedData, #RelatedItemEventIncludedData, #CaseEventIncludedData; CaseEventIncludedData.autoIncludeFields cites https://docs.aws.amazon.com/connect/latest/adminguide/case-event-streams.html). With that configuration enabled, every case mutation — CreateCase/UpdateCase and CreateRelatedItem (Smithy: CreateRelatedItem POST /domains/{domainId}/cases/{caseId}/related-items/, returning relatedItemId and relatedItemArn) — is broadcast to the account's EventBridge default bus as an event with `source` = "aws.cases", `detail-type` = "Amazon Connect Cases Change", `resources` listing the domain ARN and, for a related-item event, the related item's ARN, and `detail.eventType` of "CASE.UPDATED" or "RELATED_ITEM.CREATED". For a related item the detail carries `detail.relatedItem` with `relatedItemType` in lower case ("comment" for the `Comment` type CreateRelatedItem takes), `caseId`, and — only when relatedItemData.includeContent is true — `comment.body`. Recorded behavior confirms these envelopes arrive on a rule filtered on source/detail-type/resources/detail.eventType and are delivered to its SQS target.

Emulator: zero events arrive. All four checks create the domain, enable the stream via PutCaseEventConfiguration, create an ENABLED EventBridge rule on {source: [aws.cases], detail-type: [Amazon Connect Cases Change], resources: [<domainArn>], detail: {eventType: [...]}} with a policy-granted SQS target (PutTargets returns FailedEntryCount 0), then mutate the case repeatedly. Every poll comes back empty: `AssertionError: no RELATED_ITEM.CREATED event reached the queue; received []` and `AssertionError: no CASE.UPDATED event reached the queue; received []` — the received list is literally empty, so nothing was published at all (not merely mis-shaped or mis-filtered). The warm-up loops (5 mutations, 70s each) rule out a convergence delay.

Why: a client that wires case automation off the Connect Cases event stream — the documented integration path — sees nothing. Rules, Lambda targets, SQS queues and step functions driven by CASE.UPDATED / RELATED_ITEM.CREATED never fire, and a negative test cannot distinguish "correctly withheld" from "never emitted", so suppression logic (relatedItemData.includeContent=false hiding the comment body, a refused UpdateCase publishing no event) silently appears to pass while the whole stream is dead.

Fix: the case event stream publisher in the connectcases service — the state/configuration that PutCaseEventConfiguration stores for a domain, and the emission hook on the case and related-item write paths (CreateCase/UpdateCase, CreateRelatedItem) that must put an event onto the EventBridge default bus. The publisher must build the aws.cases / "Amazon Connect Cases Change" envelope, set `resources` to the domain ARN plus the related item ARN for related-item events, set `detail.eventType`, and project `detail` according to the stored includedData (caseData.fields/autoIncludeFields for case events; relatedItemData.includeContent gating `relatedItem.comment.body`), using the lower-cased related item type.

Traces: the four behavioral checks listed above under the suite heading connectcases__events__sqs. No open issue covers this: the open connectcases issues are the SearchRelatedItems / UpdateField / TagResource scaffold stubs, the DeleteRelatedItem not-found message, and the cloudformation AWS::Cases::* resource-type issues — none of them concerns event stream emission. (A fifth connectcases check, case-comment-over-body-limit-rejected-publishes-no-event, is skipped here: the report marks it ALREADY FILED, blocked by the unimplemented SearchRelatedItems stub.)

## Evidence
Expected (AWS / recorded): after PutCaseEventConfiguration{eventBridge:{enabled:true, includedData:{relatedItemData:{includeContent:true}}}}, CreateRelatedItem(type="Comment", content.comment.body=<text>) publishes to the default bus an event with source="aws.cases", detail-type="Amazon Connect Cases Change", resources=[<domainArn>, <relatedItemArn>], detail.eventType="RELATED_ITEM.CREATED", detail.relatedItem.relatedItemType="comment", detail.relatedItem.caseId=<caseId>, detail.relatedItem.comment.body=<text>; and UpdateCase publishes detail.eventType="CASE.UPDATED" carrying the post-change field values. A rule matching source/detail-type/resources/detail.eventType delivers each to its SQS target.

Actual (emulator): the SQS target receives nothing across 5 warm-up mutations at 70s each plus a 120s graded wait.
  check case-comment-event-carries-comment-body-to-queue, line 185: AssertionError: no RELATED_ITEM.CREATED event reached the queue; received []
  check case-comment-event-omits-body-until-content-included, line 162: AssertionError: no RELATED_ITEM.CREATED event reached the queue; received []
  check case-update-event-carries-post-change-title-to-queue, line 185: AssertionError: no CASE.UPDATED event reached the queue; received []
  check case-update-refused-for-wrong-value-type-publishes-no-event-rejected, line 213: AssertionError: no CASE.UPDATED event reached the queue; received []
The empty `received []` list is the diagnostic: the bus saw no aws.cases event of any eventType, so emission is absent rather than mis-filtered. PutCaseEventConfiguration itself returns 200 and does not refuse the configuration.

## Steps to Reproduce
1. connectcases CreateDomain, poll GetDomain until domainStatus == "Active"; CreateTemplate(status="Active").
2. PutCaseEventConfiguration(domainId=<id>, eventBridge={"enabled": true, "includedData": {"relatedItemData": {"includeContent": true}}}) — returns 200.
3. sqs CreateQueue; read QueueArn via GetQueueAttributes; SetQueueAttributes with a Policy allowing sqs:SendMessage to Principal Service events.amazonaws.com conditioned on aws:SourceArn = the rule ARN.
4. events PutRule(State="ENABLED", EventPattern={"source":["aws.cases"],"detail-type":["Amazon Connect Cases Change"],"resources":[<domainArn>],"detail":{"eventType":["RELATED_ITEM.CREATED"]}}) then PutTargets with the queue ARN (FailedEntryCount comes back 0).
5. connectcases CreateCase, then CreateRelatedItem(type="Comment", content={"comment":{"body":"refund issued for order X","contentType":"Text/Plain"}}).
6. Long-poll ReceiveMessage on the queue. Expected: a RELATED_ITEM.CREATED event as above. Actual: no messages, for repeated comments over several minutes.
7. Repeat with detail.eventType "CASE.UPDATED" and an UpdateCase changing the title field: again no messages.
