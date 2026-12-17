Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-delete-association-arn-pattern-refused
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-delete-association-arn-pattern-refused sagemaker-trial-component-disassociate-name-length-edge sagemaker-trial-component-disassociate-name-pattern-edge sagemaker-endpoint-resource-policy-put-get-delete
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DeleteAssociation|2xx->4xx|$.DestinationArn
Issue-Key: sagemaker|DeleteAssociation|2xx->4xx|$.SourceArn
Issue-Key: sagemaker|DeleteAssociation|2xx->4xx|status
Issue-Key: sagemaker|ListAssociations|4xx->2xx|$.Message
Issue-Key: sagemaker|ListAssociations|4xx->2xx|$.__type
Issue-Key: sagemaker|ListAssociations|4xx->2xx|status
Issue-Key: sagemaker|DisassociateTrialComponent|2xx->4xx|$.TrialArn
Issue-Key: sagemaker|DisassociateTrialComponent|2xx->4xx|$.TrialComponentArn
Issue-Key: sagemaker|DisassociateTrialComponent|2xx->4xx|status
Issue-Key: sagemaker|ListActions|2xx->2xx|$
Issue-Key: sagemaker|ListActions|2xx->2xx|$.ActionSummaries[*].ActionArn
Issue-Key: sagemaker|ListContexts|2xx->2xx|$
Issue-Key: sagemaker|ListContexts|2xx->2xx|$.ContextSummaries[*].ContextArn
Issue-Key: sagemaker|ListAssociations|2xx->2xx|$
Issue-Key: sagemaker|ListAssociations|2xx->2xx|$.AssociationSummaries
Issue-Key: sagemaker|ListArtifacts|2xx->2xx|$
Issue-Key: sagemaker|ListArtifacts|2xx->2xx|$.ArtifactSummaries[*].ArtifactArn
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: e5052b3ec8230b5fd4eda6ed9ea38a201c87c22a

# SageMaker lineage entities are invisible to List operations and undeletable

> _Note: this issue was identified against the code base at commit `e5052b3ec8230b5fd4eda6ed9ea38a201c87c22a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteAssociation

## Description
7 net-new causes, one shared fault: the emulator's lineage state (actions, contexts, artifacts, associations, trial-component associations) is not readable by the operations that are supposed to read it. Entities that earlier steps in the same fixture created are not returned by the List* operations, and the delete/disassociate operations refuse 400 for entities that exist while the list operations answer 200 for entities that do not. Fix direction: one lineage store, written by the Create*/Associate* handlers and read by the List*/Delete*/Disassociate* handlers, with the not-found decision taken from that store. Related open issues that do NOT carry these replay keys and do not cover them: 20261109T123745Z-sagemaker-lineage-entity-describes-report-a-wrong-default.md and 20261216T194000Z-sagemaker-lineage-and-algorithm-lookups-mis-answer-createinferencerouter.md.

Cause 1 of 7: DeleteAssociation refuses an association it has.
AWS: Smithy: DeleteAssociation takes SourceArn and DestinationArn (both required AssociationEntityArn) and returns 200 with SourceArn and DestinationArn echoed; ResourceNotFound (httpError 400) is the only modeled error. For an existing source->destination association between two contexts AWS answers 200 with both ARNs.
Emulator: 400, with no SourceArn/DestinationArn in the body.
Why: a client can never delete a lineage association, so lineage graphs accumulate forever and teardown of any lineage-using workflow fails.
Fix: DeleteAssociation's handler and the lineage association state it reads.
Traces: sagemaker-delete-association-arn-pattern-refused#task#3.

Cause 2 of 7: ListAssociations answers 200 for a source entity that does not exist.
AWS: Smithy: ListAssociations models ResourceNotFound (httpError 400). When SourceArn names an entity that does not exist AWS answers 400 with __type 'ResourceNotFound' and Message "Resource '<the supplied ARN>' does not exist." - "Resource '" and "' does not exist." are the fixed text, the ARN comes from the request.
Emulator: 200, with neither __type nor Message.
Why: a client cannot tell an empty lineage graph from a deleted entity, so a probe-then-act flow acts on an entity that is gone.
Fix: ListAssociations' handler - resolve SourceArn against the lineage store and refuse ResourceNotFound when it is absent.
Traces: sagemaker-delete-association-arn-pattern-refused#task#4.

Cause 3 of 7: DisassociateTrialComponent refuses a trial component at the modeled name bound.
AWS: Smithy: DisassociateTrialComponent takes required TrialComponentName and TrialName, both ExperimentEntityName (@length min 1 max 120, @pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,119}$), and returns 200 with TrialComponentArn and TrialArn; ResourceNotFound (400) is the only modeled error. A 120-character name is inside the bound, so AWS answers 200 with both ARNs.
Emulator: 400, with neither TrialArn nor TrialComponentArn.
Why: trial components at the name-length bound (and the pattern bound, same cluster) can be associated but never disassociated, so experiment cleanup is impossible.
Fix: DisassociateTrialComponent's input validation and the trial-component association state it reads.
Traces: sagemaker-trial-component-disassociate-name-length-edge#task#2 (same cluster: #task#4 and sagemaker-trial-component-disassociate-name-pattern-edge#task#3).

Cause 4 of 7: ListActions does not return a created action.
AWS: Smithy: ListActions returns ActionSummaries, each with ActionArn. An action created by CreateAction is returned by ListActions.
Emulator: ListActions answers 200 with ActionSummaries: [] and never produces the created action - the fixture's poll for $.ActionSummaries[0].ActionArn stayed absent across 5 attempts and capped at 60s.
Why: a client enumerating lineage actions to inspect or delete them sees nothing, so the entity leaks and any list-driven cleanup silently does nothing.
Fix: ListActions' handler/state projection over the lineage action store.
Traces: sagemaker-endpoint-resource-policy-put-get-delete#teardown#27.

Cause 5 of 7: ListContexts does not return a created context.
AWS: Smithy: ListContexts returns ContextSummaries, each with ContextArn; a context created by CreateContext is returned.
Emulator: 200 with ContextSummaries: [] - the poll for $.ContextSummaries[0].ContextArn stayed absent across 5 attempts, capped at 60s.
Why: as cause 4.
Fix: ListContexts' handler/state projection.
Traces: sagemaker-endpoint-resource-policy-put-get-delete#teardown#28.

Cause 6 of 7: ListAssociations does not return created associations.
AWS: Smithy: ListAssociations returns AssociationSummaries; both associations created in the fixture are returned.
Emulator: 200 with AssociationSummaries: [] - the poll for 2 items got 0 across 5 attempts, capped at 60s.
Why: as cause 4, and it compounds cause 1 - a client can neither list nor delete its associations.
Fix: ListAssociations' handler/state projection over the association store.
Traces: sagemaker-endpoint-resource-policy-put-get-delete#teardown#37 (same cluster: #teardown#38).

Cause 7 of 7: ListArtifacts does not return a created artifact.
AWS: Smithy: ListArtifacts returns ArtifactSummaries, each with ArtifactArn; an artifact created by CreateArtifact is returned.
Emulator: 200 with ArtifactSummaries: [] - the poll for $.ArtifactSummaries[0].ArtifactArn stayed absent across 5 attempts, capped at 60s.
Why: as cause 4.
Fix: ListArtifacts' handler/state projection.
Traces: sagemaker-endpoint-resource-policy-put-get-delete#teardown#43.

## Evidence
Cause 1 sagemaker-delete-association-arn-pattern-refused#task#3 (DeleteAssociation): status expected 200, got 400; $.SourceArn missing (expected 'arn:aws:sagemaker:us-west-2:000000000000:context/sim2real-probe-smda-src-e555072e'), $.DestinationArn missing (expected '...:context/sim2real-probe-smda-dst-3cad0f2e').
Cause 2 sagemaker-delete-association-arn-pattern-refused#task#4 (ListAssociations): status expected 400, got 200; $.__type missing (expected 'ResourceNotFound'); $.Message missing (expected "Resource 'arn:aws:sagemaker:us-west-2:000000000000:context/sim2real-probe-smda-src-e555072e' does not exist.").
Cause 3 sagemaker-trial-component-disassociate-name-length-edge#task#2 (DisassociateTrialComponent): status expected 200, got 400; $.TrialArn and $.TrialComponentArn missing (expected the experiment-trial and experiment-trial-component ARNs).
Cause 4 ...#teardown#27 (ListActions): poll capped at 60s, body {'ActionSummaries': []}; $.ActionSummaries[0].ActionArn still absent after 5 attempts.
Cause 5 ...#teardown#28 (ListContexts): poll capped at 60s, body {'ContextSummaries': []}; $.ContextSummaries[0].ContextArn still absent after 5 attempts.
Cause 6 ...#teardown#37 (ListAssociations): poll capped at 60s, body {'AssociationSummaries': []}; 0 items, not 2, after 5 attempts.
Cause 7 ...#teardown#43 (ListArtifacts): poll capped at 60s, body {'ArtifactSummaries': []}; $.ArtifactSummaries[0].ArtifactArn still absent after 5 attempts.

## Steps to Reproduce
1. Replay sagemaker-delete-association-arn-pattern-refused: step task#3 calls DeleteAssociation for the association created earlier in the fixture (context source -> context destination) and must answer 200 echoing SourceArn and DestinationArn; the emulator answers 400. Step task#4 then calls ListAssociations with a SourceArn that does not exist and must answer 400 ResourceNotFound "Resource '<arn>' does not exist."; the emulator answers 200.
2. Replay sagemaker-trial-component-disassociate-name-length-edge step task#2: DisassociateTrialComponent with a 120-character TrialComponentName must answer 200 with TrialComponentArn and TrialArn; the emulator answers 400.
3. Replay sagemaker-endpoint-resource-policy-put-get-delete teardown steps 27, 28, 37 and 43: after the fixture has created an action, a context, an artifact and two associations, ListActions / ListContexts / ListAssociations / ListArtifacts must return them; the emulator returns empty lists until the poll caps.
