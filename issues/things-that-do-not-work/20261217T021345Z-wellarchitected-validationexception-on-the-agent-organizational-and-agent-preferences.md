Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-agent-organizational-field-validation
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-agent-organizational-field-validation wellarchitected-organizational-report-unknown-id-refusals wellarchitected-agent-preferences-validation-refusals
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|UpdateAgentOrganizationalProfile|4xx->4xx|$.Fields
Issue-Key: wellarchitected|UpdateAgentOrganizationalProfile|4xx->4xx|$.Message
Issue-Key: wellarchitected|UpdateAgentOrganizationalProfile|4xx->4xx|$.Reason
Issue-Key: wellarchitected|CreateAgentOrganizationalReport|4xx->4xx|$.Fields
Issue-Key: wellarchitected|CreateAgentOrganizationalReport|4xx->4xx|$.Message
Issue-Key: wellarchitected|CreateAgentOrganizationalReport|4xx->4xx|$.Reason
Issue-Key: wellarchitected|GetAgentOrganizationalReport|4xx->4xx|$.Fields
Issue-Key: wellarchitected|GetAgentOrganizationalReport|4xx->4xx|$.Message
Issue-Key: wellarchitected|GetAgentOrganizationalReport|4xx->4xx|$.Reason
Issue-Key: wellarchitected|DeleteAgentOrganizationalReport|4xx->4xx|$.Fields
Issue-Key: wellarchitected|DeleteAgentOrganizationalReport|4xx->4xx|$.Message
Issue-Key: wellarchitected|DeleteAgentOrganizationalReport|4xx->4xx|$.Reason
Issue-Key: wellarchitected|GetAgentOrganizationalReportData|4xx->4xx|$.Fields
Issue-Key: wellarchitected|GetAgentOrganizationalReportData|4xx->4xx|$.Message
Issue-Key: wellarchitected|GetAgentOrganizationalReportData|4xx->4xx|$.Reason
Issue-Key: wellarchitected|PutAgentPreferences|4xx->4xx|$.Fields
Issue-Key: wellarchitected|PutAgentPreferences|4xx->4xx|$.Message
Issue-Key: wellarchitected|PutAgentPreferences|4xx->4xx|$.Reason
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# ValidationException on the agent-organizational and agent-preferences plane carries no Message, Reason or Fields

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAgentOrganizationalProfile

## Description
Six net-new root causes, one fault family: every input-constraint refusal on the wellarchitected agent-organizational / agent-preferences plane answers with the right HTTP status (400) but with a body that carries NONE of ValidationException's modelled members. Smithy com.amazonaws.wellarchitected#ValidationException (errorKind client, httpError 400) declares Message (ExceptionMessage, required), Reason (ValidationExceptionReason enum: UNKNOWN_OPERATION | CANNOT_PARSE | FIELD_VALIDATION_FAILED | OTHER) and Fields (list of ValidationExceptionField, each with required Name and Message). For a per-field constraint violation AWS fills all three: Message is the fixed text 'One or more fields failed validation', Reason is the fixed token 'FIELD_VALIDATION_FAILED', and Fields carries one entry per offending member whose Name is the request member that failed (profileArn, label, reportId, format, preferences — a value taken from the request/model, not fixed text) and whose Message is the fixed diagnostic for the constraint class that failed ('Value does not match the required format' for an @pattern violation, 'Value is too short' for a @length min violation, 'Value is not a permitted value' for an enum violation, 'Field is required' for a missing @required member). In every cause below the emulator returns 400 with all three members absent. Hypothesis: the shared request-validation layer for these operations short-circuits with a bare 400 instead of constructing the modelled ValidationException, so the whole family is one component. A fixer must close all six causes before submitting. No open issue carries any of these replay keys; the existing open wellarchitected validation issue 20261120T200450Z-wellarchitected-listanswers-refuses-an-undefined-pillarid-with-a-constant.md concerns ListAnswers' PillarId message text and does NOT cover these clusters.

Cause 1 of 6: UpdateAgentOrganizationalProfile refuses a malformed profileArn with an empty-shaped 400.
AWS: Smithy UpdateAgentOrganizationalProfile (PUT /api/v1/agent-organizational-profiles/{profileArn}, 200) — profileArn is @httpLabel, @required, AgentProfileArn with @length max 2048 and @pattern ^arn:aws([a-z0-9-]+)?:wellarchitected:[a-z0-9-]{6,64}:\d{12}:agent-profile/([a-zA-Z0-9_-]+)$; modelled error ValidationException (400). Recorded behavior: 400 with Message 'One or more fields failed validation', Reason 'FIELD_VALIDATION_FAILED', Fields [{Name: 'profileArn', Message: 'Value does not match the required format'}] — fixed text is the Message/Reason strings and the per-field diagnostic; the variable part is the member name taken from the request.
Emulator: 400, but $.Message, $.Reason and $.Fields are all absent from the response body.
Why: a client gets a refusal it cannot interpret — no error message to surface, no Reason to branch on and no Fields to tell the user WHICH input was wrong, so SDK error handling and any field-level form validation built on Fields break.
Fix: the UpdateAgentOrganizationalProfile request-validation path (the shared constraint-violation-to-ValidationException mapping it uses), not its handler body.
Traces: wellarchitected-agent-organizational-field-validation#task#1.

Cause 2 of 6: CreateAgentOrganizationalReport refuses a too-short label with an empty-shaped 400.
AWS: Smithy CreateAgentOrganizationalReport (POST /api/v1/agent-organizational-reports, 202) — label targets ReportLabel with @length min 1 max 500; modelled ValidationException (400). Recorded behavior: 400 with Message 'One or more fields failed validation', Reason 'FIELD_VALIDATION_FAILED', Fields [{Name: 'label', Message: 'Value is too short'}].
Emulator: 400 with $.Message, $.Reason and $.Fields all absent.
Why: the caller cannot tell a length violation from any other refusal, and cannot tell that it was label that was rejected.
Fix: the CreateAgentOrganizationalReport validation path / the shared ValidationException construction.
Traces: wellarchitected-agent-organizational-field-validation#task#2.

Cause 3 of 6: GetAgentOrganizationalReport refuses a non-UUID reportId with an empty-shaped 400.
AWS: Smithy GetAgentOrganizationalReport (GET /api/v1/agent-organizational-reports/{reportId}, 200) — reportId is @httpLabel, @required, UUID with @pattern ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$; modelled ValidationException (400). Recorded behavior: 400 with Message 'One or more fields failed validation', Reason 'FIELD_VALIDATION_FAILED', Fields [{Name: 'reportId', Message: 'Value does not match the required format'}].
Emulator: 400 with $.Message, $.Reason and $.Fields all absent.
Why: a malformed id and a merely unknown id become indistinguishable to the client, because neither the message nor Reason survives.
Fix: the GetAgentOrganizationalReport validation path / the shared ValidationException construction.
Traces: wellarchitected-agent-organizational-field-validation#task#3 (same cluster also at wellarchitected-organizational-report-unknown-id-refusals#task#9).

Cause 4 of 6: DeleteAgentOrganizationalReport refuses a non-UUID reportId with an empty-shaped 400.
AWS: Smithy DeleteAgentOrganizationalReport (DELETE /api/v1/agent-organizational-reports/{reportId}, 204) — same reportId UUID @pattern constraint; modelled ValidationException (400). Recorded behavior: 400 with Message 'One or more fields failed validation', Reason 'FIELD_VALIDATION_FAILED', Fields [{Name: 'reportId', Message: 'Value does not match the required format'}].
Emulator: 400 with $.Message, $.Reason and $.Fields all absent.
Why: same as Cause 3 on the delete path — an idempotent delete that fails gives the caller no diagnosable reason.
Fix: the DeleteAgentOrganizationalReport validation path / the shared ValidationException construction.
Traces: wellarchitected-agent-organizational-field-validation#task#4.

Cause 5 of 6: GetAgentOrganizationalReportData refuses an out-of-enum format with an empty-shaped 400.
AWS: Smithy GetAgentOrganizationalReportData (GET /api/v1/agent-organizational-reports/{reportId}/data, 200) — format is @httpQuery('format'), @required, enum OrganizationalReportFormat; modelled ValidationException (400). Recorded behavior: 400 with Message 'One or more fields failed validation', Reason 'FIELD_VALIDATION_FAILED', Fields [{Name: 'format', Message: 'Value is not a permitted value'}]; when format is omitted entirely the recorded Fields entry is [{Name: 'format', Message: 'Field is required'}].
Emulator: 400 with $.Message, $.Reason and $.Fields all absent.
Why: the client cannot learn that the enum value it sent is not permitted, nor which query parameter was at fault.
Fix: the GetAgentOrganizationalReportData validation path / the shared ValidationException construction. (The separate missing-format step of this fixture is additionally blocked by the operation being unimplemented and is already filed via its stub; this cause is about the body shape of the 400 the implemented path does return.)
Traces: wellarchitected-agent-organizational-field-validation#task#5.

Cause 6 of 6: PutAgentPreferences refuses an empty preferences list with an empty-shaped 400.
AWS: Smithy PutAgentPreferences (PUT /api/v1/agent-preferences, 200) — preferences is @required, PreferenceUpdates list with @length min 1 max 50; modelled ValidationException (400). Recorded behavior: 400 with Message 'One or more fields failed validation', Reason 'FIELD_VALIDATION_FAILED', Fields [{Name: 'preferences', Message: 'Value is too short'}].
Emulator: 400 with $.Message, $.Reason and $.Fields all absent, for every refused preferences payload in the cluster.
Why: a client submitting preference updates gets no indication of which member failed or why, so it cannot correct the request.
Fix: the PutAgentPreferences validation path / the shared ValidationException construction.
Traces: wellarchitected-agent-preferences-validation-refusals#task#2 (same cluster also at task#3 and task#4).

## Evidence
All six clusters report verdict=mismatch with expected_status 400 and actual_status 400, and in every one the three ValidationException members are reported missing from the actual body.
Cause 1 — UpdateAgentOrganizationalProfile (wellarchitected-agent-organizational-field-validation#task#1): $.Message: missing (expected 'One or more fields failed validation', got None); $.Reason: missing (expected 'FIELD_VALIDATION_FAILED', got None); $.Fields: missing (expected [{'Name': 'profileArn', 'Message': 'Value does not match the required format'}], got None).
Cause 2 — CreateAgentOrganizationalReport (#task#2): same three keys missing; expected Fields [{'Name': 'label', 'Message': 'Value is too short'}].
Cause 3 — GetAgentOrganizationalReport (#task#3, cluster also covers wellarchitected-organizational-report-unknown-id-refusals#task#9): same three keys missing; expected Fields [{'Name': 'reportId', 'Message': 'Value does not match the required format'}].
Cause 4 — DeleteAgentOrganizationalReport (#task#4): same three keys missing; expected Fields [{'Name': 'reportId', 'Message': 'Value does not match the required format'}].
Cause 5 — GetAgentOrganizationalReportData (#task#5): same three keys missing; expected Fields [{'Name': 'format', 'Message': 'Value is not a permitted value'}]. The sibling step #task#6 (format omitted) expected Fields [{'Name': 'format', 'Message': 'Field is required'}] and the same Message/Reason.
Cause 6 — PutAgentPreferences (wellarchitected-agent-preferences-validation-refusals#task#2, affecting task#3 and task#4 too): same three keys missing; expected Fields [{'Name': 'preferences', 'Message': 'Value is too short'}].
In every case the fixed text is 'One or more fields failed validation' / 'FIELD_VALIDATION_FAILED' plus the per-constraint field diagnostic; the only request-derived values are the member names (profileArn, label, reportId, format, preferences).

## Steps to Reproduce
Replay the wellarchitected wire fixtures named in Issue-Trace/Issue-Step and Issue-Trace-Ids. By hand against the emulator: (1) PUT /api/v1/agent-organizational-profiles/not-an-arn — expect 400 with Message 'One or more fields failed validation', Reason 'FIELD_VALIDATION_FAILED' and Fields [{Name 'profileArn', Message 'Value does not match the required format'}]; the emulator returns 400 with none of those members. (2) POST /api/v1/agent-organizational-reports with label '' — expect the same envelope with Fields [{Name 'label', Message 'Value is too short'}]. (3) GET and (4) DELETE /api/v1/agent-organizational-reports/not-a-uuid — expect Fields [{Name 'reportId', Message 'Value does not match the required format'}]. (5) GET /api/v1/agent-organizational-reports/{uuid}/data?format=NOT_A_FORMAT — expect Fields [{Name 'format', Message 'Value is not a permitted value'}]; with format omitted expect Fields [{Name 'format', Message 'Field is required'}]. (6) PUT /api/v1/agent-preferences with preferences: [] — expect Fields [{Name 'preferences', Message 'Value is too short'}]. In all six the status is 400 but the body carries no Message, Reason or Fields.
