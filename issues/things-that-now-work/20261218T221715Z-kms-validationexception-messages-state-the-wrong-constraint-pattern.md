Issue-Source: trace-sweep-divergence
Issue-Trace: import-key-material-description-and-material-id-patterns
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: import-key-material-description-and-material-id-patterns kms-list-retirable-grants-marker-and-principal-patterns kms-replicate-key-replica-region-and-policy-patterns kms-update-custom-key-store-xks-uri-endpoint-pattern update-custom-key-store-cluster-id-length-limit kms-update-primary-region-region-pattern-edge kms-get-parameters-for-import-wrapping-key-spec-enum create-alias-target-key-id-length-limit kms-get-key-policy-policy-name-length-bounds kms-decrypt-dry-run-ignore-ciphertext-omitted-blob
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|ImportKeyMaterial|4xx->4xx|$.message
Issue-Key: kms|ListRetirableGrants|4xx->4xx|$.message
Issue-Key: kms|ReplicateKey|4xx->4xx|$.message
Issue-Key: kms|UpdateCustomKeyStore|4xx->4xx|$.message
Issue-Key: kms|UpdatePrimaryRegion|4xx->4xx|$.message
Issue-Key: kms|GetParametersForImport|4xx->4xx|$.message
Issue-Key: kms|CreateAlias|4xx->4xx|$.message
Issue-Key: kms|GetKeyPolicy|4xx->4xx|$.message
Issue-Key: kms|Decrypt|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: d2976183c127a7710ee3211ded2502360ec14819

# KMS ValidationException messages state the wrong constraint: pattern anchors, enum set, missing and mis-ordered violations

> _Note: this issue was identified against the code base at commit `d2976183c127a7710ee3211ded2502360ec14819`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportKeyMaterial

## Description
NINE net-new root causes in the BODY of KMS's constraint-violation refusals. In all nine the HTTP status (400) and the error code already match the recording and only $.message diverges, but the message is the only machine-readable statement of the rule a client was refused by. They share one fault area: the renderer that builds the aggregate text `<n> validation error(s) detected: ` + one clause per violation joined by `; `, where each clause is `Value '<value>' at '<member>' failed to satisfy constraint: Member must <rule>`. Fixed text is everything outside the angle brackets; the variable parts are the count, the offending value taken from the request, the member name, and the rule text (pattern / enum set / bound) taken from the service's own statement of that member. These nine are failures of the RULE TEXT and of the clause SET/ORDER, not of the value rendering (that half is owned by the open issue 20261209T161030Z-kms-validation-messages-mis-render-the-offending-value.md, which covers value elision, blob value rendering and cross-member ordering for six OTHER steps and carries none of the replay keys below).

Cause 1 of 9: ImportKeyMaterial's keyMaterialDescription pattern clause drops the regex anchors.
AWS: Smithy (kms, com-amazonaws-kms-trentservice.json): ImportKeyMaterial.KeyMaterialDescription targets KeyMaterialDescriptionType @length(0..256) @pattern(^[a-zA-Z0-9:/_\s.-]+$). A value breaking it is refused 400 ValidationException reading "1 validation error detected: Value '<value>' at 'keyMaterialDescription' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9:/_\s.-]+$" — the pattern appears WITH its leading ^ and trailing $, the value is the rejected input from the request.
Emulator: emits the same sentence with the anchors stripped: "... pattern: [a-zA-Z0-9:/_\s.-]+".
Why: a client or test that parses the pattern out of the message and re-applies it gets a regex that matches any string merely CONTAINING one legal character, so inputs AWS rejects are judged legal.
Fix: the ImportKeyMaterial input validation's pattern-clause rendering — emit the pattern string as the service states it for that member.
Traces: import-key-material-description-and-material-id-patterns#task#1 (also #task#3).

Cause 2 of 9: ListRetirableGrants' retiringPrincipal pattern clause drops the anchors the same way.
AWS: Smithy: ListRetirableGrants.RetiringPrincipal targets PrincipalIdType @length(1..256) @pattern(^[\w+=,.@:/-]+$); the refusal reads "1 validation error detected: Value '<value>' at 'retiringPrincipal' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\w+=,.@:/-]+$".
Emulator: "... pattern: [\w+=,.@:/-]+".
Why/Fix: as cause 1, reached through a second operation and member — closing cause 1 without re-replaying this step can leave it diverging.
Traces: kms-list-retirable-grants-marker-and-principal-patterns#task#3.

Cause 3 of 9: ReplicateKey's replicaRegion pattern clause drops the anchors.
AWS: Smithy: ReplicateKey.ReplicaRegion targets RegionType @length(1..32) @pattern(^([a-z]+-){2,3}\d+$); the refusal reads "1 validation error detected: Value '<value>' at 'replicaRegion' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([a-z]+-){2,3}\d+$".
Emulator: "... pattern: ([a-z]+-){2,3}\d+".
Why: here the anchors carry the whole rule — unanchored, the regex matches any string that merely contains a region-shaped substring, so a malformed region name reads as legal.
Fix: as cause 1, in ReplicateKey's validation.
Traces: kms-replicate-key-replica-region-and-policy-patterns#task#1.

Cause 4 of 9: UpdateCustomKeyStore's xksProxyUriEndpoint (and cloudHsmClusterId) pattern clauses drop the anchors.
AWS: Smithy: UpdateCustomKeyStore.XksProxyUriEndpoint targets XksProxyUriEndpointType @length(10..128) @pattern(^https://[a-zA-Z0-9.-]+$) and CloudHsmClusterId targets CloudHsmClusterIdType @length(19..24) @pattern(^cluster-[2-7a-zA-Z]{11,16}$); the refusal reads "1 validation error detected: Value '<value>' at 'xksProxyUriEndpoint' failed to satisfy constraint: Member must satisfy regular expression pattern: ^https://[a-zA-Z0-9.-]+$".
Emulator: "... pattern: https://[a-zA-Z0-9.-]+".
Why: unanchored, 'http://xks.example.com/https://x' style values satisfy the regex the message advertises, so a client validating locally against the advertised rule admits endpoints AWS refuses.
Fix: as cause 1, in UpdateCustomKeyStore's validation.
Traces: kms-update-custom-key-store-xks-uri-endpoint-pattern#task#1 (cluster also covers #task#2 and update-custom-key-store-cluster-id-length-limit#task#1..#task#4).

Cause 5 of 9: UpdatePrimaryRegion's primaryRegion pattern clause drops the anchors.
AWS: Smithy: UpdatePrimaryRegion.PrimaryRegion targets RegionType @length(1..32) @pattern(^([a-z]+-){2,3}\d+$); the refusal reads "1 validation error detected: Value '<value>' at 'primaryRegion' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([a-z]+-){2,3}\d+$".
Emulator: "... pattern: ([a-z]+-){2,3}\d+".
Why/Fix: as cause 3, on a second operation.
Traces: kms-update-primary-region-region-pattern-edge#task#1 (also #task#3).
Note for the fixer: the anchor fix is NOT global. GetKeyPolicy's policyName clause (cause 8) is recorded WITHOUT anchors as 'pattern: [\w]+' even though the model writes ^[\w]+$, so the rendering must reproduce the pattern text the service states per member rather than unconditionally adding or stripping ^...$.

Cause 6 of 9: GetParametersForImport's enum clause advertises the wrong wrappingKeySpec value set and order.
AWS: Smithy: GetParametersForImport.WrappingKeySpec targets the WrappingKeySpec enum (modeled values RSA_2048, RSA_3072, RSA_4096, SM2). The refusal reads "1 validation error detected: Value '<value>' at 'wrappingKeySpec' failed to satisfy constraint: Member must satisfy enum value set: [RSA_2048, RSA_3072, RSA_4096]" — the accepted set is the three RSA specs, SM2 is NOT offered (recorded behavior for this partition/region).
Emulator: "... enum value set: [RSA_2048, RSA_3072, SM2, RSA_4096]" — SM2 added and the list emitted in a different order from AWS's.
Why: the bracketed set is exactly the remediation hint; a client that retries with SM2 because the message offered it is refused again, and the enumerated order does not match AWS's response for any value.
Fix: the GetParametersForImport validation's enum-clause rendering — the advertised set and its order come from the operation's accepted specs, not from raw model enum order.
Traces: kms-get-parameters-for-import-wrapping-key-spec-enum#task#3 (also #task#4).

Cause 7 of 9: CreateAlias reports only ONE violation for an empty targetKeyId where AWS reports TWO, so the count is wrong too.
AWS: Smithy: CreateAlias.TargetKeyId is @required, targets KeyIdType @length(1..2048). For TargetKeyId="" AWS reports both the length violation and an ASCII pattern violation, in that order: "2 validation errors detected: Value '' at 'targetKeyId' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'targetKeyId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\p{ASCII}+$" (the ^\p{ASCII}+$ rule on key identifiers is recorded behavior only — the model states the length bound, not the pattern).
Emulator: emits "1 validation error detected: Value '' at 'targetKeyId' failed to satisfy constraint: Member must have length greater than or equal to 1" — the pattern clause is absent and the leading count reads 1 instead of 2.
Why: a client that counts or enumerates the reported violations to build a field-error list for a user sees one rule where AWS states two, and never learns the character-set rule on key identifiers.
Fix: the shared key-identifier validation — the ASCII pattern rule must be evaluated alongside the length rule and both clauses emitted, length first.
Traces: create-alias-target-key-id-length-limit#task#6.

Cause 8 of 9: GetKeyPolicy emits the two policyName violations in the wrong order.
AWS: Smithy: GetKeyPolicy.PolicyName targets PolicyNameType @length(1..128) @pattern(^[\w]+$). For PolicyName="" AWS reports the LENGTH clause first, then the pattern clause, and prints the pattern unanchored: "2 validation errors detected: Value '' at 'policyName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'policyName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w]+".
Emulator: emits the pattern clause first and the length clause second; the clause texts themselves match.
Why: a client that reports "the first validation error" names the wrong rule, and the refusal body matches no AWS response byte-for-byte.
Fix: the aggregate-violation builder's ordering for MULTIPLE RULES ON ONE MEMBER — length precedes pattern.
Traces: kms-get-key-policy-policy-name-length-bounds#task#5.

Cause 9 of 9: Decrypt's missing-ciphertextBlob refusal is an emulator-authored sentence instead of the validation envelope.
AWS: Smithy: Decrypt.CiphertextBlob targets CiphertextType (blob, @length 1..6144) and is NOT @required in the model, yet the service enforces non-nullness and refuses an omitted blob 400 with "1 validation error detected: Value null at 'ciphertextBlob' failed to satisfy constraint: Member must not be null" — the standard aggregate form, with the literal token `Value null` (no quotes) and the member name in camelCase.
Emulator: answers 'CiphertextBlob is required and was not provided' — its own prose, shape-cased member name, no `<n> validation error(s) detected:` prefix and no `failed to satisfy constraint` clause.
Why: every client-side parser of KMS refusals keys on the validation envelope; this body parses as an unstructured error, so required-member failures become unclassifiable, and the member name does not match the wire casing a client would map back to its request.
Fix: Decrypt's input validation — route the omitted-member case through the same aggregate-violation builder as every other constraint, emitting the `Member must not be null` clause.
Traces: kms-decrypt-dry-run-ignore-ciphertext-omitted-blob#task#3 (also #task#4).

## Evidence
All nine clusters are verdict=mismatch, expected_status 400, actual_status 400, diverging key $.message only.

Cause 1 — import-key-material-description-and-material-id-patterns#task#1:
  expected: "1 validation error detected: Value 'rotation #2' at 'keyMaterialDescription' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9:/_\s.-]+$"
  actual:   "1 validation error detected: Value 'rotation #2' at 'keyMaterialDescription' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9:/_\s.-]+"

Cause 2 — kms-list-retirable-grants-marker-and-principal-patterns#task#3:
  expected: "... at 'retiringPrincipal' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\w+=,.@:/-]+$"
  actual:   "... pattern: [\w+=,.@:/-]+"

Cause 3 — kms-replicate-key-replica-region-and-policy-patterns#task#1:
  expected: "... Value 'useast-1' at 'replicaRegion' ... pattern: ^([a-z]+-){2,3}\d+$"
  actual:   "... pattern: ([a-z]+-){2,3}\d+"

Cause 4 — kms-update-custom-key-store-xks-uri-endpoint-pattern#task#1:
  expected: "... Value 'http://xks.example.com' at 'xksProxyUriEndpoint' ... pattern: ^https://[a-zA-Z0-9.-]+$"
  actual:   "... pattern: https://[a-zA-Z0-9.-]+"
  (same cluster: #task#2 and update-custom-key-store-cluster-id-length-limit#task#1..#task#4)

Cause 5 — kms-update-primary-region-region-pattern-edge#task#1:
  expected: "... Value 'ab-cd-ef-gh-4' at 'primaryRegion' ... pattern: ^([a-z]+-){2,3}\d+$"
  actual:   "... pattern: ([a-z]+-){2,3}\d+"

Cause 6 — kms-get-parameters-for-import-wrapping-key-spec-enum#task#3:
  expected: "1 validation error detected: Value 'RSA_1024' at 'wrappingKeySpec' failed to satisfy constraint: Member must satisfy enum value set: [RSA_2048, RSA_3072, RSA_4096]"
  actual:   "... enum value set: [RSA_2048, RSA_3072, SM2, RSA_4096]"

Cause 7 — create-alias-target-key-id-length-limit#task#6 (TargetKeyId=""):
  expected: "2 validation errors detected: Value '' at 'targetKeyId' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'targetKeyId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\p{ASCII}+$"
  actual:   "1 validation error detected: Value '' at 'targetKeyId' failed to satisfy constraint: Member must have length greater than or equal to 1"

Cause 8 — kms-get-key-policy-policy-name-length-bounds#task#5 (PolicyName=""):
  expected: "2 validation errors detected: Value '' at 'policyName' ... Member must have length greater than or equal to 1; Value '' at 'policyName' ... Member must satisfy regular expression pattern: [\w]+"
  actual:   same two clauses with the pattern clause FIRST and the length clause second

Cause 9 — kms-decrypt-dry-run-ignore-ciphertext-omitted-blob#task#3:
  expected: "1 validation error detected: Value null at 'ciphertextBlob' failed to satisfy constraint: Member must not be null"
  actual:   "CiphertextBlob is required and was not provided"

Model facts used (smithy_query, services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): KeyMaterialDescriptionType {length 0..256, pattern ^[a-zA-Z0-9:/_\s.-]+$}; PrincipalIdType {length 1..256, pattern ^[\w+=,.@:/-]+$}; RegionType {length 1..32, pattern ^([a-z]+-){2,3}\d+$}; XksProxyUriEndpointType {length 10..128, pattern ^https://[a-zA-Z0-9.-]+$}; CloudHsmClusterIdType {length 19..24, pattern ^cluster-[2-7a-zA-Z]{11,16}$}; WrappingKeySpec enum values [RSA_2048, RSA_3072, RSA_4096, SM2]; KeyIdType {length 1..2048}; PolicyNameType {length 1..128, pattern ^[\w]+$}; CiphertextType blob {length 1..6144}, Decrypt.CiphertextBlob not @required.

Related but NOT covering: the open behavioral issue 20261217T025403Z-kms-the-createkey-policy-lockout-safety-check-ignores.md describes the anchor stripping for ImportKeyMaterial from a behavioral check only and carries no wire replay key; the open issue 20261209T161030Z-kms-validation-messages-mis-render-the-offending-value.md covers value elision, blob value rendering and cross-member ordering on six different steps. Neither carries any of the nine replay keys above.

## Steps to Reproduce
With client-side parameter validation disabled so the offending values reach the wire, and comparing Error.Message byte-for-byte:
1. kms:CreateKey(Origin='EXTERNAL'), GetParametersForImport, then ImportKeyMaterial(..., KeyMaterialDescription='rotation #2') — the pattern clause prints no ^...$. Fixture import-key-material-description-and-material-id-patterns#task#1.
2. kms:ListRetirableGrants(RetiringPrincipal='arn:aws:iam::<account>:role/<name>#') — same anchor loss on 'retiringPrincipal'. Fixture kms-list-retirable-grants-marker-and-principal-patterns#task#3.
3. kms:ReplicateKey(KeyId=<multi-Region key>, ReplicaRegion='useast-1') — same on 'replicaRegion'. Fixture kms-replicate-key-replica-region-and-policy-patterns#task#1.
4. kms:UpdateCustomKeyStore(CustomKeyStoreId=<any>, XksProxyUriEndpoint='http://xks.example.com') — same on 'xksProxyUriEndpoint'; repeat with an out-of-pattern CloudHsmClusterId. Fixture kms-update-custom-key-store-xks-uri-endpoint-pattern#task#1.
5. kms:UpdatePrimaryRegion(KeyId=<multi-Region key>, PrimaryRegion='ab-cd-ef-gh-4') — same on 'primaryRegion'. Fixture kms-update-primary-region-region-pattern-edge#task#1.
6. kms:GetParametersForImport(KeyId=<EXTERNAL key>, WrappingAlgorithm='RSAES_OAEP_SHA_256', WrappingKeySpec='RSA_1024') — the advertised enum set includes SM2 and is ordered differently. Fixture kms-get-parameters-for-import-wrapping-key-spec-enum#task#3.
7. kms:CreateAlias(AliasName='alias/<name>', TargetKeyId='') — one violation is reported instead of two. Fixture create-alias-target-key-id-length-limit#task#6.
8. kms:GetKeyPolicy(KeyId=<any key>, PolicyName='') — the pattern clause precedes the length clause. Fixture kms-get-key-policy-policy-name-length-bounds#task#5.
9. kms:Decrypt(KeyId=<any key>) with CiphertextBlob omitted — the body is 'CiphertextBlob is required and was not provided' instead of the validation envelope. Fixture kms-decrypt-dry-run-ignore-ciphertext-omitted-blob#task#3.
Re-replay the whole bundle: import-key-material-description-and-material-id-patterns#task#1 plus the eight fixture#step tokens listed in trace_ids.
