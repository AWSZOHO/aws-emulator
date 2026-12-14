Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-id-namespace-association-lifecycle
Issue-Step: task#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-id-namespace-association-lifecycle
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|GetIdNamespaceAssociation|4xx->2xx|$.message
Issue-Key: cleanrooms|GetIdNamespaceAssociation|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cleanrooms|GetIdNamespaceAssociation|4xx->2xx|status
Issue-Key: cleanrooms|GetIdNamespaceAssociation|2xx->2xx|$.idNamespaceAssociation.inputReferenceProperties.idMappingWorkflowsSupported[*]
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: c92eda03bfe07be14acfba5f973b5ed09dab6e27

# cleanrooms membership-scoped ID namespace association reads truncate workflow document and ignore delete

> _Note: this issue was identified against the code base at commit `c92eda03bfe07be14acfba5f973b5ed09dab6e27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIdNamespaceAssociation

## Description
The MEMBERSHIP-scoped read of a Clean Rooms ID namespace association (GET /memberships/{membershipIdentifier}/idnamespaceassociations/{idNamespaceAssociationIdentifier}) diverges from AWS on two independent points: it truncates the ID mapping workflow document it must echo, and it keeps answering 200 for an association that no longer exists instead of the modeled 404 ResourceNotFoundException. This issue bundles TWO causes; BOTH must be closed before it is submitted.

Cause 1 of 2: GetIdNamespaceAssociation truncates idNamespaceAssociation.inputReferenceProperties.idMappingWorkflowsSupported entries.
  AWS: Smithy: GetIdNamespaceAssociation (GET /memberships/{membershipIdentifier}/idnamespaceassociations/{idNamespaceAssociationIdentifier}, readonly) has required output member `idNamespaceAssociation`; IdNamespaceAssociation.inputReferenceProperties targets IdNamespaceAssociationInputReferenceProperties, whose members `idNamespaceType` and `idMappingWorkflowsSupported` are BOTH required, and IdMappingWorkflowsSupported is a list whose member targets `Document` — an opaque document, not a struct carrying only a type tag. Recorded response: each element is the complete ID mapping workflow descriptor of the referenced Entity Resolution ID namespace, i.e. {"idMappingType":"RULE_BASED","ruleBasedProperties":{"rules":[{"ruleName":<rule name>,"matchingKeys":[<keys>]}],"ruleDefinitionTypes":["SOURCE"],"attributeMatchingModel":"ONE_TO_ONE","recordMatchingModels":["ONE_SOURCE_TO_ONE_TARGET"]}}. The requirement is that the whole document round-trips unmodified; the rule names, matching keys and models are values taken from the referenced namespace, not literals of one run.
  Emulator: 200, but idMappingWorkflowsSupported[0] is reduced to {"idMappingType": "RULE_BASED"} — every sibling of idMappingType (ruleBasedProperties and all of its contents) is dropped.
  Why: a client reads ruleBasedProperties on the membership-scoped GET to learn which rules and matching keys the namespace supports before building an ID mapping table or workflow. With only the type tag it cannot validate matching keys, and code dereferencing idMappingWorkflowsSupported[0].ruleBasedProperties.rules sees a missing member where AWS always supplies one.
  Fix: the GetIdNamespaceAssociation handler's projection of inputReferenceProperties over the stored association (and, upstream of it, whatever the create path persisted): the workflow document must be stored and serialized whole, not re-minted as a one-field object. The open issue "cleanrooms ID namespace association surface drops nested workflow properties, ignores deletes and re-words not-found" (20261211T161932Z-cleanrooms-id-namespace-association-surface-drops-nested-workflow.md) covers the SAME truncation on CreateIdNamespaceAssociation and on the COLLABORATION-scoped GetCollaborationIdNamespaceAssociation; it does not cover this membership-scoped read, so this cause is net-new and must be closed here.
  Traces: cleanrooms-id-namespace-association-lifecycle#task#11.

Cause 2 of 2: GetIdNamespaceAssociation still answers 200 for an association that no longer exists in the membership.
  AWS: Smithy: GetIdNamespaceAssociation declares ResourceNotFoundException (errorKind client, httpError 404), whose members `message`, `resourceId` and `resourceType` are all required; the error is carried on the wire with the x-amzn-errortype header. Recorded response once the association is gone from the membership: 404 with x-amzn-errortype set and message "The ID namespace association: <idNamespaceAssociationId> does not exist for membership: <membershipId>. Confirm the ID namespace association exists and try again." — the FIXED text is "The ID namespace association: ", " does not exist for membership: " and ". Confirm the ID namespace association exists and try again."; the two VARIABLE parts are the association id and the membership id taken verbatim from the request path. Note the membership-scoped wording says "for membership", where the collaboration-scoped read says "for collaboration".
  Emulator: 200 carrying the association body; no `message`, and no x-amzn-errortype header at all.
  Why: a client that removes an association and polls the membership-scoped read for its disappearance never converges, and a client that treats 404 as "this id is free" keeps treating a removed namespace association as live — the membership view contradicts the resource's actual lifecycle.
  Fix: the membership-scoped lookup in the GetIdNamespaceAssociation handler must consult the association store and raise ResourceNotFoundException (404, with the message template above) when the id is absent for that membership, rather than returning a stale record. This cause depends on deletion actually being applied: the open issue "Implement cleanrooms DeleteIdNamespaceAssociation: unimplemented scaffold stub" (20261214T134657Z-cleanrooms-deleteidnamespaceassociation-stub.md) shows DeleteIdNamespaceAssociation is still a 501 scaffold that persists nothing, so that stub has to land first; the requirement filed HERE is the read side — the membership-scoped GET must reflect the removal and answer AWS's 404, which no open issue states. The related issue 20261211T161932Z-... states the same requirement only for the collaboration-scoped read and list.
  Traces: cleanrooms-id-namespace-association-lifecycle#task#15.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator up: /__admin/health answered 200 and the data listener accepts). 41 fixtures replayed, 761 steps, score 76.0%.

Cause 1 — cleanrooms-id-namespace-association-lifecycle#task#11, GetIdNamespaceAssociation, 200 -> 200 but $.idNamespaceAssociation.inputReferenceProperties.idMappingWorkflowsSupported[0]: type_mismatch. Expected the document {"idMappingType":"RULE_BASED","ruleBasedProperties":{"rules":[{"ruleName":"email-exact","matchingKeys":["email"]}],"ruleDefinitionTypes":["SOURCE"],"attributeMatchingModel":"ONE_TO_ONE","recordMatchingModels":["ONE_SOURCE_TO_ONE_TARGET"]}}; got {'idMappingType': 'RULE_BASED'}.

Cause 2 — cleanrooms-id-namespace-association-lifecycle#task#15, GetIdNamespaceAssociation after the association is deleted: status expected 404, got 200; $.message missing (expected "The ID namespace association: 595c4937-437b-42e6-9d4d-8ec76fb57bce does not exist for membership: efeec5b6-9f4a-4570-a12f-12319f381159. Confirm the ID namespace association exists and try again."); $headers.x-amzn-errortype missing (a shaped, non-asserted value — the header must be present and name the error type).

Model basis (services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/smithy-model/com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda.json): GetIdNamespaceAssociation output member idNamespaceAssociation required, errors include ResourceNotFoundException (client, httpError 404); IdNamespaceAssociationInputReferenceProperties.idMappingWorkflowsSupported required, targeting IdMappingWorkflowsSupported whose member targets Document; ResourceNotFoundException members message/resourceId/resourceType all required.

The ids, rule names and matching keys quoted above are this run's values; the requirements are the document shape, the HTTP status, the error class and the message template.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1); fixture cleanrooms-id-namespace-association-lifecycle, steps task#11 and task#15.
2. Cause 1: POST /memberships/{membershipId}/idnamespaceassociations referencing an Entity Resolution ID namespace that supports a RULE_BASED id mapping workflow, then GET /memberships/{membershipId}/idnamespaceassociations/{idNamespaceAssociationId}. Inspect $.idNamespaceAssociation.inputReferenceProperties.idMappingWorkflowsSupported[0]: AWS returns the whole workflow document including ruleBasedProperties.rules/matchingKeys; the emulator returns only {"idMappingType":"RULE_BASED"}.
3. Cause 2: DELETE /memberships/{membershipId}/idnamespaceassociations/{idNamespaceAssociationId}, then repeat the GET from step 2. AWS answers 404 with x-amzn-errortype and message "The ID namespace association: <id> does not exist for membership: <membershipId>. Confirm the ID namespace association exists and try again."; the emulator answers 200 with the association still present. (DeleteIdNamespaceAssociation is currently the 501 scaffold tracked by 20261214T134657Z-cleanrooms-deleteidnamespaceassociation-stub.md — implement that first, then verify the read side here.)
4. Relevant handlers live under services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/ (get_id_namespace_association.rs, create_id_namespace_association.rs, delete_id_namespace_association.rs).
