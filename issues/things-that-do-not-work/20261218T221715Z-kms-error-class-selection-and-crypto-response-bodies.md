Issue-Source: trace-sweep-divergence
Issue-Trace: kms-create-alias-reserved-prefix-colon-and-replica-into-own-region-refused
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kms-create-alias-reserved-prefix-colon-and-replica-into-own-region-refused kms-replicate-key-member-length-edges kms-list-retirable-grants-limit-and-marker-length-bounds kms-list-retirable-grants-marker-and-principal-patterns kms-encapsulate-key-id-and-grant-token-count-edges kms-encrypt-decrypt-grant-token-length-bound
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|ReplicateKey|4xx->4xx|$.__type
Issue-Key: kms|ListRetirableGrants|4xx->4xx|$.__type
Issue-Key: kms|Encapsulate|4xx->4xx|$.message
Issue-Key: kms|Encrypt|2xx->2xx|$.CiphertextBlob
Issue-Related: 20261218T221715Z-kms-validationexception-messages-state-the-wrong-constraint-pattern.md
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: d2976183c127a7710ee3211ded2502360ec14819

# KMS error-class selection and crypto response bodies diverge on shape-valid requests

> _Note: this issue was identified against the code base at commit `d2976183c127a7710ee3211ded2502360ec14819`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReplicateKey

## Description
FOUR net-new root causes on requests whose SHAPE is valid: three times the emulator picks the wrong error class or wording for a semantic refusal, and once a successful crypto response carries a body the recording's shape assertion rejects.

Cause 1 of 4: ReplicateKey into the primary's OWN Region answers the wrong error class and sentence.
AWS: Smithy: ReplicateKey models AlreadyExistsException (client, 409 modeled / 400 on the wire for this service) and UnsupportedOperationException; replicating a multi-Region primary into the Region that already holds the primary is refused 400 {"__type":"ValidationException","message":"<region> cannot have a replica because it contains the primary."} — fixed text apart from <region>, which is the ReplicaRegion value from the request. That is a different condition from "a replica already exists in another Region".
Emulator: answers 400 {"__type":"AlreadyExistsException","message":"You can create only one replica of each primary key in each AWS Region."} — the duplicate-replica error, for a request that asked for no duplicate.
Why: a client branching on __type treats a permanent input mistake (asking for a replica in the primary's Region) as the recoverable "replica already exists" case and may delete and retry; and the message never names the Region that was rejected.
Fix: the ReplicateKey handler's pre-checks — compare ReplicaRegion against the primary's own Region BEFORE the existing-replica check, and raise ValidationException with that sentence.
Traces: kms-create-alias-reserved-prefix-colon-and-replica-into-own-region-refused#task#7 (also kms-replicate-key-member-length-edges#task#4).

Cause 2 of 4: ListRetirableGrants checks the Marker before the RetiringPrincipal, so an invalid principal ARN surfaces as InvalidMarkerException.
AWS: Smithy: ListRetirableGrants models both InvalidArnException and InvalidMarkerException (client, 400). When a request carries BOTH an out-of-bounds marker and a RetiringPrincipal that names no valid principal, AWS answers the principal error: {"__type":"InvalidArnException","message":"ARN does not refer to a valid principal: <the retiringPrincipal ARN from the request>"} — the ARN check has precedence.
Emulator: answers {"__type":"InvalidMarkerException"} and carries no message at all.
Why: the caller is told to fix its pagination token when the real fault is the principal ARN, and gets no message to act on; a retry with a corrected marker fails again.
Fix: the ListRetirableGrants handler's refusal ordering — resolve/validate RetiringPrincipal before the marker, and always populate message.
Traces: kms-list-retirable-grants-limit-and-marker-length-bounds#task#4 (also kms-list-retirable-grants-marker-and-principal-patterns#task#2).

Cause 3 of 4: Encapsulate's invalid-keyId refusal text is not AWS's sentence.
AWS: Smithy: Encapsulate.KeyId is @required, targets KeyIdType @length(1..2048). For a syntactically acceptable but unresolvable key identifier (here an over-long alias/... name within the 2048 bound) the refusal body reads "Invalid keyId '<the KeyId from the request>'" — fixed text plus the identifier echoed VERBATIM and in full, however long. Status (400) and __type already match, only $.message diverges.
Emulator: emits a different body for the same request (its text runs past the replay report's detail cap). Hypothesis: the identifier is re-rendered or the sentence is the emulator's own key-lookup wording rather than KMS's "Invalid keyId '<value>'" form.
Why: the quoted identifier is what tells a client WHICH key reference was rejected; a body that re-words the sentence or alters the echoed value matches no AWS response and breaks callers that parse the rejected reference back out.
Fix: the Encapsulate handler's key-resolution refusal — emit "Invalid keyId '<value>'" with the request's identifier embedded unchanged.
Traces: kms-encapsulate-key-id-and-grant-token-count-edges#task#2.

Cause 4 of 4: Encrypt's CiphertextBlob does not have the shape the recorded response carries.
AWS: Smithy: Encrypt returns CiphertextBlob as CiphertextType (blob, @length 1..6144), base64-encoded on the JSON wire. The recorded value is not asserted literally (it is per-run), but its SHAPE is: the fixture's shape assertion describes KMS's ciphertext envelope, and the emulator's value fails it (recorded behavior only — the model states the bound, not the envelope layout).
Emulator: returns a base64 blob whose decoded form begins with a one-byte version marker followed by the key's UUID in ASCII — an emulator-specific envelope — so the shape assertion on $.CiphertextBlob fails at an otherwise-passing 200.
Why: clients and SDK helpers that inspect a KMS ciphertext envelope (to read the key id out of it, or to validate that a stored blob is KMS ciphertext before calling Decrypt) see a blob that is not shaped like KMS ciphertext; the ASCII key UUID also leaks the key identity into a blob AWS keeps opaque.
Fix: the Encrypt serializer / ciphertext construction — emit a blob matching KMS's ciphertext envelope shape rather than a readable key-id-prefixed form. Note this is a SHAPE requirement only: the concrete bytes are per-run and are not a requirement.
Traces: kms-encrypt-decrypt-grant-token-length-bound#task#2.

## Evidence
Cause 1 — kms-create-alias-reserved-prefix-colon-and-replica-into-own-region-refused#task#7 (verdict mismatch, 400 vs 400):
  $.__type expected 'ValidationException', got 'AlreadyExistsException'
  $.message expected 'us-west-2 cannot have a replica because it contains the primary.' (us-west-2 here is the ReplicaRegion from the request, not a fixed part of the text), got 'You can create only one replica of each primary key in each AWS Region.'
  Cluster also covers kms-replicate-key-member-length-edges#task#4.

Cause 2 — kms-list-retirable-grants-limit-and-marker-length-bounds#task#4 (400 vs 400):
  $.__type expected 'InvalidArnException', got 'InvalidMarkerException'
  $.message expected 'ARN does not refer to a valid principal: arn:aws:iam::<account>:role/<retiring-role-name>', got None (no message member at all)
  Cluster also covers kms-list-retirable-grants-marker-and-principal-patterns#task#2.

Cause 3 — kms-encapsulate-key-id-and-grant-token-count-edges#task#2 (400 vs 400, $.message only): expected message begins "Invalid keyId 'alias/edgeedgeedge…" with the whole over-long alias identifier embedded verbatim (the recorded expectation runs past the replay report's detail cap); the emulator's body differs at the same status and __type.

Cause 4 — kms-encrypt-decrypt-grant-token-length-bound#task#2 (200 vs 200): $.CiphertextBlob fails the recorded shape assertion ('<shaped-not-asserted>'); the emulator returned 'ASRlOTI4YjI0OC0xZWQwLTRiY2QtOWMxMi0wNmM4YzFhNzUxYzaw…' whose decoded prefix is a version byte followed by the key's UUID in ASCII. The exact bytes are per-run and are not the requirement; the envelope shape is.

Model facts used (smithy_query, services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): ReplicateKey errors include AlreadyExistsException and UnsupportedOperationException, ReplicaRegion RegionType {length 1..32, pattern ^([a-z]+-){2,3}\d+$}; ListRetirableGrants errors include InvalidArnException and InvalidMarkerException; Encapsulate.KeyId KeyIdType {length 1..2048, required}; CiphertextType blob {length 1..6144}.

## Steps to Reproduce
1. kms:CreateKey(MultiRegion=True) in us-west-2, then kms:ReplicateKey(KeyId=<that key>, ReplicaRegion='us-west-2') — the emulator answers AlreadyExistsException 'You can create only one replica of each primary key in each AWS Region.'; AWS answers ValidationException '<region> cannot have a replica because it contains the primary.'. Fixture kms-create-alias-reserved-prefix-colon-and-replica-into-own-region-refused#task#7.
2. kms:ListRetirableGrants(RetiringPrincipal=<an ARN naming no principal>, Marker=<an out-of-bounds marker>) — InvalidMarkerException with no message instead of InvalidArnException 'ARN does not refer to a valid principal: <arn>'. Fixture kms-list-retirable-grants-limit-and-marker-length-bounds#task#4.
3. kms:Encapsulate(KeyId='alias/<a very long name within 2048 chars>', EncapsulationAlgorithm=<any>) — compare Error.Message against "Invalid keyId '<the identifier sent>'". Fixture kms-encapsulate-key-id-and-grant-token-count-edges#task#2.
4. kms:Encrypt(KeyId=<a symmetric key>, Plaintext=<any>) — base64-decode CiphertextBlob: the emulator's envelope is a version byte plus the key UUID in ASCII rather than a KMS-shaped ciphertext envelope. Fixture kms-encrypt-decrypt-grant-token-length-bound#task#2.
Re-replay the whole bundle: kms-create-alias-reserved-prefix-colon-and-replica-into-own-region-refused#task#7 plus the three fixture#step tokens listed in trace_ids.
