Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-threat-model-batch-delete
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-threat-model-batch-delete securityagent-threat-model-lifecycle
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|ListThreatModels|2xx->2xx|$.threatModelSummaries[*]
Issue-Key: securityagent|ListThreatModels|2xx->2xx|$.threatModelSummaries[*].threatModelId
Issue-Key: securityagent|ListThreatModels|2xx->2xx|$.threatModelSummaries[*].title
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 2bf218bdc8b86cda9a209cabd6269c9c16e2911d

# ListThreatModels returns threat models AWS never created or already deleted

> _Note: this issue was identified against the code base at commit `2bf218bdc8b86cda9a209cabd6269c9c16e2911d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListThreatModels

## Description
ListThreatModels must enumerate exactly the threat models that exist in the named agent space (Smithy: ListThreatModels input agentSpaceId:String @required, maxResults, nextToken; output threatModelSummaries:ThreatModelSummaryList, nextToken; @readonly, @paginated items=threatModelSummaries). In the emulator every enumeration of an agent space carries a phantom summary: a threat model whose CreateThreatModel call AWS rejected with 400 is admitted into state, and from then on every ListThreatModels over that agent space returns it. Because the phantom occupies a slot in the list, the positional assertions on the real summaries shift as well, so a client cannot even read the correct entries by index. The same phantom survives the fixtures' delete steps - it is not one of the ids the client deletes, because the client never created it - so the list never drains to the recorded end state.

The create-time status divergence (400 -> 200) that admits the phantom is already filed as 20261215T091425Z-securityagent-createthreatmodel-validation-accepts-invalid-titles-and-misstates.md. That issue owns ONLY the create step's response; it does not own, and its replay key does not cover, any of the four ListThreatModels steps below, which is why the corpus still reports them unowned. A fix that restores the 400 must be re-replayed against these four steps, and the state layer must additionally stop persisting a model whose create was rejected, or a stale phantom already in state will keep being listed.

Cause 1 of 4: ListThreatModels over the batch-delete agent space before the batch delete.
AWS: ListThreatModels returns only the threat models the client successfully created. The earlier CreateThreatModel whose title contains a space is refused 400 with message "Title must start with a letter or number and can only contain letters, numbers, hyphens, underscores, and forward slashes. Maximum 100 characters allowed." (fixed text, no variable parts - the title rule is stated entirely in the message), so no threat model with that title exists and the listing holds exactly the models from the accepted creates.
Emulator: the listing holds one summary MORE than AWS's - an extra `threatModelSummaries` element for the space-containing title that should never have been created, whose threatModelId was minted by the rejected create.
Why: a client enumerating an agent space to report or act on its threat models sees a model that does not exist on AWS, and any count, index or "is this space empty" decision is wrong by one.
Fix: CreateThreatModel's title validation plus the threat-model state it writes - a rejected create must leave no record for ListThreatModels to read.
Traces: securityagent-threat-model-batch-delete#task#8 (extra $.threatModelSummaries[2]).

Cause 2 of 4: ListThreatModels over the same agent space AFTER BatchDeleteThreatModels.
AWS: once the client's models are batch-deleted the listing contains only the models it did not delete - one, in this fixture.
Emulator: returns two, the surviving model plus the same phantom at index 1; the phantom is untouched by the batch delete because the client never had its id to delete.
Why: the teardown/verification step of any client that creates, uses and cleans up threat models never converges - the space looks permanently non-empty, so idempotent cleanup loops and "all deleted" assertions fail.
Fix: same component as cause 1; the delete path is correct, the phantom is the residue of the admitted create.
Traces: securityagent-threat-model-batch-delete#task#11 (extra $.threatModelSummaries[1]).

Cause 3 of 4: ListThreatModels in the single-model lifecycle, where the phantom displaces the real summary from index 0.
AWS: the listing's first (and only) summary is the threat model the client created, with the threatModelId the create returned and the title the create sent.
Emulator: index 0 is the phantom (the model created from the rejected space-containing title) and the real model is pushed to index 1, so $.threatModelSummaries[0].threatModelId and .title both read as the phantom's values while a second element appears that AWS does not return. The ids and titles quoted in the evidence are this run's generated values; the requirement is positional - the listing must contain only the client's models, so its first element is the client's model.
Why: paginated clients read `threatModelSummaries[0]` or page by maxResults; an injected element shifts every page boundary, so a client acts on the wrong threat model, not merely on one extra.
Fix: same component as cause 1.
Traces: securityagent-threat-model-lifecycle#task#9 ($.threatModelSummaries[0].threatModelId and .title value_mismatch, $.threatModelSummaries[1] extra).

Cause 4 of 4: ListThreatModels in the lifecycle after DeleteThreatModel, where the space must be empty.
AWS: after the client deletes its only threat model, ListThreatModels returns an empty `threatModelSummaries` for that agent space.
Emulator: returns one summary - the phantom - so the space never reads as empty.
Why: the end-state assertion of the lifecycle ("the agent space has no threat models left") can never pass, and a client that gates agent-space deletion on an empty threat-model list blocks forever.
Fix: same component as cause 1.
Traces: securityagent-threat-model-lifecycle#task#12 (extra $.threatModelSummaries[0]).

## Evidence
Replay of trace set simparity-wire-aws-v1, service securityagent, operation ListThreatModels. All four steps answered status 200 where 200 was expected - the divergence is the contents of threatModelSummaries.

1) securityagent-threat-model-batch-delete#task#8 - $.threatModelSummaries[2]: extra (expected None, got {'threatModelId': 'tm-e3d62969-...', 'agentSpaceId': 'as-427fb67f-...', 'title': 'Order intake service', 'createdAt': ..., 'updatedAt': ...}). AWS returned 2 summaries, the emulator 3. The extra element's title 'Order intake service' contains spaces - it is the model created by securityagent-threat-model-batch-delete#task#5, where AWS answered 400 with 'Title must start with a letter or number and can only contain letters, numbers, hyphens, underscores, and forward slashes. Maximum 100 characters allowed.' and the emulator answered 200 (that status divergence is owned by 20261215T091425Z-securityagent-createthreatmodel-validation-accepts-invalid-titles-and-misstates.md).

2) securityagent-threat-model-batch-delete#task#11 - $.threatModelSummaries[1]: extra (expected None, got the SAME tm-e3d62969-... 'Order intake service'). After BatchDeleteThreatModels AWS returned 1 summary, the emulator 2.

3) securityagent-threat-model-lifecycle#task#9 -
   $.threatModelSummaries[0].threatModelId: value_mismatch (expected 'tm-8f1422bf-...', got 'tm-5dae40d3-...')
   $.threatModelSummaries[0].title: value_mismatch (expected 'order-intake-6f6f34e2', got 'order intake')
   $.threatModelSummaries[1]: extra (expected None, got {'threatModelId': 'tm-8f1422bf-...', 'title': 'order-intake-6f6f34e2', ...})
   The expected element is present, demoted to index 1 by a phantom titled 'order intake' (again a space-containing title AWS refused, at securityagent-threat-model-lifecycle#task#8, the other member of the owned create cluster).

4) securityagent-threat-model-lifecycle#task#12 - $.threatModelSummaries[0]: extra (expected None, got {'threatModelId': 'tm-5dae40d3-...', 'title': 'order intake', ...}). AWS returned an empty list after the delete; the emulator still returns the phantom.

The generated ids (tm-..., as-...) and the fixtures' probe titles are per-run values quoted only to identify the elements; the requirement is that threatModelSummaries contains exactly the agent space's live threat models, in the recorded order.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture securityagent-threat-model-batch-delete through step task#8: create an agent space, create the valid threat models, then issue the CreateThreatModel whose title contains a space (task#5 - AWS answers 400, the emulator answers 200), then POST /ListThreatModels for that agentSpaceId. The response carries one summary more than the recording, the extra one being the space-titled model.
3. Continue to task#11: BatchDeleteThreatModels the client's ids, then ListThreatModels again - the space-titled model is still listed.
4. Replay fixture securityagent-threat-model-lifecycle to step task#9: the phantom occupies threatModelSummaries[0] and the real model is at [1].
5. Continue that fixture to task#12: DeleteThreatModel the client's model, then ListThreatModels - AWS returns an empty list, the emulator still returns the phantom.
