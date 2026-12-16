Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected|run#16|AssertionError|assert message == "The specified CloudFront public key does not exist.", (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 1b34c2c7e79c353d431989a94fd55892badf8808

# CloudFront GetPublicKey words a cross-resource-type Id as 'Id format is invalid' instead of AWS's NoSuchPublicKey not-found sentence

> _Note: this issue was identified against the code base at commit `1b34c2c7e79c353d431989a94fd55892badf8808`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPublicKey

## Description
REOPENS 20261208T224950Z-cloudfront-reopens-cloudfront-getpublickey-still-words-a-cross-resource.md: its fix left the call refused with the malformed-id wording for exactly the case it claimed to fix. This is one cause (Cause 1 of 1).

Cause 1 of 1: GetPublicKey, given an Id that belongs to a DIFFERENT CloudFront resource type (a key-group id), refuses with the right status and the right error code but with the malformed-identifier message instead of AWS's public-key not-found sentence.

AWS: Smithy (cloudfront 2020-05-31) models GetPublicKey as GET /2020-05-31/public-key/{Id} (Id a required @httpLabel) with exactly two errors: AccessDenied (httpError 403) and NoSuchPublicKey (httpError 404, documented "The specified public key doesn't exist."). CloudFront resource-id namespaces are not interchangeable across resource types, so a key-group id handed to GetPublicKey is a lookup MISS of the public-key namespace, not a syntax error. Recorded behavior: 404, Error.Code NoSuchPublicKey, Error.Message exactly "The specified CloudFront public key does not exist." — that sentence is entirely FIXED text with no variable parts: AWS does not echo the offending Id, the resource type or the account, so the whole string is the requirement. The same request shape also has a positive control in the recording: GetPublicKey on the public key's own Id resolves 200 with PublicKey.Id equal to the requested Id, so the divergence is not "GetPublicKey rejects everything".

Emulator: status and Error.Code match (the check's `code == "NoSuchPublicKey"` assertion passes), but Error.Message is the literal string 'Id format is invalid'. Replay detail: `AssertionError: expected AWS's exact not-found message for a key-group id, got 'Id format is invalid'`. The handler evidently runs a public-key id *form* check before (or instead of) the state lookup and reports every id it does not recognise as that namespace's own as malformed.

NOTE — a conflicting open issue: 20261212T083420Z-cloudfront-read-paths-publish-values-aws-does-not.md (Cause 2) asserts the OPPOSITE requirement for the same operation and the same scenario — that AWS answers 'Id format is invalid' for a wrong-resource-type public-key id — and the handler has clearly been changed to satisfy it, which is what this behavioral check now fails on. The two must not be satisfied by flipping the single shared message back and forth (the fixed issues 20261116T042606Z, 20261206T045141Z, 20261206T231258Z, 20261208T224950Z and 20261209T114427Z are the record of that oscillation). GetPublicKey needs TWO distinct refusals selected by the id itself, both 404/NoSuchPublicKey: 'Id format is invalid' only for a label that is not a readable CloudFront entity identifier at all, and "The specified CloudFront public key does not exist." for every label that is a readable identifier — including one minted for another CloudFront resource type, such as a key-group id — but absent from the public-key store.

Why: a client cannot distinguish the two failure classes, which call for opposite responses. A caller that passed the wrong variable (a key-group id where a public-key id was wanted) is told its identifier is syntactically malformed, so it "fixes" the format rather than the lookup; conversely a genuinely absent key reads as a caller bug instead of a race or a deleted key where a re-list/refresh is correct. Error-message assertions, SDK retry/branch logic and operator runbooks keyed on AWS's wording all break, and the divergence is invisible to code-only handling because the status and code are right.

Fix: the GetPublicKey handler's identifier-resolution branch (its refusal-selection step, not the serializer) — resolve the label against the public-key store first and emit the NoSuchPublicKey not-found sentence for any readable-but-absent identifier, reserving the malformed-id wording for labels that are not readable CloudFront identifiers. Whatever branch is shared with the field-level-encryption / origin-access-control reads must not collapse the two classes onto one message.

Traces: behavioral check cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected (group error-semantics, axis:rejection, plane:control).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 684/722 passed; this is the only failing check that is neither ALREADY FILED nor OWNED by an open issue.

### cloudfront
#### [mismatch] cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected
  File "check_cloudfront_op_contract_get_public_key_wrong_resource_type_id_rejected.py", line 42, in run
    assert message == "The specified CloudFront public key does not exist.", (
  AssertionError: expected AWS's exact not-found message for a key-group id, got 'Id format is invalid'

What the check establishes before the failing call:
  - CreatePublicKey(PublicKeyConfig{CallerReference,Name,EncodedKey=<RSA-2048 PEM>}) -> PublicKey.Id = <key_id>
  - CreateKeyGroup(KeyGroupConfig{Name, Items=[<key_id>]}) -> KeyGroup.Id = <group_id>, asserted != <key_id>
  - positive control: GetPublicKey(Id=<key_id>) -> 200, PublicKey.Id == <key_id>  (PASSES)
  - failing call: GetPublicKey(Id=<group_id>)
      expected: ClientError, Error.Code 'NoSuchPublicKey' (matched), Error.Message 'The specified CloudFront public key does not exist.'
      actual:   Error.Code 'NoSuchPublicKey', Error.Message 'Id format is invalid'

Fixed vs variable text: the expected message has NO variable parts — 'The specified CloudFront public key does not exist.' is required verbatim; the ids above (<key_id>, <group_id>) are per-run values of the request and are not part of any requirement.

Model citations: Smithy cloudfront 2020-05-31 — GetPublicKey GET /2020-05-31/public-key/{Id}, code 200, Id required @httpLabel; errors AccessDenied (403), NoSuchPublicKey (404) documented "The specified public key doesn't exist.". GetKeyGroup GET /2020-05-31/key-group/{Id} is a separate resource namespace (its own NoSuchResource 404), confirming the two id namespaces are distinct resources, not two spellings of one.

## Steps to Reproduce
1. CreatePublicKey with a well-formed RSA public key PEM; record the returned PublicKey.Id (KEY).
2. CreateKeyGroup with Items=[KEY]; record the returned KeyGroup.Id (GROUP). Confirm GROUP != KEY.
3. Positive control: GetPublicKey(Id=KEY) — expect 200 with PublicKey.Id == KEY (the emulator already does this).
4. GetPublicKey(Id=GROUP).
   Observed: 404, Error.Code NoSuchPublicKey, Error.Message 'Id format is invalid'.
   Expected: 404, Error.Code NoSuchPublicKey, Error.Message 'The specified CloudFront public key does not exist.'
5. Contrast case that must keep its own wording: GetPublicKey with a label that is not a readable CloudFront entity identifier at all should still answer 404 NoSuchPublicKey with 'Id format is invalid'.
Replay: run the behavioral suite and re-run check cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected.
