Issue-Source: trace-sweep-divergence
Issue-Trace: accessanalyzer-list-findings-sort-order-enum
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: accessanalyzer-list-findings-sort-order-enum accessanalyzer-start-resource-scan-validation-errors
Issue-Shape-Id: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Key: access-analyzer|ListFindings|4xx->2xx|$.message
Issue-Key: access-analyzer|ListFindings|4xx->2xx|$.reason
Issue-Key: access-analyzer|ListFindings|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: access-analyzer|ListFindings|4xx->2xx|status
Issue-Key: access-analyzer|ListFindings|4xx->4xx|$.reason
Issue-Key: access-analyzer|ListFindings|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: access-analyzer|StartResourceScan|4xx->4xx|$.message
Issue-Key: access-analyzer|StartResourceScan|4xx->4xx|$.reason
Issue-Key: access-analyzer|StartResourceScan|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: access-analyzer|StartResourceScan|4xx->2xx|$
Issue-Key: access-analyzer|StartResourceScan|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: access-analyzer|StartResourceScan|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Trace-Services: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Commit: 3ff71696453674324afc293969f992a45d3bb552

# access-analyzer validation refusals diverge (4 causes): invalid members accepted with 200 and ValidationException omits the required reason

> _Note: this issue was identified against the code base at commit `3ff71696453674324afc293969f992a45d3bb552`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFindings

## Description
Four distinct causes in the same fault family: access-analyzer's input-validation layer either does not refuse a request AWS refuses (answering 200 for an invalid member) or, when it does refuse, serialises a ValidationException body that is not the one AWS sends (the required `reason` member is absent, and the pattern-violation message is worded in a different form). A client that keys off HTTP status, error code or `reason` therefore cannot tell a rejected request from an accepted one. All four causes MUST be closed before this issue is submitted.

Note on the `reason` token: the on-disk model lists ValidationExceptionReason as enum values `unknownOperation|cannotParse|fieldValidationFailed|other|notSupported` (Smithy: com.amazonaws.accessanalyzer#ValidationExceptionReason), but the recorded AWS responses in all four causes carry the enum NAME form, `FIELD_VALIDATION_FAILED`. The recording is authoritative for the wire value — do not 'correct' it to `fieldValidationFailed`.

Cause 1 of 4 — ListFindings accepts a `sort.attributeName` AWS rejects.
AWS: ListFindings (Smithy: ListFindings, input member `sort` -> SortCriteria.attributeName, errors include ValidationException @httpError 400) refuses a `sort.attributeName` that is not one of the attributes a finding listing can be ordered by, with HTTP 400, error type ValidationException, body `message` = "Invalid sort.attributeName" (fixed text; the member name is the request member that failed) and `reason` = "FIELD_VALIDATION_FAILED". Recorded behavior only for which names are outside the accepted set; the refusal shape is modelled.
Emulator: answers HTTP 200 with a normal ListFindingsResponse — no `message`, no `reason`, and no `x-amzn-errortype` header at all. services/service-com-amazonaws-accessanalyzer-accessanalyzer/src/ops/list_findings.rs:498-531 (`sort_order`) only refuses a name that `SortAttribute::parse` cannot resolve, and its accepted set (every FILTERABLE_FINDING_MEMBER plus createdAt/analyzedAt/updatedAt plus map-valued members addressed at a key) is wider than AWS's, so names AWS rejects fall through and are silently used as a sort key.
Why: a client that mistypes or uses an unsupported sort attribute gets HTTP 200 and a list sorted by something other than what it asked for, instead of the 400 that would surface the bug. Ordering silently differs from AWS for the same request.
Fix: ListFindings' validation of the `sort` member — narrow the accepted `attributeName` set to the one AWS accepts and refuse the rest with the operation's ValidationException.
Traces: accessanalyzer-list-findings-sort-order-enum#task#4 (and task#5).

Cause 2 of 4 — ListFindings' ValidationException body omits the required `reason`.
AWS: when ListFindings does refuse a `sort.attributeName`, the 400 body carries BOTH `message` and `reason` = "FIELD_VALIDATION_FAILED" (Smithy: ValidationException.message @required, ValidationException.reason @required, target ValidationExceptionReason), and an `x-amzn-errortype` header whose recorded value the fixture matches by shape rather than literally.
Emulator: status 400 and `message` are right, but `reason` is absent from the JSON body, and the `x-amzn-errortype` header is the bare string `ValidationException`, which does not match the recorded header's shape. Hypothesis: AWS qualifies the header with the service's Coral namespace (`ValidationException:<namespace-uri>`) rather than sending the bare type name; the recording is the only evidence of its form.
Why: `reason` is a @required member, so an SDK deserialising this error sees a structurally invalid ValidationException; a client that branches on `reason` (FIELD_VALIDATION_FAILED vs notSupported vs cannotParse) cannot classify the failure at all, and one that reads `x-amzn-errortype` to route the error gets a value in a different form from AWS's.
Fix: the ValidationException construction/serialisation shared by access-analyzer's operations (`crate::state::field_validation_exception` and the error serializer) — populate the required `reason` and emit `x-amzn-errortype` in AWS's form.
Traces: accessanalyzer-list-findings-sort-order-enum#task#6 (and task#7).

Cause 3 of 4 — StartResourceScan reports an `analyzerArn` pattern violation in the wrong message form.
AWS: StartResourceScan.analyzerArn is @required with @pattern ^[^:]*:[^:]*:[^:]*:[^:]*:[^:]*:analyzer/.{1,255}$ (Smithy: StartResourceScan input member analyzerArn -> AnalyzerArn). An ARN that does not match is refused with HTTP 400 ValidationException whose `message` is the constraint-violation form `[ECMA 262 regex "<the member's pattern>" does not match input string "<the offending value from the request>"]` — the bracketed sentence and the literal words `ECMA 262 regex` / `does not match input string` are fixed text; the pattern comes from the model and the input string from the request — together with `reason` = "FIELD_VALIDATION_FAILED".
Emulator: status 400 is right but the message is a different template entirely — "1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" (the SSM/EC2-style constraint wording) — and `reason` is again missing, with the bare `ValidationException` errortype header.
Why: the message text is a requirement of the error class; a client or test asserting on AWS's constraint-violation wording, or a human reading the message, sees a different sentence for the same violation, and `reason` is absent so the error is not even a valid ValidationException.
Fix: the request-validation/serialisation layer that renders @pattern violations for access-analyzer (the generated constraint check and its ValidationException message template), not StartResourceScan's handler body.
Traces: accessanalyzer-start-resource-scan-validation-errors#task#3 (and task#4, task#5, task#6).

Cause 4 of 4 — StartResourceScan accepts a `resourceArn` AWS refuses, answering 200.
AWS: StartResourceScan.resourceArn is @required with @pattern ^arn:[^:]*:[^:]*:[^:]*:[^:]*:.*$; a value that satisfies that pattern but is still not a resource ARN the operation will scan is refused with HTTP 400 ValidationException, `message` = "Invalid resourceArn" (fixed text naming the request member that failed) and `reason` = "FIELD_VALIDATION_FAILED". Recorded behavior only for which pattern-satisfying ARNs are refused; the error and its 400 are modelled (Smithy: StartResourceScan errors include ValidationException @httpError 400).
Emulator: answers HTTP 200 with an empty body (StartResourceScan's output shape is Unit) and no `x-amzn-errortype`, i.e. it reports the scan as started for a resource ARN AWS will not scan.
Why: a caller is told a scan was started that AWS would have rejected; it then polls or waits for findings that will never appear, and the invalid ARN is never surfaced.
Fix: StartResourceScan's handler/validation — validate `resourceArn` beyond the bare @pattern and refuse with the operation's ValidationException.
Traces: accessanalyzer-start-resource-scan-validation-errors#task#7.

## Evidence
replay_wire_corpus (trace set simparity-wire-aws-v1), one cluster per cause:

Cause 1 — fixture accessanalyzer-list-findings-sort-order-enum, step task#4 (affected: task#4, task#5), verdict mismatch:
  status: expected 400, got 200
  $.message: missing (expected 'Invalid sort.attributeName', got None)
  $.reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)

Cause 2 — fixture accessanalyzer-list-findings-sort-order-enum, step task#6 (affected: task#6, task#7), verdict mismatch:
  $.reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')
  (status 400 and $.message matched, so the refusal itself is right and only the body/header are wrong)

Cause 3 — fixture accessanalyzer-start-resource-scan-validation-errors, step task#3 (affected: task#3..task#6), verdict mismatch:
  $.message: value_mismatch
    expected: [ECMA 262 regex "^[^:]*:[^:]*:[^:]*:[^:]*:[^:]*:analyzer/.{1,255}$" does not match input string "<analyzerArn from the request>"]
    got:      1 validation error detected: Value '<analyzerArn from the request>' at 'analyzerArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[^:]*:[^:]*:[^:]*:[^:]*:[^:]*:analyzer/.{1,255}$
  $.reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')

Cause 4 — fixture accessanalyzer-start-resource-scan-validation-errors, step task#7, verdict mismatch:
  status: expected 400, got 200
  $: empty_body (expected {'message': 'Invalid resourceArn', 'reason': 'FIELD_VALIDATION_FAILED'}, got {})
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)

Model references: Smithy ListFindings (POST /finding) input sort -> SortCriteria{attributeName,orderBy}, errors include ValidationException @httpError 400; StartResourceScan (POST /resource/scan) input analyzerArn @required @pattern ^[^:]*:[^:]*:[^:]*:[^:]*:[^:]*:analyzer/.{1,255}$ and resourceArn @required @pattern ^arn:[^:]*:[^:]*:[^:]*:[^:]*:.*$; ValidationException{message @required, reason @required -> ValidationExceptionReason, fieldList}.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. Cause 1: POST /finding (ListFindings) with a valid analyzerArn and a `sort.attributeName` that is not one of AWS's sortable finding attributes. Observe HTTP 200 with a findings page instead of HTTP 400 ValidationException {message: 'Invalid sort.attributeName', reason: 'FIELD_VALIDATION_FAILED'}.
3. Cause 2: POST /finding with a `sort.attributeName` the emulator DOES reject. Observe HTTP 400 with `message` but no `reason`, and x-amzn-errortype: ValidationException instead of AWS's qualified form.
4. Cause 3: POST /resource/scan (StartResourceScan) with an analyzerArn that violates ^[^:]*:[^:]*:[^:]*:[^:]*:[^:]*:analyzer/.{1,255}$ (e.g. an ARN whose last field is not analyzer/<name>). Observe the '1 validation error detected: ...' message instead of AWS's '[ECMA 262 regex "..." does not match input string "..."]', and a body with no `reason`.
5. Cause 4: POST /resource/scan with an analyzerArn that is valid and a resourceArn that satisfies ^arn:...:.*$ but is not a scannable resource ARN. Observe HTTP 200 with an empty body instead of HTTP 400 {message: 'Invalid resourceArn', reason: 'FIELD_VALIDATION_FAILED'}.
