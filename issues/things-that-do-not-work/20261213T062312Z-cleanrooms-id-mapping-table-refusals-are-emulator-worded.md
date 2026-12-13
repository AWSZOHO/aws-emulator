Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanrooms.id-mapping-table-create-get-list-delete cleanrooms.id-mapping-table-unassociated-target-namespace-rejected
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms.id-mapping-table-create-get-list-delete|run#47|AssertionError|assert (code, template) == ("ResourceNotFoundException", gone), (
Issue-Key: cleanrooms.id-mapping-table-unassociated-target-namespace-rejected|run#25|AssertionError|assert (code, message) == want_refusal, (
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: 8c35d1f94a90736f7eea2ae84d17d64985699403

# cleanrooms ID mapping table refusals are emulator-worded on GetIdMappingTable not-found and CreateIdMappingTable unassociated-namespace validation (2 causes)

> _Note: this issue was identified against the code base at commit `8c35d1f94a90736f7eea2ae84d17d64985699403`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIdMappingTable

## Description
Two Clean Rooms ID-mapping-table refusals return the correct HTTP status and the correct error code, but carry the emulator's own sentence instead of AWS's. This issue bundles TWO causes; both must be closed before submitting.

Cause 1 of 2: GetIdMappingTable for an ID mapping table that was deleted (or never existed) in the membership.
  AWS: Smithy: GetIdMappingTable (GET /memberships/{membershipIdentifier}/idmappingtables/{idMappingTableIdentifier}) declares ResourceNotFoundException with httpError 404; both path members are required UUIDs. Recorded behavior: 404 / ResourceNotFoundException with message "The ID mapping table: <idMappingTableIdentifier> does not exist for membership: <membershipIdentifier>. Confirm the ID mapping table exists and try again." Fixed text is "The ID mapping table: ", " does not exist for membership: ", and the whole remediation sentence "Confirm the ID mapping table exists and try again."; the two variable parts are the ID mapping table identifier and the membership identifier, both taken verbatim from the request path. The message ends with the remediation sentence and its period.
  Emulator: 404 / ResourceNotFoundException with "No ID mapping table found with id <idMappingTableIdentifier> for membership <membershipIdentifier>" — the same two facts in the emulator's own word order and phrasing, with the "ID mapping table: "/" does not exist for membership: " framing replaced, the colons dropped, the remediation sentence omitted entirely and no terminating period.
  Why: a client (or a conformance test) that matches AWS's not-found sentence, or that parses the subject and identifier ordering out of it, does not recognise the emulator's refusal; callers that surface AWS's remediation text to an operator lose the instruction to confirm the table exists.
  Fix: the ResourceNotFoundException message template in the GetIdMappingTable handler's table-lookup path (the cleanrooms control-plane crate's get_id_mapping_table op).
  Traces: cleanrooms.id-mapping-table-create-get-list-delete — the check creates an ID mapping table, deletes it, then re-reads it.

Cause 2 of 2: CreateIdMappingTable referencing an Entity Resolution ID mapping workflow whose TARGET ID namespace has no ID namespace association in the collaboration (only the SOURCE namespace is associated).
  AWS: Smithy: CreateIdMappingTable (POST /memberships/{membershipIdentifier}/idmappingtables) declares ValidationException with httpError 400; inputReferenceConfig.inputReferenceArn is the ID mapping workflow ARN. Recorded behavior: 400 / ValidationException with message "You can't associate an ID mapping workflow to the collaboration because the referenced TARGET ID namespace is not associated to the collaboration." This message is entirely fixed text — AWS names neither the namespace ARN nor the collaboration id in it, so there are no request-derived variable parts.
  Emulator: 400 / ValidationException with "The TARGET ID namespace <idNamespaceArn> isn't associated with collaboration <collaborationId>. Associate the ID namespace with the collaboration, and try again." — a different sentence that additionally interpolates the namespace ARN and the collaboration id, and appends a remediation clause AWS does not emit for this error.
  Why: a client keyed on AWS's wording for this validation failure does not recognise the refusal, and anything that treats the message as a stable constant (log matching, error classification, user-facing copy) breaks because the emulator's text varies per request while AWS's does not.
  Fix: the ValidationException message template in CreateIdMappingTable's input-reference validation (the step that resolves the workflow's SOURCE/TARGET ID namespaces against the membership's ID namespace associations).
  Traces: cleanrooms.id-mapping-table-unassociated-target-namespace-rejected — the check associates only the SOURCE namespace and then calls CreateIdMappingTable.

Related but NOT covering these: the open issue 20261209T181751Z-cleanrooms-resourcenotfoundexception-messages-are-emulator-authored-on-three.md bundles the same class of defect for GetConfiguredTableAssociation, UpdateConfiguredTableAssociationAnalysisRule and GetSchema only; it does not carry either ID-mapping-table operation. The open issue 20261211T161932Z-cleanrooms-id-namespace-association-surface-drops-nested-workflow.md concerns the ID namespace association surface, not the ID mapping table operations above.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout. Both checks reached the emulator and got a refusal with the right status and code; only the message text diverged.

1) cleanrooms.id-mapping-table-create-get-list-delete (verdict: mismatch)
   Call: GetIdMappingTable after a successful DeleteIdMappingTable.
   expected (code, message), run ids masked:
     ("ResourceNotFoundException", "The ID mapping table: <table> does not exist for membership: <membership>. Confirm the ID mapping table exists and try again.")
   actual:
     ("ResourceNotFoundException", "No ID mapping table found with id <table> for membership <membership>")
   Assertion: "GetIdMappingTable after delete gave ('ResourceNotFoundException', 'No ID mapping table found with id <table> for membership <membership>')". <table> and <membership> are the run's own UUIDs, masked by the check itself so the wording is graded and not the ids.

2) cleanrooms.id-mapping-table-unassociated-target-namespace-rejected (verdict: mismatch)
   Call: CreateIdMappingTable with the ID mapping workflow ARN, only the SOURCE ID namespace associated.
   expected (code, message):
     ("ValidationException", "You can't associate an ID mapping workflow to the collaboration because the referenced TARGET ID namespace is not associated to the collaboration.")
   actual:
     ("ValidationException", "The TARGET ID namespace arn:aws:entityresolution:us-west-2:000000000000:idnamespace/sim2real-idmu-target-cb4c99044e27 isn't associated with collaboration 4b4a7bdb-1464-4ef9-a148-dd4218c76263. Associate the ID namespace with the collaboration, and try again.")
   The ARN and collaboration id above are this run's values and are not part of any requirement — AWS's message for this error interpolates nothing at all.

In both cases the HTTP status and the error code already match AWS; the requirement that is unmet is the fixed text of the message and, for cause 1, the placement of the two request-derived identifiers within it.

## Steps to Reproduce
1. Build and boot the emulator from this checkout, then replay the behavioral suite simparity-behavioral-aws-v1.
2. Cause 1: create a collaboration and a membership, create ID namespace associations for the SOURCE and TARGET namespaces of an Entity Resolution ID mapping workflow, CreateIdMappingTable, DeleteIdMappingTable, then GET /memberships/{membershipId}/idmappingtables/{deletedTableId} and compare the Error.Message to "The ID mapping table: <tableId> does not exist for membership: <membershipId>. Confirm the ID mapping table exists and try again."
3. Cause 2: create a collaboration and membership, associate ONLY the workflow's SOURCE ID namespace (leave the TARGET namespace unassociated), then POST /memberships/{membershipId}/idmappingtables with inputReferenceConfig.inputReferenceArn set to that ID mapping workflow ARN. Compare the 400 ValidationException Error.Message to the fixed sentence "You can't associate an ID mapping workflow to the collaboration because the referenced TARGET ID namespace is not associated to the collaboration."
4. Re-replay the two checks named in trace_ids to confirm both causes are closed.
