Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.kinesis-esm-exists-false-filter-passes-only-records-without-the-top-level-leaf lambda.sqs-esm-exists-false-filter-invokes-only-bodies-lacking-the-field lambda.esm-encrypted-filter-criteria-plaintext-needs-a-key-policy-decrypt-grant
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.kinesis-esm-exists-false-filter-passes-only-records-without-the-top-level-leaf|run#39|AssertionError|assert set(seen) == _ADMITTED, (
Issue-Key: lambda.sqs-esm-exists-false-filter-invokes-only-bodies-lacking-the-field|run#28|AssertionError|assert set(labels) == expected, (
Issue-Key: lambda.esm-encrypted-filter-criteria-plaintext-needs-a-key-policy-decrypt-grant|run#31|AssertionError|assert "FilterCriteria" not in hidden, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# lambda event source mappings: an exists:false filter matches records that carry the field, and encrypted FilterCriteria are readable without kms:Decrypt

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Two net-new causes in event-source-mapping filtering.

Cause 1 of 2: an `exists: false` filter rule matches records that do carry the leaf.
AWS: recorded behavior only — an `{"field": [{"exists": false}]}` rule passes only records in which the top-level leaf is absent; a record whose leaf is present (including one whose value is null) does not match, and a body with no fields at all does match.
Emulator: for Kinesis the function was handed ['drop-null', 'keep-absent', 'keep-last', 'keep-nested-only'] where only ['keep-absent', 'keep-last', 'keep-nested-only'] should pass — the explicit-null record was delivered. For SQS the mapping invoked for ['closer', 'opener', 'owner-absent', 'owner-only-nested'] while the rule matches only those plus 'plain text with no fields' — the fieldless body was withheld and present-field bodies were delivered.
Why: a filter written to exclude records silently delivers them (and withholds ones it should deliver), so a consumer processes events AWS would never hand it.
Fix: the FilterCriteria evaluator's `exists` operator in the event-source-mapping poller.
Traces: lambda.kinesis-esm-exists-false-filter-passes-only-records-without-the-top-level-leaf; lambda.sqs-esm-exists-false-filter-invokes-only-bodies-lacking-the-field

Cause 2 of 2: encrypted FilterCriteria are returned in plaintext to a caller the key policy does not allow to Decrypt.
AWS: recorded behavior only — when a mapping's FilterCriteria are encrypted with a customer key, a caller the key policy does not grant kms:Decrypt does not receive the plaintext filter (the mapping read omits it / is refused).
Emulator: that caller saw FilterCriteria {'Filters': [{'Pattern': '{"body": {"route": ["ledger-close"]}}'}]}.
Why: this is a confidentiality break — the whole point of KMSKeyArn on FilterCriteria is that the pattern is not readable without the key grant.
Fix: the GetEventSourceMapping/ListEventSourceMappings read path's KMS authorisation for encrypted FilterCriteria.
Traces: lambda.esm-encrypted-filter-criteria-plaintext-needs-a-key-policy-decrypt-grant

## Evidence
Cause 1 — AssertionError: the function was handed ['drop-null', 'keep-absent', 'keep-last', 'keep-nested-only']; expected exactly ['keep-absent', 'keep-last', 'keep-nested-only'] (extra: ['drop-null'], missing: []); AssertionError: the function was invoked for ['closer', 'opener', 'owner-absent', 'owner-only-nested']; an exists-false rule matches only ['closer', 'opener', 'owner-absent', 'owner-only-nested', 'plain text with no fields'].
Cause 2 — AssertionError: a caller the key policy does not let Decrypt saw FilterCriteria {'Filters': [{'Pattern': '{"body": {"route": ["ledger-close"]}}'}]}.

## Steps to Reproduce
1. CreateEventSourceMapping on a Kinesis stream with FilterCriteria {"Filters":[{"Pattern":"{\"data\":{\"owner\":[{\"exists\":false}]}}"}]}; put records with the leaf absent, present, and explicitly null — AWS delivers only the absent ones.
2. Same on an SQS queue, including a body that is plain text with no fields — AWS delivers that one.
3. Create a mapping with FilterCriteria encrypted under a customer key whose policy denies kms:Decrypt to caller C, then GetEventSourceMapping as C — AWS does not return the plaintext pattern.
