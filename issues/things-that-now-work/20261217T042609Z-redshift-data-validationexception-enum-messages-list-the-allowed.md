Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-data-execute-statement-result-format-enum-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-data-execute-statement-result-format-enum-edge redshiftdata-batch-execute-statement-format-and-mode-enum-edges redshiftdata-list-statements-filter-value-edges
Issue-Shape-Id: com.amazonaws.redshiftdata#RedshiftData
Issue-Key: redshift-data|ExecuteStatement|4xx->4xx|$.message
Issue-Key: redshift-data|BatchExecuteStatement|4xx->4xx|$.message
Issue-Key: redshift-data|ListStatements|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.redshiftdata#RedshiftData
Issue-Trace-Services: com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: b8bb5f1cf1af18eeb2603e9a8905a20384acf419

# redshift-data ValidationException enum messages list the allowed value set in the wrong order (3 causes)

> _Note: this issue was identified against the code base at commit `b8bb5f1cf1af18eeb2603e9a8905a20384acf419`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Three net-new causes, all the same root fault: when an enum-typed member is given a value outside its value set, the emulator returns the correct 400 ValidationException with the correct constraint sentence, but renders the "Member must satisfy enum value set" list in the Smithy model's declaration order instead of the fixed order AWS emits for that member. The constraint list is fixed text of the message, so a client that matches or displays it sees a different message than AWS produces.

Cause 1 of 3 — ExecuteStatement.resultFormat (fixture redshift-data-execute-statement-result-format-enum-edge, step task#1).
  AWS: Smithy: ExecuteStatement.ResultFormat targets ResultFormatString (enum values JSON, CSV); modeled error ValidationException (client, httpError 400, member Message, "The Amazon Redshift Data API operation failed due to invalid input."). The model does not state the message text, so the wording is recorded behavior only: HTTP 400 with body member `message` = "1 validation error detected: Value '<value>' at 'resultFormat' failed to satisfy constraint: Member must satisfy enum value set: [CSV, JSON]". Fixed text is everything except `<value>`, which is the rejected value echoed from the request; the bracketed list [CSV, JSON] is fixed text, in that order, and is NOT the model's declaration order (JSON, CSV).
  Emulator: HTTP 400, same sentence, but the list is rendered "[JSON, CSV]" — i.e. the model's declaration order.
  Why: a client asserting on, logging or regex-matching the AWS validation message for an unsupported result format gets a string AWS never emits; message-equality test suites and operator runbooks that quote the AWS wording fail against the emulator even though the status and error shape are right.
  Fix: the shared enum-constraint message formatter used by redshift-data request validation — it must emit a per-member fixed ordering for the allowed-value list rather than iterating the enum's model order.
  Traces: redshift-data-execute-statement-result-format-enum-edge#task#1 (cluster also covers task#2).

Cause 2 of 3 — BatchExecuteStatement.resultFormat (fixture redshiftdata-batch-execute-statement-format-and-mode-enum-edges, step task#1).
  AWS: Smithy: BatchExecuteStatement.ResultFormat targets ResultFormatString (JSON, CSV); ExecutionMode targets ExecutionMode (TRANSACTION, AUTO_COMMIT); modeled error ValidationException (client, 400). Recorded behavior only for the text: HTTP 400 with `message` = "1 validation error detected: Value '<value>' at 'resultFormat' failed to satisfy constraint: Member must satisfy enum value set: [CSV, JSON]".
  Emulator: HTTP 400 with the list rendered "[JSON, CSV]".
  Why: same as cause 1, on the batch entry point; the cluster spans four steps of this fixture (the format and execution-mode enum edges), so every enum refusal on this operation carries the wrong allowed-value ordering.
  Fix: same formatter, reached from BatchExecuteStatement's input validation.
  Traces: redshiftdata-batch-execute-statement-format-and-mode-enum-edges#task#1 (cluster also covers task#2, task#4, task#5).

Cause 3 of 3 — ListStatements.status (fixture redshiftdata-list-statements-filter-value-edges, step task#2).
  AWS: Smithy: ListStatements.Status targets StatusString, whose values are SUBMITTED, PICKED, STARTED, FINISHED, ABORTED, FAILED, ALL; modeled error ValidationException (client, 400). Recorded behavior only for the text: HTTP 400 with `message` = "1 validation error detected: Value '<value>' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [PICKED, ALL, STARTED, ABORTED, FINISHED, SUBMITTED, FAILED]". Fixed text is everything but `<value>` (the rejected filter value from the request); the bracketed list is fixed text in that exact order, which is neither the model's declaration order nor alphabetical.
  Emulator: HTTP 400 with the list rendered "[SUBMITTED, PICKED, STARTED, FINISHED, ABORTED, FAILED, ALL]" — the model's declaration order.
  Why: a client filtering statements with a status value AWS does not accept (for example a plausible-looking COMPLETED) is told the allowed set in an order AWS never uses, so any assertion or snapshot of the AWS message diverges.
  Fix: same formatter / ListStatements input validation.
  Traces: redshiftdata-list-statements-filter-value-edges#task#2.

No open issue covers this: the replay reports owned_by empty for all three clusters, and the existing redshift-data message-wording issues (20261216T232658Z-redshift-data-4-net-new-causes-liststatements-omits, 20261216T115908Z-redshift-data-every-statement-authenticated-by-a-redshift) concern statement results, UNLOAD and secret-based login, not enum-constraint message rendering.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 96.1%, 8 mismatched steps of 207).

Cause 1 — redshift-data|ExecuteStatement|status=400->400|keys=$.message, 2 steps affected:
  expected status 400, actual 400 (status and error class correct)
  $.message: value_mismatch
    expected "1 validation error detected: Value 'XML' at 'resultFormat' failed to satisfy constraint: Member must satisfy enum value set: [CSV, JSON]"
    actual   "1 validation error detected: Value 'XML' at 'resultFormat' failed to satisfy constraint: Member must satisfy enum value set: [JSON, CSV]"

Cause 2 — redshift-data|BatchExecuteStatement|status=400->400|keys=$.message, 4 steps affected:
  expected status 400, actual 400
  $.message: value_mismatch
    expected "...at 'resultFormat' failed to satisfy constraint: Member must satisfy enum value set: [CSV, JSON]"
    actual   "...at 'resultFormat' failed to satisfy constraint: Member must satisfy enum value set: [JSON, CSV]"

Cause 3 — redshift-data|ListStatements|status=400->400|keys=$.message, 1 step affected:
  expected status 400, actual 400
  $.message: value_mismatch
    expected "1 validation error detected: Value 'COMPLETED' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [PICKED, ALL, STARTED, ABORTED, FINISHED, SUBMITTED, FAILED]"
    actual   "1 validation error detected: Value 'COMPLETED' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [SUBMITTED, PICKED, STARTED, FINISHED, ABORTED, FAILED, ALL]"

('XML' and 'COMPLETED' are the values the recorded requests sent; they are the variable part of the message. The bracketed value sets are the fixed part and are what diverges.)

Model checked with smithy_query on services/service-com-amazonaws-redshiftdata-redshiftdata/smithy-model/com-amazonaws-redshiftdata-redshiftdata.json: ResultFormatString values [JSON, CSV]; StatusString values [SUBMITTED, PICKED, STARTED, FINISHED, ABORTED, FAILED, ALL] — confirming the emulator is echoing declaration order while AWS emits a different fixed order per member.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus against the built emulator.
2. Cause 1: replay fixture redshift-data-execute-statement-result-format-enum-edge, step task#1 — ExecuteStatement with a ResultFormat value outside {JSON, CSV}. Compare $.message against the recorded response: the allowed-value list must read "[CSV, JSON]".
3. Cause 2: replay fixture redshiftdata-batch-execute-statement-format-and-mode-enum-edges, step task#1 (cluster also task#2, task#4, task#5) — BatchExecuteStatement with an out-of-set ResultFormat/ExecutionMode. Same check on $.message.
4. Cause 3: replay fixture redshiftdata-list-statements-filter-value-edges, step task#2 — ListStatements with Status outside StatusString. $.message must list "[PICKED, ALL, STARTED, ABORTED, FINISHED, SUBMITTED, FAILED]".
5. All three must return HTTP 400 with the message's bracketed value set in AWS's fixed per-member order; today each returns the Smithy declaration order.
