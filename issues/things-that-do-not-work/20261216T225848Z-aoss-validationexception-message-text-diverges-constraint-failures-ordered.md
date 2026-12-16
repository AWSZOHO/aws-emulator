Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchserverless-cancel-ingestion-job-length-maximums
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchserverless-cancel-ingestion-job-length-maximums opensearchserverless-update-collection-group-length-maximums
Issue-Shape-Id: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Key: aoss|CancelIngestionJob|4xx->4xx|$.message
Issue-Key: aoss|UpdateCollectionGroup|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Trace-Services: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Commit: 8835da7893412b2914409d308a74c9408138da0f

# aoss ValidationException message text diverges: constraint failures ordered wrong and offending value truncated

> _Note: this issue was identified against the code base at commit `8835da7893412b2914409d308a74c9408138da0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelIngestionJob

## Description
2 net-new causes. The emulator rejects over-long OpenSearch Serverless input members with the correct HTTP status (400) and the correct error class (ValidationException), but composes the `message` body differently from AWS. The AWS validation message is a requirement, not a per-run value: its fixed text is the `N validation error(s) detected: ` preamble and the per-failure template `Value '<value>' at '<memberName>' failed to satisfy constraint: <constraint phrase>`, joined by `; `. Only the value, the member name and the limit come from the request and the model. Both causes below are defects in how that string is assembled.

Cause 1 of 2 - CancelIngestionJob: per-member constraint failures are emitted in the wrong order.
AWS: Smithy: CancelIngestionJob.collectionId is @required with @length(min:3, max:40) AND @pattern("^[a-z0-9]{3,40}$"); error ValidationException (client, httpError 400). A single member that violates both constraints produces TWO failure clauses in one message, and AWS orders them length-constraint first, pattern-constraint second: `2 validation errors detected: Value '<value>' at 'collectionId' failed to satisfy constraint: Member must have length less than or equal to 40; Value '<value>' at 'collectionId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{3,40}`. Fixed text: the preamble, the `Value ... at ... failed to satisfy constraint: ` template, `Member must have length less than or equal to `, `Member must satisfy regular expression pattern: `. Variable parts: the rejected value (from the request), the member name `collectionId`, the limit `40` and the pattern body, both from the model.
Emulator: returns 400 ValidationException with both clauses present but transposed - the pattern clause is emitted first and the length clause second (`... failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{3,40}; Value ... failed to satisfy constraint: Member must have length less than or equal to 40`).
Why: clients and test harnesses that assert on the refusal message - matching the first reported constraint, or comparing the whole string - see a message AWS never produces, so a correctly-refused request is reported as refused for the wrong reason. The message is part of the error contract.
Fix: the shared input-validation layer for this service - the component that collects per-member constraint failures and renders them into the ValidationException message must evaluate/emit constraints in AWS's order (length before pattern) for a member that fails both, and must count them in that same order for the `N validation errors detected` preamble.
Traces: opensearchserverless-cancel-ingestion-job-length-maximums#task#1.

Cause 2 of 2 - UpdateCollectionGroup: the offending value is truncated instead of echoed in full.
AWS: Smithy: UpdateCollectionGroup.description targets String with @length(max:1000); error ValidationException (client, httpError 400). AWS echoes the rejected value in the message in full, however long it is: `1 validation error detected: Value '<the complete rejected value>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1000`. Fixed text: the preamble and the `Value ... at 'description' failed to satisfy constraint: Member must have length less than or equal to ` template; variable parts: the complete value from the request and the limit `1000` from the model.
Emulator: returns 400 ValidationException whose message truncates the echoed value after roughly 256 characters and splices in an emulator-internal marker of the form `... [<n> bytes]` before closing the quote, so the message carries a byte-count annotation that is not part of any AWS error message.
Why: a client that parses the message to recover which value was rejected gets a mangled value, and any assertion on the message text fails against the emulator while passing against AWS. The `[<n> bytes]` marker is emulator diagnostics leaking onto the wire.
Fix: the same validation-message rendering component - remove the value-echo truncation/elision for constraint messages so the full request value is interpolated verbatim.
Traces: opensearchserverless-update-collection-group-length-maximums#task#2 (also #task#5).

## Evidence
Cause 1 - fixture opensearchserverless-cancel-ingestion-job-length-maximums, step task#1, CancelIngestionJob, status 400 expected and 400 observed, divergence on $.message:
  expected: "2 validation errors detected: Value 'ccc...' at 'collectionId' failed to satisfy constraint: Member must have length less than or equal to 40; Value 'ccc...' at 'collectionId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{3,40}"
  actual:   "2 validation errors detected: Value 'ccc...' at 'collectionId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{3,40}; Value 'ccc...' at 'collectionId' failed to satisfy constraint: Member must have length less than or equal to 40"
  (clause order transposed; divergence_key service=aoss|CancelIngestionJob|status=400->400|keys=$.message)

Cause 2 - fixture opensearchserverless-update-collection-group-length-maximums, steps task#2 and task#5, UpdateCollectionGroup, status 400 expected and 400 observed, divergence on $.message:
  expected: "1 validation error detected: Value '<1001-character value>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1000" with the value echoed in full
  actual:   same sentence but the value is cut short and followed by the literal marker "... [1001 bytes]" before the closing quote
  (divergence_key service=aoss|UpdateCollectionGroup|status=400->400|keys=$.message, affected_count 2)

## Steps to Reproduce
1. Replay fixture opensearchserverless-cancel-ingestion-job-length-maximums against the emulator and inspect step task#1: call CancelIngestionJob with a collectionId that is both longer than 40 characters and outside ^[a-z0-9]{3,40}$ (e.g. 41 repeated characters). Compare the ValidationException message's clause order against the recorded response - the length clause must come first.
2. Replay fixture opensearchserverless-update-collection-group-length-maximums, steps task#2 and task#5: call UpdateCollectionGroup with a valid id and a description of 1001 characters. Compare the ValidationException message against the recording - the whole 1001-character value must appear between the single quotes with no "... [N bytes]" marker.
