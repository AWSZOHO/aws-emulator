Issue-Source: trace-sweep-divergence
Issue-Trace: iam-service-last-accessed-arn-length-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-service-last-accessed-arn-length-bounds iam-simulate-principal-policy-exclusion-list-bound iam-workload-identity-outbound-signer-create-refusals iam-workload-identity-outbound-signer-delete-refusals
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GenerateServiceLastAccessedDetails|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|GenerateServiceLastAccessedDetails|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|SimulatePrincipalPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|CreateWorkloadIdentityProviderOutboundSigner|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|DeleteWorkloadIdentityProviderOutboundSigner|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 138ddd8cba22faca337dae9e1d28bf7095887a3f

# iam refusal rendering diverges: wrong error code and echoed request values in validation messages

> _Note: this issue was identified against the code base at commit `138ddd8cba22faca337dae9e1d28bf7095887a3f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GenerateServiceLastAccessedDetails

## Description
The emulator's client-refusal rendering for IAM input validation does not match AWS: it picks the wrong Error.Code for an unparseable ARN, and its '1 validation error detected: …' sentences echo the rejected request value where AWS does not (and render one member's pattern with anchors AWS does not print). 4 causes, all HTTP 400 refusals where the status is right and only the error code and/or message text diverge.

Cause 1 of 4: GenerateServiceLastAccessedDetails answers InvalidInput with an echoing message instead of ValidationError with AWS's fixed sentence for an unparseable (over-length) ARN.
AWS: Smithy: GenerateServiceLastAccessedDetails input Arn @required, arnType @length min 20 max 2048; modeled errors InvalidInputException (awsQueryError code 'InvalidInput', 400) and NoSuchEntityException. Recorded behavior: for an ARN whose path makes it unparseable AWS refuses at the query front door with HTTP 400, Error.Code 'ValidationError' and Error.Message 'Invalid ARN:  Could not be parsed!' — that whole sentence is fixed text (including the double space after the colon) and has NO variable part: the offending ARN is not echoed.
Emulator: HTTP 400 with Error.Code 'InvalidInput' and a message that reflects the whole submitted ARN back ('ARN <the submitted arn> …').
Why: a client branching on the error code sees InvalidInput where AWS reports the front-door ValidationError, so retry/validation handling takes the wrong branch, and the message does not match AWS's fixed text at all.
Fix: the ARN parse/length validation path for GenerateServiceLastAccessedDetails (and the shared query front-door error mapping it uses) must raise the ValidationError code with AWS's fixed sentence instead of the modeled InvalidInput with a value-echoing message.
Traces: iam-service-last-accessed-arn-length-bounds#task#3 (cluster also covers task#5). Related open issue 20261211T194948Z-iam-over-length-arn-is-not-length-validated-on.md does not carry this step's replay key (the replay reports this cluster unowned).

Cause 2 of 4: SimulatePrincipalPolicy's PolicyExclusionList bound refusal carries a different message than AWS's.
AWS: Smithy: SimulatePrincipalPolicy.PolicyExclusionList targets PolicyExclusionsListType @length min 0 max 256, whose member is the PolicyIdentifier union (PolicyType | PolicyArn | InlinePolicyIdentifier). Recorded behavior: AWS refuses with HTTP 400 and an Error.Message beginning '1 validation error detected: Value '[PolicyIdentifier(inlinePolicyIdentifier=InlinePolicyIdentifierType(policyName=<name>, attachmentType=<entity type>, attachmentName=<entity name>)), PolicyIdentifier(policyArn=<arn>), …]' …' — the fixed text is the '1 validation error detected: Value '…' at '<member>' failed to satisfy constraint: …' frame, and the variable part is the submitted exclusion list rendered member by member in the SDK's structured form (PolicyIdentifier(policyArn=…) / PolicyIdentifier(inlinePolicyIdentifier=InlinePolicyIdentifierType(policyName=…, attachmentType=…, attachmentName=…))), with the names/ARNs taken from the request.
Emulator: status 400 is right but $.ErrorResponse.Error.Message is a different sentence — it does not reproduce AWS's rendering of the submitted PolicyIdentifier list (the replay record truncates both texts past the value rendering, so only the divergence of the Message member is captured).
Why: clients and SDK tests that match AWS's validation sentence for an over-long exclusion list get an unrecognised message for a correctly-refused request.
Fix: the SimulatePrincipalPolicy input-validation message builder for the PolicyExclusionList length constraint (the union member rendering in particular).
Traces: iam-simulate-principal-policy-exclusion-list-bound#task#5.

Cause 3 of 4: CreateWorkloadIdentityProviderOutboundSigner's accountId pattern refusal echoes the rejected value and prints the anchored pattern.
AWS: Smithy: WorkloadIdentityPrivateCa.AccountId @required, accountIdType @pattern ^\d{12}$ (reached as OutboundSigner.X509.AccountId); modeled error InvalidInputException (InvalidInput/400). Recorded behavior: HTTP 400 with Error.Message '1 validation error detected: Value at 'outboundSigner.x509.accountId' failed to satisfy constraint: Member must satisfy regular expression pattern: \d{12}'. Fixed text: '1 validation error detected: Value at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>'. Variable parts: the member path from the request shape and the pattern — AWS prints NO rejected value for this member and renders this pattern without its ^…$ anchors.
Emulator: '1 validation error detected: Value '<the submitted account id>' at 'outboundSigner.x509.accountId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\d{12}$' — it inserts Value '<submitted value>' and prints the anchored pattern.
Why: the refusal text differs from AWS's for every bad account id, and a value AWS deliberately does not echo is reflected back to the caller.
Fix: IAM's constraint-violation message builder for nested union/structure members (value omission and pattern rendering), used by the workload-identity outbound-signer validation.
Traces: iam-workload-identity-outbound-signer-create-refusals#task#4.

Cause 4 of 4: DeleteWorkloadIdentityProviderOutboundSigner's certificateAuthorityId pattern refusal echoes the rejected value.
AWS: Smithy: WorkloadIdentityPrivateCa.CertificateAuthorityId @required, workloadIdentityCertificateAuthorityIdType @length 1..256 @pattern ^[a-zA-Z0-9_-]+$; modeled error InvalidInputException (InvalidInput/400). Recorded behavior: HTTP 400 with Error.Message '1 validation error detected: Value at 'outboundSigner.x509.certificateAuthorityId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_-]+$' — fixed frame as in cause 3, variable parts are the member path and the pattern as modeled; again no rejected value is echoed.
Emulator: '1 validation error detected: Value '<the submitted certificate authority id>' at 'outboundSigner.x509.certificateAuthorityId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_-]+$' — identical except that it inserts Value '<submitted value>'.
Why: same as cause 3; the refusal sentence does not match AWS's for any malformed CA id.
Fix: the same constraint-violation message builder, on the DeleteWorkloadIdentityProviderOutboundSigner validation path.
Traces: iam-workload-identity-outbound-signer-delete-refusals#task#2.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (emulator_up=true, 3019 steps, 209 mismatched):

Cause 1 — iam-service-last-accessed-arn-length-bounds#task#3, GenerateServiceLastAccessedDetails, status 400 both sides: $.ErrorResponse.Error.Code expected 'ValidationError', got 'InvalidInput'; $.ErrorResponse.Error.Message expected 'Invalid ARN:  Could not be parsed!', got 'ARN arn:aws:iam::000000000000:user/qqqqqqqqq/qqqqqqqqq/…' (the emulator echoes the entire submitted ARN). affected: task#3, task#5.

Cause 2 — iam-simulate-principal-policy-exclusion-list-bound#task#5, SimulatePrincipalPolicy, status 400 both sides, divergence key '$.ErrorResponse.Error.Message' only: expected "1 validation error detected: Value '[PolicyIdentifier(inlinePolicyIdentifier=InlinePolicyIdentifierType(policyName=object-reader, attachmentType=user, attachmentName=…)), PolicyIdentifier(policyArn=arn:aws:iam::000000000000:policy/…-unattached-002), …]'…" (recorded text truncated by the replay record); the emulator's Message does not match it.

Cause 3 — iam-workload-identity-outbound-signer-create-refusals#task#4, CreateWorkloadIdentityProviderOutboundSigner, status 400 both sides: expected "1 validation error detected: Value at 'outboundSigner.x509.accountId' failed to satisfy constraint: Member must satisfy regular expression pattern: \\d{12}", got "1 validation error detected: Value '12345678901' at 'outboundSigner.x509.accountId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\d{12}$".

Cause 4 — iam-workload-identity-outbound-signer-delete-refusals#task#2, DeleteWorkloadIdentityProviderOutboundSigner, status 400 both sides: expected "1 validation error detected: Value at 'outboundSigner.x509.certificateAuthorityId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_-]+$", got "1 validation error detected: Value 'ca id with spaces' at 'outboundSigner.x509.certificateAuthorityId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_-]+$".

(The concrete account id, CA id, policy names and ARNs above are the recorded requests' values filling the template; the requirement is the fixed text, the member path, the pattern rendering and the omission of the rejected value — not these literals.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture iam-service-last-accessed-arn-length-bounds, step task#3 — GenerateServiceLastAccessedDetails with an ARN whose path cannot be parsed; compare Error.Code (ValidationError vs InvalidInput) and Error.Message ('Invalid ARN:  Could not be parsed!' vs an ARN-echoing sentence). Step task#5 of the same fixture repeats it.
3. Cause 2: replay fixture iam-simulate-principal-policy-exclusion-list-bound, step task#5 — SimulatePrincipalPolicy with a PolicyExclusionList past its modeled bound; compare $.ErrorResponse.Error.Message against the recorded AWS text.
4. Cause 3: replay fixture iam-workload-identity-outbound-signer-create-refusals, step task#4 — CreateWorkloadIdentityProviderOutboundSigner whose OutboundSigner.X509.AccountId is not 12 digits; compare the validation message (value echoed, pattern anchored).
5. Cause 4: replay fixture iam-workload-identity-outbound-signer-delete-refusals, step task#2 — DeleteWorkloadIdentityProviderOutboundSigner whose OutboundSigner.X509.CertificateAuthorityId violates ^[a-zA-Z0-9_-]+$; compare the validation message (value echoed).
