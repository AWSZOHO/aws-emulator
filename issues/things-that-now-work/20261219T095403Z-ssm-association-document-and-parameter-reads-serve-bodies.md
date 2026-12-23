Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-create-association-compliance-enum-edges
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-create-association-compliance-enum-edges ssm-update-association-compliance-enum-edges ssm-create-document-type-format-pairings-refused ssm-describe-patch-properties-page-size-edge ssm-maintenance-window-schedule-window-id-and-targets-length ssm-put-parameter-advanced-tier-policy-attribute-refusals ssm-put-parameter-empty-policy-array-needs-advanced-tier ssm-maintenance-window-daily-window-first-automation-execution
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|DescribeAssociation|2xx->2xx|$.AssociationDescription.Parameters
Issue-Key: ssm|CreateAssociation|2xx->2xx|$.AssociationDescription.Parameters
Issue-Key: ssm|UpdateAssociation|2xx->2xx|$.AssociationDescription.Parameters
Issue-Key: ssm|ListAssociationVersions|2xx->2xx|$.AssociationVersions[*]
Issue-Key: ssm|DescribeDocument|2xx->2xx|$.Document.Description
Issue-Key: ssm|DescribeDocument|2xx->2xx|$.Document.DocumentFormat
Issue-Key: ssm|DescribeDocument|2xx->2xx|$.Document.Hash
Issue-Key: ssm|DescribeDocument|2xx->2xx|$.Document.SchemaVersion
Issue-Key: ssm|DescribePatchProperties|2xx->2xx|$.Properties[Name="None"]
Issue-Key: ssm|DescribeMaintenanceWindowSchedule|2xx->2xx|$.NextToken
Issue-Key: ssm|PutParameter|4xx->4xx|$.__type
Issue-Key: ssm|DescribeParameters|2xx->2xx|$.Parameters[*].Policies[*]
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*]
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*].Status
Issue-Related: 20261219T095403Z-ssm-more-validation-refusal-defects-wrong-pattern-text.md
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 24cc10a71abceb75e08f4c31e5a161f482dd3db6

# ssm: association, document and parameter reads serve bodies that omit modeled members (10 causes)

> _Note: this issue was identified against the code base at commit `24cc10a71abceb75e08f4c31e5a161f482dd3db6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAssociation

## Description
SHARED FAULT: these steps answer with AWS's status but a body that drops a modeled member, mis-normalizes a stored document, or reflects state the emulator never advanced. All ten are read-path/state defects rather than refusal-text defects.

Cause 1 of 10: DescribeAssociation omits AssociationDescription.Parameters.
AWS: 200 with AssociationDescription.Parameters = the parameter map supplied to CreateAssociation (here {'AssociationId': ['<id>']}). Smithy: AssociationDescription.Parameters -> Parameters, a @sensitive map that IS serialized in the response.
Emulator: Parameters absent from the body.
Why: a client reading back its association cannot see the document parameters it bound, so round-trip edits lose them.
Fix: the AssociationDescription serializer / association state must persist and emit Parameters.
Traces: ssm-create-association-compliance-enum-edges#task#5.

Cause 2 of 10: CreateAssociation's own response omits the same member.
AWS: 200 with AssociationDescription.Parameters present.
Emulator: absent.
Fix: as cause 1, on CreateAssociation's response path.
Traces: ssm-create-association-compliance-enum-edges#task#4.

Cause 3 of 10: UpdateAssociation's response omits the same member.
AWS: 200 with AssociationDescription.Parameters present.
Emulator: absent.
Fix: as cause 1, on UpdateAssociation's response path.
Traces: ssm-update-association-compliance-enum-edges#task#6.

Cause 4 of 10: ListAssociationVersions rows omit Parameters and carry an extra DocumentVersion.
AWS: each AssociationVersionInfo carries Parameters (the version's parameter map) and, for a version created without one, no DocumentVersion member at all.
Emulator: the row has no Parameters and adds DocumentVersion='$DEFAULT'.
Why: version history is the audit trail for an association; it both loses the parameters and invents a document version the caller never set.
Fix: the AssociationVersionInfo serializer / version records in the association state.
Traces: ssm-update-association-compliance-enum-edges#task#8.

Cause 5 of 10: DescribeDocument mis-reports a document created with DocumentFormat=TEXT.
AWS: 200 with Document.DocumentFormat='TEXT', Document.SchemaVersion='' (empty for a TEXT document), Document.Description the description from the content, and Hash the SHA-256 of the stored content.
Emulator: DocumentFormat='JSON', SchemaVersion='1.0', Description absent, and a Hash over different bytes.
Why: the document is stored as if it were JSON, so format-sensitive clients re-parse the content incorrectly and content-addressed caches miss.
Fix: CreateDocument's content handling for DocumentFormat=TEXT and the DescribeDocument serializer (format, schema version, description, content hash).
Traces: ssm-create-document-type-format-pairings-refused#task#8.

Cause 6 of 10: DescribePatchProperties omits the 'None' property row.
AWS: 200 with {'Name': 'None'} among Properties.
Emulator: that entry is absent.
Why: 'None' is the value a client selects to mean "no product family filter"; its absence hides a legal choice.
Fix: the DescribePatchProperties catalog/handler.
Traces: ssm-describe-patch-properties-page-size-edge#task#1.

Cause 7 of 10: DescribeMaintenanceWindowSchedule omits NextToken on a truncated page.
AWS: 200 with a NextToken member present when the schedule listing is truncated.
Emulator: NextToken absent.
Why: the client believes it has the last page and silently drops the remaining scheduled occurrences.
Fix: DescribeMaintenanceWindowSchedule's pagination — emit the continuation token whenever the page is capped.
Traces: ssm-maintenance-window-schedule-window-id-and-targets-length#task#4.

Cause 8 of 10: PutParameter validates parameter policies after the already-exists check, so the wrong refusal wins.
AWS: 400 {"__type": "InvalidPolicyAttributeException", "message": "A valid Expiration policy must have an attribute of Timestamp."} — fixed text; the policy type named in it comes from the request. Smithy: PutParameter declares both InvalidPolicyAttributeException and ParameterAlreadyExists, and AWS evaluates the policy document first.
Emulator: 400 {"__type": "ParameterAlreadyExists", "message": "The parameter already exists. To overwrite this value, set the overwrite option in the request to true."}.
Why: the caller is told to set Overwrite when the real fault is a malformed policy; setting Overwrite does not fix it, so the client loops.
Fix: PutParameter's handler — validate the Policies document before the name-exists check.
Traces: ssm-put-parameter-advanced-tier-policy-attribute-refusals#task#2 (also #task#3, #task#4, #task#5, ssm-put-parameter-empty-policy-array-needs-advanced-tier#task#2).

Cause 9 of 10: DescribeParameters re-serializes stored policy text instead of returning it as written.
AWS: PolicyText is the policy JSON as stored, e.g. {"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00Z"}} and {"Type":"ExpirationNotification","Version":"1.0","Attributes":{"Before":"1","Unit":"Days"}}.
Emulator: the timestamp is rewritten with milliseconds ("2099-12-31T00:00:00.000Z") and the notification's Before attribute comes back as "0" instead of the "1" that was submitted.
Why: PolicyText is an opaque round-trip value; rewriting the timestamp breaks byte-comparison and changing Before silently moves the notification time.
Fix: the parameter-policy state — store the submitted policy text verbatim and echo it unchanged; do not default Before.
Traces: ssm-put-parameter-advanced-tier-policy-attribute-refusals#task#8.

Cause 10 of 10: a daily maintenance window never produces its first execution.
AWS: DescribeMaintenanceWindowExecutions eventually returns one WindowExecution for the window with Status 'SUCCESS' (plus StartTime/EndTime and a WindowExecutionId).
Emulator: WindowExecutions stays [] — the poll was capped at 60 s after 7 attempts with no execution ever recorded.
Why: maintenance windows never fire, so every downstream assertion about window executions, tasks and invocations is unreachable.
Fix: the maintenance-window scheduler in the ssm crate's state — a due window must create a window execution and drive it to SUCCESS.
Traces: ssm-maintenance-window-daily-window-first-automation-execution#task#6.

## Evidence
Representative (DescribeAssociation, ssm-create-association-compliance-enum-edges#task#5): expected $.AssociationDescription.Parameters = {'AssociationId': ['<id>']}; actual member missing. CreateAssociation (task#4) and UpdateAssociation (ssm-update-association-compliance-enum-edges#task#6) reproduce it. ListAssociationVersions (task#8): expected version row with Parameters and no DocumentVersion; actual row has no Parameters and adds DocumentVersion='$DEFAULT'. DescribeDocument (ssm-create-document-type-format-pairings-refused#task#8): expected DocumentFormat='TEXT', SchemaVersion='', Description='open by default', Hash='13769efc...'; actual DocumentFormat='JSON', SchemaVersion='1.0', Description missing, Hash='3d1af353...'. DescribePatchProperties (task#1): expected {'Name': 'None'} present; actual absent. DescribeMaintenanceWindowSchedule (task#4): expected NextToken present; actual absent. PutParameter (ssm-put-parameter-advanced-tier-policy-attribute-refusals#task#2): expected __type 'InvalidPolicyAttributeException' + 'A valid Expiration policy must have an attribute of Timestamp.', actual __type 'ParameterAlreadyExists' + 'The parameter already exists. To overwrite this value, set the overwrite option in the request to true.'. DescribeParameters (task#8): expected PolicyText Timestamp '2099-12-31T00:00:00Z' and Before '1'; actual '2099-12-31T00:00:00.000Z' and Before '0'. DescribeMaintenanceWindowExecutions (ssm-maintenance-window-daily-window-first-automation-execution#task#6): expected one WindowExecution with Status 'SUCCESS'; actual {'WindowExecutions': []}, 'poll capped at 60s'.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (trace set simparity-wire-aws-v1).
2. CreateAssociation with document Parameters, then DescribeAssociation / UpdateAssociation / ListAssociationVersions -> Parameters is absent everywhere and the version row gains DocumentVersion='$DEFAULT'.
3. CreateDocument with DocumentFormat='TEXT', then DescribeDocument -> format, schema version, description and hash all diverge.
4. DescribePatchProperties for the fixture's property/page shape -> the {'Name':'None'} row is missing.
5. DescribeMaintenanceWindowSchedule with a page smaller than the occurrence count -> no NextToken.
6. PutParameter an existing name with an Expiration policy lacking Timestamp -> ParameterAlreadyExists instead of InvalidPolicyAttributeException; then DescribeParameters -> PolicyText is rewritten.
7. Create a daily maintenance window and poll DescribeMaintenanceWindowExecutions -> no execution ever appears.
