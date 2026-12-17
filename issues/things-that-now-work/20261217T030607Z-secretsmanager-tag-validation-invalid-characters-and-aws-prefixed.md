Issue-Source: trace-sweep-divergence
Issue-Trace: secretsmanager-tag-name-rotation-rule-and-principal-edge-values
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: secretsmanager-tag-name-rotation-rule-and-principal-edge-values secretsmanager-tag-system-prefix-and-character-set-refusals
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager|TagResource|4xx->2xx|$
Issue-Key: secretsmanager|TagResource|4xx->2xx|status
Issue-Key: secretsmanager|UntagResource|4xx->2xx|$
Issue-Key: secretsmanager|UntagResource|4xx->2xx|status
Issue-Key: secretsmanager|DescribeSecret|2xx->2xx|$.Tags[Key="AWS:x"]
Issue-Key: secretsmanager|DescribeSecret|2xx->2xx|$.Tags[Key="bad#key"]
Issue-Key: secretsmanager|DescribeSecret|2xx->2xx|$.Tags[Key="okkey"]
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07

# secretsmanager tag validation: invalid characters and AWS-prefixed system tags are accepted instead of refused

> _Note: this issue was identified against the code base at commit `cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Three net-new root causes: secretsmanager's tagging surface performs no key/value validation at all. None of the divergences was marked ALREADY FILED or OWNED.

Cause 1 of 3: TagResource accepts tag keys and values AWS refuses.
AWS: Smithy TagResource takes a required Tags list of Tag {Key: TagKeyType @length 1..128, Value: TagValueType @length 0..256} and declares InvalidRequestException (client, HTTP 400) and InvalidParameterException (service-common). A tag whose key or value contains characters outside the allowed tag character set, and a key carrying the reserved "AWS:" prefix, are refused with HTTP 400 and the body {"__type": "InvalidRequestException", "Message": "Request rejected by the downstream tagging service. Please check that you're only using allowed characters."} — entirely fixed text, with neither the key nor the value interpolated. Nothing is tagged.
Emulator: every such call answers HTTP 200 with an empty body and the tag is stored.
Why: a client validates its tag scheme against the emulator, ships it, and every tagged write then fails against AWS; nothing in the emulator ever produces the refusal the SDK models.
Fix: the Tags validation in the TagResource handler (character-set and reserved-prefix checks) before the tags reach the secret's state.
Traces: secretsmanager-tag-name-rotation-rule-and-principal-edge-values#task#2 (cluster also covers that fixture's task#3 and task#5 and secretsmanager-tag-system-prefix-and-character-set-refusals#task#3, task#4, task#5).

Cause 2 of 3: UntagResource accepts removal of an AWS: system tag key.
AWS: UntagResource takes a required TagKeys list and declares InvalidParameterException (400). A key in the reserved "AWS:" namespace is refused with HTTP 400 and {"__type": "InvalidParameterException", "Message": "You can't modify system tags. Tag key: '<key>'."} — the sentence frame "You can't modify system tags. Tag key: '" plus "'." is fixed text and the key between the quotes is taken verbatim from the request's TagKeys entry.
Emulator: the call answers HTTP 200 with an empty body.
Why: service-owned metadata can be stripped from a secret in the emulator, so code that would be blocked in production appears to work, and the modeled refusal is never exercised.
Fix: the TagKeys validation in the UntagResource handler — reject reserved-prefix keys before any removal.
Traces: secretsmanager-tag-name-rotation-rule-and-principal-edge-values#task#6.

Cause 3 of 3: the tags the refusals should have blocked are readable on the secret.
AWS: because the calls in Cause 1 are refused, DescribeSecret reports none of those tags on the secret.
Emulator: DescribeSecret's Tags list carries the entries whose keys/values contain disallowed characters and the entry whose key uses the reserved AWS: prefix.
Why: the secret's metadata reports tags AWS cannot hold, so tag-based cost allocation, ABAC conditions and inventory reads are all computed from an impossible state.
Fix: downstream of Cause 1 — the secret's tag state must not absorb tags whose attachment is refused.
Traces: secretsmanager-tag-system-prefix-and-character-set-refusals#task#6.

## Evidence
Cause 1 (secretsmanager-tag-name-rotation-rule-and-principal-edge-values#task#2): expected HTTP 400 with {"__type": "InvalidRequestException", "Message": "Request rejected by the downstream tagging service. Please check that you're only using allowed characters."}; got HTTP 200 with an empty body {}.
Cause 2 (#task#6): expected HTTP 400 with {"__type": "InvalidParameterException", "Message": "You can't modify system tags. Tag key: '<the AWS:-prefixed key from the request>.'"}; got HTTP 200 with an empty body {}.
Cause 3 (secretsmanager-tag-system-prefix-and-character-set-refusals#task#6): DescribeSecret's $.Tags expected none of the refused entries; got three extras — a key containing a disallowed character, a value containing a disallowed character, and a key in the reserved AWS: namespace.

## Steps to Reproduce
Cause 1: CreateSecret, then TagResource(SecretId, Tags=[{Key: "bad#key", Value: "v"}]), again with {Key: "okkey", Value: "bad#value"} and again with an AWS:-prefixed key — all answer 200 instead of InvalidRequestException.
Cause 2: CreateSecret, then UntagResource(SecretId, TagKeys=["AWS:Foo"]) — answers 200 instead of InvalidParameterException.
Cause 3: after Cause 1's accepted calls, DescribeSecret(SecretId) — the refused tags are listed.
