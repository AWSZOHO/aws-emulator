Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-agent-organizational-field-validation
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-agent-organizational-field-validation
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|stub:GetAgentOrganizationalReportData
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# Implement wellarchitected GetAgentOrganizationalReportData: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAgentOrganizationalReportData

## Description
`GetAgentOrganizationalReportData` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/ops/get_agent_organizational_report_data.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `GetAgentOrganizationalReportData` call, so each one unblocks only when `GetAgentOrganizationalReportData` works: `wellarchitected-agent-organizational-field-validation#task#6`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/ops/get_agent_organizational_report_data.rs`. Replaying the corpus, the emulator refused the `GetAgentOrganizationalReportData` call: status: expected 400, got 501
$.Fields: missing (expected [{'Message': 'Field is required', 'Name': 'format'}], got None)
$.Message: value_mismatch (expected 'One or more fields failed validation', got 'operation GET /api/v1/agent-organizational-reports/0140c998-d495-4e63-8b16-6aedee07c22a/data is not implemented in this emulator')
$.Reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)
$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'NotImplemented:http://internal.amazon.com/coral/com.amazonaws.wellarchitected/')

## Steps to Reproduce
Boot the wellarchitected emulator
Call GetAgentOrganizationalReportData and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
