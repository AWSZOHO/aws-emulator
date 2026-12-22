Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms.create-key-secure-transport-deny-accepted-unconditional-deny-rejected kms.import-key-material-description-outside-pattern-rejected
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|CreateKey|MalformedPolicyDocumentException
Issue-Key: kms.import-key-material-description-outside-pattern-rejected|run#14|AssertionError|assert got == want, f"a '#' in the material description was refused with {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# kms: the CreateKey policy-lockout safety check ignores a statement's Condition, and ImportKeyMaterial's pattern message drops the regex anchors (2 causes)

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKey

## Description
Two causes in KMS's own request validation.

Cause 1 of 2: a conditional Deny is treated as a lockout and CreateKey is refused.
AWS: Smithy (kms): CreateKey.BypassPolicyLockoutSafetyCheck defaults to false and CreateKey models MalformedPolicyDocumentException (client, 400). The lockout safety check only refuses a policy that leaves nobody able to call kms:PutKeyPolicy; a Deny of kms:* to Principal '*' carried by Condition {'Bool': {'aws:SecureTransport': 'false'}} does not do that, so AWS accepts the key, stores the policy exactly as sent (GetKeyPolicy returns it byte-for-byte) and Encrypt/Decrypt over TLS keep working. An unconditional Deny of kms:PutKeyPolicy to Principal '*' in the same policy IS refused, with 400 MalformedPolicyDocumentException and the message 'The new key policy will not allow you to update the key policy in the future.' (entirely fixed text).
Emulator: refuses the conditional form too — CreateKey raises MalformedPolicyDocumentException with that same lockout message for a policy whose only Deny is gated on aws:SecureTransport, so no key is created at all.
Why: the standard 'deny all non-TLS access' key policy — recommended boilerplate on customer managed keys — cannot be used against the emulator: every CreateKey carrying it fails, and a client cannot distinguish this from a genuinely malformed policy.
Fix: the CreateKey handler's policy-lockout validation — a statement carrying a Condition must not count as an unconditional denial of kms:PutKeyPolicy.
Traces: kms.create-key-secure-transport-deny-accepted-unconditional-deny-rejected

Cause 2 of 2: the constraint-violation message prints the pattern without its anchors.
AWS: Smithy (kms): ImportKeyMaterial.KeyMaterialDescription targets KeyMaterialDescriptionType with @pattern '^[a-zA-Z0-9:/_\\s.-]+$' and @length 0..256. A value violating it is refused 400 ValidationException whose message echoes the modeled pattern verbatim: "1 validation error detected: Value '<value>' at 'keyMaterialDescription' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9:/_\\s.-]+$" — fixed text apart from <value>, the rejected input, and the member name.
Emulator: emits the same message with the anchors stripped: '... pattern: [a-zA-Z0-9:/_\\s.-]+'.
Why: the message is the only machine-readable statement of the rule; a client (or a test) that parses the pattern out of the message and re-applies it gets a pattern that matches any string containing one legal character, so values AWS rejects are judged legal.
Fix: the ImportKeyMaterial validation's message rendering — print the modeled pattern string as the model states it, anchors included.
Traces: kms.import-key-material-description-outside-pattern-rejected

## Evidence
Cause 1: botocore.errorfactory.MalformedPolicyDocumentException: An error occurred (MalformedPolicyDocumentException) when calling the CreateKey operation: The new key policy will not allow you to update the key policy in the future. — raised for a policy whose only Deny statement carries Condition {'Bool': {'aws:SecureTransport': 'false'}}, which AWS accepts (BypassPolicyLockoutSafetyCheck=False).
Cause 2: "a '#' in the material description was refused with ('ValidationException', \"1 validation error detected: Value 'batch#7 material' at 'keyMaterialDescription' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9:/_\\s.-]+\"), expected ('ValidationException', \"... pattern: ^[a-zA-Z0-9:/_\\s.-]+$\")".

## Steps to Reproduce
1. kms:CreateKey(Policy=<policy allowing kms:* to the account root plus a Deny of kms:* to Principal '*' with Condition Bool aws:SecureTransport=false>, BypassPolicyLockoutSafetyCheck=False) -> the emulator raises MalformedPolicyDocumentException; AWS creates the key and GetKeyPolicy returns the policy as sent. Repeat with an added unconditional Deny of kms:PutKeyPolicy -> both refuse, with that same message.
2. kms:CreateKey(Origin='EXTERNAL'), GetParametersForImport, then ImportKeyMaterial(..., KeyMaterialDescription='batch#7 material') -> the ValidationException message prints the pattern without the leading ^ and trailing $.
