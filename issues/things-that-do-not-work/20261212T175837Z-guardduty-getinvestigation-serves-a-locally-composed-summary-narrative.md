Issue-Source: trace-sweep-divergence
Issue-Trace: guardduty-tagging-created-with-tags
Issue-Step: setup#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: guardduty-tagging-created-with-tags guardduty-tagging-round-trip
Issue-Shape-Id: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Key: guardduty|GetInvestigation|2xx->2xx|$.investigation.summary
Issue-Finder-Service: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Trace-Services: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Commit: 061c4bfc647a610d6dcd727e2092adb9e107f3bf

# guardduty GetInvestigation serves a locally composed Summary narrative that diverges from the recorded investigation summary

> _Note: this issue was identified against the code base at commit `061c4bfc647a610d6dcd727e2092adb9e107f3bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInvestigation

## Description
ONE cause (Cause 1 of 1).

Cause 1 of 1: `GetInvestigation` answers HTTP 200 with an `Investigation$Summary` whose value diverges from the summary the recorded AWS response carries at the same step. Fixture `guardduty-tagging-created-with-tags`, step `setup#4` (same cause in `guardduty-tagging-round-trip#setup#4`; replay cluster key `service=guardduty|GetInvestigation|status=200->200|keys=$.investigation.summary`).

AWS: Smithy — `GetInvestigation` GET /detector/{DetectorId}/investigation/{InvestigationId}, success 200, output `GetInvestigationResponse$Investigation` (jsonName `investigation`, required). `Investigation$Summary` (jsonName `summary`) targets `InvestigationSummaryText`, @length min 0 max 262144, documented as "A summary of the investigation results as text, up to 262,144 characters. Returned only when the investigation status is COMPLETED. When you set SummaryFormat to STRUCTURED, the summary is returned in SummaryData instead, unless it isn't available in a structured form, in which case it's returned in this field." The model says nothing further about the TEXT's form, so beyond that this is recorded behavior only: at this step the recording answers 200 and carries a summary whose exact prose the fixture does not assert literally — it is held shape-only (the replay prints the expected side as `<shaped-not-asserted>`), i.e. what is required is a summary of the recorded SHAPE for a COMPLETED investigation of this subject. No error code and no error message are involved: both sides are 200.

Emulator: answers 200 but the value at `$.investigation.summary` is flagged `value_mismatch`. The served value is the emulator's own narrative, composed in-process from stored state rather than being the investigation summary the recording shapes: a fixed sequence of plain-prose paragraphs — what was investigated and the prompt it answered, what the pass analysed, which resources were implicated, the risk/confidence assessment, then the recommended actions, each from the emulator's own sentence templates. In the replayed run it reads (verbatim from the replay output, newlines collapsed): "GuardDuty investigated the findings of account <account> in the <region> Region, in answer to the request \"Analyze findings in my account\". / The investigation analysed no findings: GuardDuty had produced none for the subject over the window the pass queried. / No resource was implicated: the investigation analysed no findings, so there was nothing for them to affect. / GuardDuty assessed the activity as Info risk with Unknown confidence: No findings available to investigate. ... / GuardDuty recommends the following. Keep GuardDuty enabled so later activity is analysed. ... The priority of this action is STRATEGIC. Its category is ENABLE_PROTECTION."

Which parts of that text are fixed and which are values: the sentence templates, the "analysed no findings" sentence, the "No resource was implicated" sentence, the "GuardDuty assessed the activity as <level> risk with <confidence> confidence" frame and the "GuardDuty recommends the following."/"The priority of this action is <priority>."/"Its category is <category>." frames are the emulator's FIXED text; the account id, the Region, the quoted trigger prompt, the risk level, the confidence and the recommendation titles are values taken from the request and from state. The account id (`000000000000`) and the Region are environment values and are NOT the divergence — do not chase them; the divergence is the summary text itself, which no recorded value can be substituted into.

Hypothesis (not stated by the model or the recording): the renderer cannot produce a summary of the recorded shape by construction — it deliberately emits only sentences, documenting "no headings, no bullet list and no numbered list, nothing a reader has to parse as markup", and it renders the text FROM the structured summary the same pass builds. A second possibility, also a hypothesis, is that the pass itself read no findings for the subject and so collapsed the assessment to Info/Unknown with the "analysed no findings" wording, where the recorded summary reports a substantive assessment.

Why this matters: `Investigation$Summary` is the human-readable product of an investigation and the only result a client gets for the default (text) `SummaryFormat`. A client that renders it, searches it, or asserts on its shape — a console-style display, a downstream text/LLM step, a test that checks the summary reports the analysed findings and the assessment — receives a summary GuardDuty does not produce for that investigation, so the emulator passes a step a real client would read as a different answer. Nothing in the status or the error channel signals it: the call looks successful.

Fix: the Summary rendering for this operation — the text-summary component of the investigation state (the renderer feeding `Investigation$Summary`) and its use in the `GetInvestigation` handler, which selects the text projection when `SummaryFormat` is absent or `STRING`. The structured projection (`SummaryData`) is built from the same pass, so whatever changes must keep the two formats reporting the same conclusions. No other open guardduty issue covers this: the only open guardduty issues are the `Delete{Threat,Trusted}EntitySet` lifecycle issue (20261211T194243Z) and a CloudFormation MalwareProtectionPlan resource-type issue (20261209T081705Z), neither of which touches investigations or this replay key.

Traces: guardduty-tagging-created-with-tags#setup#4 (representative), guardduty-tagging-round-trip#setup#4.

## Evidence
Replay cluster (verdict `mismatch`, affected_count 2, no stub_path, no owned_by):

  service: guardduty
  operation: GetInvestigation
  fixture_id: guardduty-tagging-created-with-tags
  step_key: setup#4
  expected_status: 200   actual_status: 200
  divergence_key: service=guardduty|GetInvestigation|status=200->200|keys=$.investigation.summary
  affected: guardduty-tagging-created-with-tags#setup#4, guardduty-tagging-round-trip#setup#4
  detail: $.investigation.summary: value_mismatch (expected '<shaped-not-asserted>', got 'GuardDuty investigated the findings of account 000000000000 in the us-west-2 Region, in answer to the request "Analyze findings in my account".\n\nThe investigation analysed no findings: GuardDuty had produced none for the subject over the window the pass queried.\n\nNo resource was implicated: the investigation analysed no findings, so there was nothing for them to affect.\n\nGuardDuty assessed the activity as Info risk with Unknown confidence: No findings available to investigate. No GuardDuty findings had been produced for this account and Region when the investigation ran, so no threat activity could be assessed and the risk is Info.\n\nGuardDuty recommends the following. Keep GuardDuty enabled so later activity is analysed. The pass read no findings, so there is nothing to respond to; coverage is what makes later activity analysable. The priority of this action is STRATEGIC. Its category is ENABLE_PROTECTION.')

Expected (AWS, recording): 200 with `investigation.summary` carrying the investigation's summary text, asserted by shape only.
Actual (emulator): 200 with `investigation.summary` carrying the emulator's own composed narrative, which fails that assertion.

Model evidence (smithy_query, services/service-com-amazonaws-guardduty-guarddutyapiservice/smithy-model/com-amazonaws-guardduty-guarddutyapiservice.json):
- operation GetInvestigation: GET /detector/{DetectorId}/investigation/{InvestigationId}, 200; errors AccessDeniedException(403), BadRequestException(400), InternalServerErrorException(500), ResourceNotFoundException(404).
- Investigation$Summary -> InvestigationSummaryText, @length 0..262144, jsonName `summary`; doc as quoted in the description.

Emulator-side citations (for the fixer, not part of the requirement):
- services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/get_investigation.rs:210-268 — text vs STRUCTURED projection choice and `summary: analysis.map(|a| a.summary.clone())`.
- services/service-com-amazonaws-guardduty-guarddutyapiservice/src/state/investigation_summary_text.rs:58-79 (paragraph assembly), :84-112 ("GuardDuty investigated ..." opener), :275-325 ("No resource was implicated ..."), :334-351 ("GuardDuty assessed the activity as ..."), :357-438 ("GuardDuty recommends the following. ..."), :442-446 ("The investigation analysed no findings ...").
- services/service-com-amazonaws-guardduty-guarddutyapiservice/src/state/investigations.rs:20-26 — the emulator-chosen 500 ms RUNNING->COMPLETED transition that makes the summary available on this read.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator (cargo run -p aws-emulator-router).
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1): replay_wire_corpus().
3. Watch fixture `guardduty-tagging-created-with-tags`, step `setup#4` (and `guardduty-tagging-round-trip`, step `setup#4`): both are GET /detector/{DetectorId}/investigation/{InvestigationId} against guardduty in us-west-2 after the fixture's setup created the detector and the investigation.
4. Compare the 200 response body's `investigation.summary` with the recorded one: the step is reported `mismatch` with `$.investigation.summary: value_mismatch`, the emulator serving its own five-paragraph narrative ("GuardDuty investigated the findings of account ... / The investigation analysed no findings ... / No resource was implicated ... / GuardDuty assessed the activity as Info risk with Unknown confidence ... / GuardDuty recommends the following ...").
5. Every other asserted member of the same response (status, investigationId, triggerPrompt, riskLevel, risk, confidence, timestamps) passes, so the divergence is isolated to the summary text.
