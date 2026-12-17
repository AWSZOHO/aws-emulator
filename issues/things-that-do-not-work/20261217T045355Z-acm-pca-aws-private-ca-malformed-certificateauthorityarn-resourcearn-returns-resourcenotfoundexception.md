Issue-Source: trace-sweep-divergence
Issue-Trace: acm-pca-describe-ca-arn-above-max-length-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-pca-describe-ca-arn-above-max-length-refused acm-pca-delete-policy-resource-arn-length-edge acm-pca-describe-audit-report-length-edges acm-pca-untag-certificate-authority-arn-and-tag-list-length-edges acm-pca-update-certificate-authority-arn-length-edge get-ca-certificate-ca-arn-length-edge issue-certificate-length-edges
Issue-Shape-Id: com.amazonaws.acmpca#ACMPrivateCA
Issue-Key: acm-pca|DescribeCertificateAuthority|4xx->4xx|$.__type
Issue-Key: acm-pca|DescribeCertificateAuthority|4xx->4xx|$.message
Issue-Key: acm-pca|DeletePolicy|4xx->4xx|$.__type
Issue-Key: acm-pca|DeletePolicy|4xx->4xx|$.message
Issue-Key: acm-pca|DescribeCertificateAuthorityAuditReport|4xx->4xx|$.__type
Issue-Key: acm-pca|DescribeCertificateAuthorityAuditReport|4xx->4xx|$.message
Issue-Key: acm-pca|UntagCertificateAuthority|4xx->4xx|$.__type
Issue-Key: acm-pca|UntagCertificateAuthority|4xx->4xx|$.message
Issue-Key: acm-pca|UpdateCertificateAuthority|4xx->4xx|$.__type
Issue-Key: acm-pca|UpdateCertificateAuthority|4xx->4xx|$.message
Issue-Key: acm-pca|GetCertificateAuthorityCertificate|4xx->4xx|$.__type
Issue-Key: acm-pca|GetCertificateAuthorityCertificate|4xx->4xx|$.message
Issue-Key: acm-pca|IssueCertificate|4xx->4xx|$.__type
Issue-Key: acm-pca|IssueCertificate|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: 5547f002e6ee2301eb3550b16cce41ea9ce5b220

# AWS Private CA: malformed CertificateAuthorityArn/ResourceArn returns ResourceNotFoundException instead of InvalidArnException

> _Note: this issue was identified against the code base at commit `5547f002e6ee2301eb3550b16cce41ea9ce5b220`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCertificateAuthority

## Description
Seven acm-pca operations that take an ARN input member do not validate the ARN's syntax/length before looking the certificate authority up in state. When the supplied ARN is not a well-formed acm-pca ARN (e.g. it exceeds the modeled maximum length, or otherwise fails the Arn pattern), AWS refuses the request as a malformed ARN; the emulator instead performs a state lookup, misses, and reports the CA as absent. All seven causes are the same defect in the same place: the ARN-shape check is missing from (or runs after) the CA lookup in each handler.

Cause 1 of 7 — DescribeCertificateAuthority (fixture acm-pca-describe-ca-arn-above-max-length-refused, step task#2).
AWS: Smithy: DescribeCertificateAuthority.CertificateAuthorityArn targets Arn, @required, @length min 5 max 200, @pattern ^arn:[\w+=/,.@-]+:acm-pca:[\w+=/,.@-]*:[0-9]*:[\w+=,.@-]+(/[\w+=,.@-]+)*$; modeled errors include InvalidArnException and ResourceNotFoundException. Recorded response: HTTP 400, __type 'InvalidArnException', message 'Not a valid arn.' (the whole message is fixed text — it carries no values from the request).
Emulator: HTTP 400 with __type 'ResourceNotFoundException' and message 'Could not find specified CA'.
Why: a client that branches on the error code cannot tell a client-side malformed-ARN bug from a CA that does not exist — it will retry or go create/await a CA instead of fixing the ARN it sent, and SDK error-type handlers for InvalidArnException never fire.
Fix: the operation's input validation — validate the ARN member against the Arn length/pattern and raise InvalidArnException before any state lookup.

Cause 2 of 7 — DeletePolicy (fixture acm-pca-delete-policy-resource-arn-length-edge, step task#2).
AWS: Smithy: DeletePolicy.ResourceArn targets Arn, @required, @length min 5 max 200, same @pattern; errors include InvalidArnException and ResourceNotFoundException. Recorded: 400, 'InvalidArnException', 'Not a valid arn.'.
Emulator: 400, 'ResourceNotFoundException', 'Could not find specified CA'.
Why: same as cause 1, on the resource-policy path.
Fix: DeletePolicy's input validation.

Cause 3 of 7 — DescribeCertificateAuthorityAuditReport (fixture acm-pca-describe-audit-report-length-edges, step task#2).
AWS: Smithy: DescribeCertificateAuthorityAuditReport.CertificateAuthorityArn targets Arn, @required, @length min 5 max 200, same @pattern; errors InvalidArgsException, InvalidArnException, ResourceNotFoundException. Recorded: 400, 'InvalidArnException', 'Not a valid arn.'.
Emulator: 400, 'ResourceNotFoundException', 'Could not find specified CA'.
Why: same as cause 1.
Fix: DescribeCertificateAuthorityAuditReport's input validation.

Cause 4 of 7 — UntagCertificateAuthority (fixture acm-pca-untag-certificate-authority-arn-and-tag-list-length-edges, step task#2).
AWS: Smithy: UntagCertificateAuthority.CertificateAuthorityArn targets Arn, @required, @length min 5 max 200, same @pattern; errors InvalidArnException, InvalidStateException, InvalidTagException, ResourceNotFoundException. Recorded: 400, 'InvalidArnException', 'Not a valid arn.'.
Emulator: 400, 'ResourceNotFoundException', 'Could not find specified CA'.
Why: same as cause 1, on the tagging path.
Fix: UntagCertificateAuthority's input validation.

Cause 5 of 7 — UpdateCertificateAuthority (fixture acm-pca-update-certificate-authority-arn-length-edge, step task#2).
AWS: Smithy: UpdateCertificateAuthority.CertificateAuthorityArn targets Arn, @required, @length min 5 max 200, same @pattern; errors include InvalidArnException and ResourceNotFoundException. Recorded: 400, 'InvalidArnException', 'Not a valid arn.'.
Emulator: 400, 'ResourceNotFoundException', 'Could not find specified CA'.
Why: same as cause 1, on the CA-mutation path.
Fix: UpdateCertificateAuthority's input validation.

Cause 6 of 7 — GetCertificateAuthorityCertificate (fixture get-ca-certificate-ca-arn-length-edge, step task#2).
AWS: Smithy: GetCertificateAuthorityCertificate.CertificateAuthorityArn targets Arn, @required, @length min 5 max 200, same @pattern; errors InvalidArnException, InvalidStateException, ResourceNotFoundException. Recorded: 400, 'InvalidArnException', 'Not a valid arn.'.
Emulator: 400, 'ResourceNotFoundException', 'Could not find specified CA'.
Why: same as cause 1.
Fix: GetCertificateAuthorityCertificate's input validation.

Cause 7 of 7 — IssueCertificate (fixture issue-certificate-length-edges, step task#2).
AWS: Smithy: IssueCertificate.CertificateAuthorityArn targets Arn, @required, @length min 5 max 200, same @pattern; errors include InvalidArnException and ResourceNotFoundException. Recorded: 400, 'InvalidArnException', 'Not a valid arn.'.
Emulator: 400, 'ResourceNotFoundException', 'Could not find specified CA'.
Why: same as cause 1, on the issuance path — a caller issuing certificates in a loop treats this as a transient/absent-CA condition and retries forever.
Fix: IssueCertificate's input validation.

None of the currently open acm-pca issues covers this: 20261216T212447Z-acm-pca-aws-private-ca-ca-state-gates-and-importcertificateauthoritycertificate.md concerns CA-state gates and ImportCertificateAuthorityCertificate validation, not ARN-syntax refusal.

## Evidence
Replay of simparity-wire-aws-v1, 7 mismatch clusters, all status 400 -> 400 with diverging $.__type and $.message.
Expected (recorded AWS): {"__type": "InvalidArnException", "message": "Not a valid arn."}
Actual (emulator):      {"__type": "ResourceNotFoundException", "message": "Could not find specified CA"}
Clusters: acm-pca|DescribeCertificateAuthority (acm-pca-describe-ca-arn-above-max-length-refused#task#2); acm-pca|DeletePolicy (acm-pca-delete-policy-resource-arn-length-edge#task#2); acm-pca|DescribeCertificateAuthorityAuditReport (acm-pca-describe-audit-report-length-edges#task#2); acm-pca|UntagCertificateAuthority (acm-pca-untag-certificate-authority-arn-and-tag-list-length-edges#task#2); acm-pca|UpdateCertificateAuthority (acm-pca-update-certificate-authority-arn-length-edge#task#2); acm-pca|GetCertificateAuthorityCertificate (get-ca-certificate-ca-arn-length-edge#task#2); acm-pca|IssueCertificate (issue-certificate-length-edges#task#2).
Message anatomy: 'Not a valid arn.' is entirely fixed text for this error class; no request or state value is interpolated.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the acm-pca wire fixtures (replay_wire_corpus).
2. Call any of the seven operations with the ARN member set to a syntactically invalid acm-pca ARN — e.g. a value longer than the modeled 200-character maximum, or one that does not match the Arn pattern — while supplying otherwise valid inputs.
3. Observe HTTP 400 with __type 'ResourceNotFoundException' and message 'Could not find specified CA'.
4. Expected: HTTP 400 with __type 'InvalidArnException' and message 'Not a valid arn.', emitted before any CA lookup.
