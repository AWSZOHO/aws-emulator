Issue-Source: trace-sweep-divergence
Issue-Trace: secretsmanager-put-resource-policy-element-refusals
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: secretsmanager-put-resource-policy-element-refusals secretsmanager-delete-resource-policy-name-pattern-mismatch secretsmanager-delete-resource-policy-policy-name-length-bounds secretsmanager-delete-resource-policy-policy-name-outside-character-class-refused secretsmanager-get-resource-policy-name-and-secret-id-length-edges secretsmanager-get-resource-policy-name-pattern-mismatch secretsmanager-tag-name-rotation-rule-and-principal-edge-values
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager|PutResourcePolicy|4xx->2xx|$.Message
Issue-Key: secretsmanager|PutResourcePolicy|4xx->2xx|$.__type
Issue-Key: secretsmanager|PutResourcePolicy|4xx->2xx|status
Issue-Key: secretsmanager|GetResourcePolicy|2xx->2xx|$.ResourcePolicy
Issue-Key: secretsmanager|PutResourcePolicy|2xx->4xx|$.ARN
Issue-Key: secretsmanager|PutResourcePolicy|2xx->4xx|$.Name
Issue-Key: secretsmanager|PutResourcePolicy|2xx->4xx|$.PolicyName
Issue-Key: secretsmanager|PutResourcePolicy|2xx->4xx|status
Issue-Key: secretsmanager|DeleteResourcePolicy|4xx->4xx|$.Message
Issue-Key: secretsmanager|GetResourcePolicy|4xx->4xx|$.Message
Issue-Key: secretsmanager|ValidateResourcePolicy|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07

# secretsmanager resource-policy operations: wrong refusal messages and unenforced policy-document validation

> _Note: this issue was identified against the code base at commit `cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutResourcePolicy

## Description
Six net-new root causes in the resource-policy surface of secretsmanager. The open behavioral issue 20261217T021037Z-secretsmanager-5-causes-duplicate-ids-accepted-by-batchgetsecretvalue.md describes the same shared PolicyName sentence from a behavioral check, but carries no wire replay key for any of the fixture steps below, so none of these are covered by it; no divergence here was marked ALREADY FILED or OWNED.

Cause 1 of 6: PutResourcePolicy does not validate the Action element of the policy document.
AWS: Smithy PutResourcePolicy declares MalformedPolicyDocumentException (client error, HTTP 400) and takes a required ResourcePolicy (NonEmptyResourcePolicyType, @length 1..20480). A resource policy whose Action element names an action outside the secretsmanager namespace (and is not the wildcard "*") is refused with HTTP 400, __type MalformedPolicyDocumentException and the message "The Action element can contain only * or secretsmanager actions." — entirely fixed text, no request value interpolated. Nothing is attached.
Emulator: the same request answers HTTP 200 with a normal PutResourcePolicy body and the policy is stored.
Why: a client that relies on AWS rejecting a cross-service Action silently installs a policy AWS would never accept, so the emulator diverges from production the moment the same template is deployed for real, and the client never observes MalformedPolicyDocumentException.
Fix: PutResourcePolicy's policy-document validation (the Action/Effect/Principal element checks that run before the document is persisted).
Traces: secretsmanager-put-resource-policy-element-refusals#task#2 (cluster also covers task#3, task#4).

Cause 2 of 6: the policy a refused PutResourcePolicy should never have attached is readable afterwards.
AWS: when PutResourcePolicy is refused for a malformed document, no policy is attached, so a following GetResourcePolicy returns a response with no ResourcePolicy member for that secret.
Emulator: GetResourcePolicy returns ResourcePolicy carrying the document the refused call supplied (a Version/Statement JSON doc with Effect Allow, a Principal AWS role ARN and a secretsmanager action).
Why: the secret is reported as having a resource policy that AWS says does not exist, so permission audits and drift checks read a policy that is not there.
Fix: downstream of Cause 1 — once PutResourcePolicy refuses, nothing should reach the secret's resource-policy state.
Traces: secretsmanager-put-resource-policy-element-refusals#task#5 (cluster also covers task#7).

Cause 3 of 6: PutResourcePolicy refuses a policy document AWS accepts.
AWS: a well-formed resource policy is accepted with HTTP 200 and a body carrying ARN, Name and PolicyName "default" (the ARN and Name are the secret's; PolicyName is the fixed default policy name).
Emulator: the call answers HTTP 400 and no ARN/Name/PolicyName is returned.
Why: a legitimate policy attachment cannot be made at all, so any client that grants access through a resource policy is blocked.
Fix: PutResourcePolicy's policy-document validation — its accept path is over-strict for documents AWS admits.
Traces: secretsmanager-put-resource-policy-element-refusals#task#6.

Cause 4 of 6: DeleteResourcePolicy's non-default-PolicyName refusal uses an emulator-authored sentence.
AWS: Smithy DeleteResourcePolicy takes an optional PolicyName (ResourcePolicyNameType, @length 1..64, pattern ^[0-9A-Za-z\\-\\_]+$) and declares InvalidParameterException (400). A PolicyName other than the default is refused with HTTP 400, InvalidParameterException and the operation-specific sentence "Resource policy name is not valid for DeleteResourcePolicy." — entirely fixed text; the rejected name is not interpolated.
Emulator: it answers HTTP 400 with the message "Invalid PolicyName. You can only attach, modify or delete the default resource policy.", one sentence shared with PutResourcePolicy.
Why: a client matching AWS's message does not recognise the refusal, and the two operations are indistinguishable in logs.
Fix: the PolicyName validation in the DeleteResourcePolicy handler — it must emit its own AWS sentence.
Traces: secretsmanager-delete-resource-policy-name-pattern-mismatch#task#4 (cluster also covers secretsmanager-delete-resource-policy-policy-name-length-bounds#task#5 and secretsmanager-delete-resource-policy-policy-name-outside-character-class-refused#task#5).

Cause 5 of 6: GetResourcePolicy's not-found message drops the policy name.
AWS: GetResourcePolicy for a policy name that is not attached is refused HTTP 400 with the message "Secrets Manager can't find the specified policy for PolicyName: <policyName>" — the sentence frame up to "PolicyName: " is fixed text and the name after it is taken verbatim from the request's PolicyName member.
Emulator: it answers the generic "Secrets Manager can't find the specified resource policy.", with no policy name at all.
Why: a caller cannot tell which policy name was not found when several are probed, and message-matching clients fail.
Fix: the not-found construction in the GetResourcePolicy handler — interpolate the requested PolicyName into AWS's sentence frame.
Traces: secretsmanager-get-resource-policy-name-and-secret-id-length-edges#task#4 (cluster also covers secretsmanager-get-resource-policy-name-pattern-mismatch#task#4).

Cause 6 of 6: ValidateResourcePolicy reports an unsupported principal where AWS reports a syntax error.
AWS: Smithy ValidateResourcePolicy declares MalformedPolicyDocumentException and InvalidParameterException (both 400). For a policy document whose Principal element is not parseable as a principal, the refusal message is "This resource policy contains a syntax error." (fixed text) — the "unsupported principal" wording is reserved for a syntactically valid principal that the service does not support.
Emulator: the same document is refused HTTP 400 with "This resource policy contains an unsupported principal."
Why: the caller is told to change the principal when the document does not parse, so the suggested fix does not resolve the refusal.
Fix: the principal/document checks in the ValidateResourcePolicy handler — parse failures must be classified as syntax errors before principal support is judged.
Traces: secretsmanager-tag-name-rotation-rule-and-principal-edge-values#task#18.

## Evidence
Cause 1 (secretsmanager-put-resource-policy-element-refusals#task#2): expected HTTP 400 with {"__type": "MalformedPolicyDocumentException", "Message": "The Action element can contain only * or secretsmanager actions."}; got HTTP 200 with neither member present.
Cause 2 (#task#5): expected no $.ResourcePolicy in the GetResourcePolicy body; got the stored document (Version 2012-10-17, one Allow statement with a Principal AWS role ARN and Action secretsmanager:GetSecretValue).
Cause 3 (#task#6): expected HTTP 200 with $.ARN, $.Name and $.PolicyName "default"; got HTTP 400 and none of those members.
Cause 4 (secretsmanager-delete-resource-policy-name-pattern-mismatch#task#4): $.Message expected "Resource policy name is not valid for DeleteResourcePolicy.", got "Invalid PolicyName. You can only attach, modify or delete the default resource policy." (status 400 on both sides).
Cause 5 (secretsmanager-get-resource-policy-name-and-secret-id-length-edges#task#4): $.Message expected "Secrets Manager can't find the specified policy for PolicyName: <requested policy name>", got "Secrets Manager can't find the specified resource policy."
Cause 6 (secretsmanager-tag-name-rotation-rule-and-principal-edge-values#task#18): $.Message expected "This resource policy contains a syntax error.", got "This resource policy contains an unsupported principal."

## Steps to Reproduce
Cause 1: CreateSecret, then PutResourcePolicy with a document whose Action names a non-secretsmanager action (e.g. an s3 action) — answers 200 instead of MalformedPolicyDocumentException.
Cause 2: after Cause 1's accepted call, GetResourcePolicy on the same secret — the document is returned although AWS attached none.
Cause 3: CreateSecret, then PutResourcePolicy with a well-formed secretsmanager policy — refused 400 instead of returning ARN/Name/PolicyName "default".
Cause 4: CreateSecret, then DeleteResourcePolicy(SecretId, PolicyName=<any non-default name>).
Cause 5: CreateSecret, then GetResourcePolicy(SecretId, PolicyName=<a 64-char name that is not attached>).
Cause 6: ValidateResourcePolicy with a document whose Principal element does not parse.
