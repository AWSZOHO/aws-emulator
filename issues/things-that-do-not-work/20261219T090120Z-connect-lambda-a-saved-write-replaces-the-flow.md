Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect__lambda.saved-alias-reads-the-draft-function-while-default-read-keeps-the-published-one
Issue-Key: connect__lambda.saved-alias-reads-the-draft-function-while-default-read-keeps-the-published-one|_read_until#18|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 5bc67fd9ecf25f33e156697ce783b78cfcdf5c84

# connect__lambda: a $SAVED write replaces the flow's PUBLISHED content, so the default DescribeContactFlow read serves the unpublished draft (1 cause)

> _Note: this issue was identified against the code base at commit `5bc67fd9ecf25f33e156697ce783b78cfcdf5c84`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateContactFlowContent

## Description
Cause 1 of 1: Amazon Connect keeps TWO contents for a published flow — the published content and the saved (draft) content — and the `:$SAVED` qualifier on a ContactFlowId addresses the draft. The emulator stores exactly one content per flow and resolves `{id}:$SAVED` to that same record, so a write through the alias overwrites the published content and an unqualified read immediately serves the draft. Failing check: connect__lambda.saved-alias-reads-the-draft-function-while-default-read-keeps-the-published-one.

AWS: Smithy doc for DescribeContactFlow — "Use the $SAVED alias in the request to describe the SAVED content of a Flow. For example, arn:aws:.../contact-flow/{id}:$SAVED. After a flow is published, $SAVED needs to be supplied to view saved content that has not been published." UpdateContactFlowContent carries the same note. So on a flow created with Status=PUBLISHED: (a) UpdateContactFlowContent(ContactFlowId="{id}:$SAVED", Content=draft) stores a draft and leaves the published content untouched; (b) DescribeContactFlow(ContactFlowId="{id}:$SAVED") returns the draft content, DescribeContactFlow(ContactFlowId="{id}") still returns the previously published content, both with the SAME ContactFlow.Id and both with Status="PUBLISHED" (a newer unpublished draft does not move a published flow back to SAVED); (c) a later UpdateContactFlowContent on the BARE id publishes, after which the default read returns the formerly-draft content. The model's ContactFlowStatus also states "The PUBLISHED status will initiate validation on the content. SAVED does not initiate validation of the content", i.e. a $SAVED write is not content-validated while a publishing write is.

Emulator: there is one `content` per flow and no draft at all. `contact_flow_for_label`/`contact_flow_for_label_mut` strip the `:$SAVED` qualifier and return the same record for the bare id and the alias, and UpdateContactFlowContent assigns `flow.content = input.content` unconditionally. Consequently the write through `{id}:$SAVED` mutates the PUBLISHED content: the subsequent default DescribeContactFlow(ContactFlowId="{id}") returns the draft document (the flow's InvokeLambdaFunction action already naming the draft function ARN) instead of the published one. The check polls the default read for the published function ARN, never observes it again, and is killed at the harness budget — reported as "Check timed out after 60.0s" rather than an assertion, because the condition the poll waits for can never become true against this state model. The $SAVED write is also validated with the PUBLISHED content rule (the handler branches on the flow's stored status, not on whether the request addressed the draft), so a draft AWS accepts without validation can be refused here with InvalidContactFlowException.

Why: a client that edits a flow's draft through the documented $SAVED alias — the whole point of the alias, and what the Connect console and every flow-authoring pipeline does — silently publishes that draft to live traffic in the emulator. Callers lose the ability to stage a change and to compare draft vs published content, and any flow that routes to a different Lambda function, queue or prompt in its draft takes effect immediately instead of on publish. A client that reads the default content to confirm "what callers are hitting right now" gets the unpublished draft, and a read-back loop that waits for the published content to stay put hangs forever.

Fix: the flow record's state plus the two handlers that address it — the ContactFlowRecord in the Connect state needs a saved/draft content distinct from the published content (with the checksum projected off whichever content the read serves), label resolution must report WHICH qualifier was asked for instead of discarding it, UpdateContactFlowContent must route a `:$SAVED`-qualified write to the draft (skipping the published-content validation) and a bare-id write to the published content (promoting the draft), and DescribeContactFlow must serve the draft only for the qualified read while keeping Status=PUBLISHED for both reads of a published flow.

Traces: connect__lambda.saved-alias-reads-the-draft-function-while-default-read-keeps-the-published-one (reported as a 60 s timeout; the poll it blocks on is DescribeContactFlow of the bare flow id still calling the published function). Code citations: services/service-com-amazonaws-connect-amazonconnectservice/src/state.rs:1530-1556 (one content per flow; `$SAVED` resolves to the same record) and :1642-1652 (the qualifier is dropped), services/service-com-amazonaws-connect-amazonconnectservice/src/ops/update_contact_flow_content.rs:171-206, services/service-com-amazonaws-connect-amazonconnectservice/src/ops/describe_contact_flow.rs:175-208.

## Evidence
Check connect__lambda.saved-alias-reads-the-draft-function-while-default-read-keeps-the-published-one, verdict [mismatch], detail "Check timed out after 60.0s".

Sequence the check runs against one Connect instance with two Lambda functions associated (live_fn, draft_fn):
1. CreateContactFlow(Name=..., Type=CONTACT_FLOW, Status=PUBLISHED, Content=<flow whose InvokeLambdaFunction calls live_fn>) -> ContactFlowId F.
2. DescribeContactFlow(InstanceId, ContactFlowId=F) -> content calls [live_fn].  (passes)
3. UpdateContactFlowContent(InstanceId, ContactFlowId="F:$SAVED", Content=<flow calling draft_fn>) -> 200.
4. Expected (AWS): DescribeContactFlow(ContactFlowId="F:$SAVED").ContactFlow.Content calls [draft_fn]; DescribeContactFlow(ContactFlowId=F).ContactFlow.Content STILL calls [live_fn]; both carry Id=F and Status="PUBLISHED".
   Actual (emulator): BOTH reads return the draft content calling [draft_fn]; the default read never serves live_fn again. The check's read-until loop on the default read therefore never settles and the check is terminated at its 60 s budget instead of completing.
5. The final leg — UpdateContactFlowContent on the bare id promoting the draft, then asserting the default read calls [draft_fn] with Status="PUBLISHED" — is never reached, because step 4 already cannot be satisfied.

Source evidence for the single-content model (why the poll can never settle): state.rs documents it outright — "The emulator stores one content per flow — the saved content, which publishing does not change — so the $SAVED alias resolves to the same record" — and `contact_flow_id_in_label` returns the bare id for a `:$SAVED` label, so update_contact_flow_content.rs's `flow.content = input.content` writes the one and only content for either form of the identifier.

## Steps to Reproduce
1. Boot the emulator and create a Connect instance (CreateInstance IdentityManagementType=CONNECT_MANAGED), wait for InstanceStatus=ACTIVE.
2. Create two Lambda functions A (live) and B (draft) and AssociateLambdaFunction both ARNs to the instance.
3. flow_id = CreateContactFlow(InstanceId, Name=..., Type="CONTACT_FLOW", Status="PUBLISHED", Content=<flow-language document whose single InvokeLambdaFunction action has LambdaFunctionARN=A>).ContactFlowId
4. DescribeContactFlow(InstanceId, ContactFlowId=flow_id) — confirm the content calls A.
5. UpdateContactFlowContent(InstanceId, ContactFlowId=f"{flow_id}:$SAVED", Content=<same flow but LambdaFunctionARN=B>).
6. DescribeContactFlow(InstanceId, ContactFlowId=flow_id) — AWS still returns the content calling A with Status="PUBLISHED"; the emulator returns the content calling B.
7. DescribeContactFlow(InstanceId, ContactFlowId=f"{flow_id}:$SAVED") — both return the content calling B, Status="PUBLISHED", Id=flow_id; only AWS distinguishes it from step 6.
8. UpdateContactFlowContent(InstanceId, ContactFlowId=flow_id, Content=<flow calling B>) then DescribeContactFlow(flow_id) — the draft is now published; against AWS this is the first point at which the default read changes.
