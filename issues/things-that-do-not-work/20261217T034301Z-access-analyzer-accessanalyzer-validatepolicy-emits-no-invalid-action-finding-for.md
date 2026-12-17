Issue-Source: trace-sweep-divergence
Issue-Trace: accessanalyzer-validate-policy-unknown-action-in-action-list
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: accessanalyzer-validate-policy-unknown-action-in-action-list
Issue-Shape-Id: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Key: access-analyzer|ValidatePolicy|2xx->2xx|$.findings[*]
Issue-Finder-Service: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Trace-Services: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Commit: 3ff71696453674324afc293969f992a45d3bb552

# accessanalyzer ValidatePolicy emits no INVALID_ACTION finding for an unknown action in an Action list

> _Note: this issue was identified against the code base at commit `3ff71696453674324afc293969f992a45d3bb552`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidatePolicy

## Description
Cause 1 of 1 — an action name that does not exist draws no ERROR finding.

AWS: ValidatePolicy (Smithy: ValidatePolicy, POST /policy/validation, output `findings` @required -> ValidatePolicyFindingList) over a policy document whose statement `Action` list contains an action name that no service defines returns a finding for it: findingType ERROR, issueCode INVALID_ACTION, findingDetails "The action <action> does not exist." — the sentence is fixed text and <action> is the offending action string taken verbatim from the request's Action list — learnMoreLink pointing at the access-analyzer policy-check reference anchor for the invalid-action error, and `locations` resolving to the offending element: a path of [{value: 'Statement'}, {index: <statement index>}, {value: 'Action'}, {index: <element index>}] and a span whose start/end line, column and offset address the action string inside the submitted document (those numbers come from the submitted document's own layout, not from any one recording). Each finding member is modelled @required on ValidatePolicyFinding (findingDetails, findingType, issueCode, learnMoreLink, locations); the finding's content for this issue code is recorded behavior only.

Emulator: answers HTTP 200 with `findings` not containing the finding at all (`$.findings[0]: missing`), i.e. the document is reported clean.

Why: a client validating a policy before deploying it is told the document is valid when one of its granted actions does not exist, so it ships a statement that grants nothing and then debugs a permissions failure that policy validation was supposed to catch. Clients also lose the `locations` span they use to underline the offending token in an editor.

Fix: accessanalyzer's ValidatePolicy handler — the action-name validation in its finding generator (the INVALID_ACTION check), including location/span computation over the submitted document.

This is NOT covered by the already-open accessanalyzer ValidatePolicy issues: 20261216T210048Z-accessanalyzer-dynamodb-iam-sts-accessanalyzer-validatepolicy-emits-no-dynamodb-specific-policy-findings.md covers DynamoDB-specific findings and the INVALID_ARN_PREFIX/INVALID_ARN classification, 20261216T210048Z-accessanalyzer-iam-sts-accessanalyzer-validatepolicy-emits-no-condition-value-type-mismatch.md covers TYPE_MISMATCH_* condition values, and 20261127T121250Z-accessanalyzer-validatepolicy-dynamodb-finding-details-wording.md covers the wording of two DynamoDB condition-key findings the emulator does emit. None of them carries this replay key or the INVALID_ACTION check.

Traces: accessanalyzer-validate-policy-unknown-action-in-action-list#task#1.

## Evidence
replay_wire_corpus (trace set simparity-wire-aws-v1), fixture accessanalyzer-validate-policy-unknown-action-in-action-list, step task#1, verdict mismatch, status expected 200 / got 200:

  $.findings[0]: missing
    expected {'findingDetails': 'The action s3:GetObjectFooBar does not exist.',
              'findingType': 'ERROR',
              'issueCode': 'INVALID_ACTION',
              'learnMoreLink': 'https://docs.aws.amazon.com/IAM/latest/UserGuide/access-analyzer-reference-policy-checks.html#access-analyzer-reference-policy-checks-error-invalid-action',
              'locations': [{'path': [{'value': 'Statement'}, {'index': 0}, {'value': 'Action'}, {'index': 0}],
                             'span': {'start': {...}, 'end': {...}}}]}
    got None

('s3:GetObjectFooBar' and the span's line/column/offset numbers are this recording's values filling the template — the requirement is the fixed sentence 'The action <action> does not exist.', the ERROR/INVALID_ACTION pair, the invalid-action learnMoreLink anchor, and a locations entry addressing the offending Action element of the submitted document.)

Model reference: Smithy ValidatePolicy output findings @required -> ValidatePolicyFindingList; ValidatePolicyFinding{findingDetails @required, findingType @required, issueCode @required, learnMoreLink @required, locations @required}.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST /policy/validation (ValidatePolicy) with policyType=IDENTITY_POLICY and a policy document whose first statement's Action list contains a non-existent action name (e.g. an s3 action with a bogus suffix).
3. Observe HTTP 200 with findings == [] (no entry for the bogus action), where AWS returns a finding (ERROR, INVALID_ACTION, 'The action <action> does not exist.') whose locations entry addresses Statement[0].Action[0] with the span of that action string in the submitted document.
