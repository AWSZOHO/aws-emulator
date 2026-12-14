Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm.import-certificate-expired-rejected
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm.import-certificate-expired-rejected|_error_code#12|AssertionError|raise AssertionError(f"expected a rejection, but the call succeeded and returned {result!r}")
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 2bb1e23065cb048aa1843d30959de5cc4931711e

# ACM ImportCertificate accepts an already-expired certificate (HTTP 200 + ARN) instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `2bb1e23065cb048aa1843d30959de5cc4931711e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportCertificate

## Description
Cause 1 of 1: ImportCertificate performs no validity-period check on the supplied certificate, so a PEM whose notBefore AND notAfter are both in the past is imported successfully and becomes a real, listed ACM certificate.

Failing check ids: acm.import-certificate-expired-rejected

AWS: ImportCertificate's own operation documentation states the import guideline explicitly — "The current time must be between the Not Before and Not After certificate fields." (Smithy: ImportCertificate documentation, guideline list). The operation models ValidationException (errorKind client, httpError 400; Smithy: ImportCertificate errors include ValidationException with awsQueryError code ValidationError) among its errors. Real AWS therefore refuses an expired certificate at import with HTTP 400 and error code ValidationException, and the message names expiry as the reason. Message template, as AWS words it for this error class — all fixed text, no variable parts interpolated from the request or state:
  "The certificate is expired. You can Import a certificate only during its validity period."
No certificate resource is created: nothing appears in ListCertificates for the certificate's domain, and nothing is placed in the CertificateStatuses=[EXPIRED] bucket (a refused import never consumes a status bucket, because no resource exists).

Emulator: the call SUCCEEDS. The replay shows HTTP 200 with a minted ARN body: {'CertificateArn': 'arn:aws:acm:<region>:<account>:certificate/<uuid>', ... 'HTTPStatusCode': 200 ...}. Nothing is refused, so the check's `_error_code` helper raises "expected a rejection, but the call succeeded and returned ...". The emulator never compares the current time against the certificate's notBefore/notAfter at all; the generated ARN is an ordinary stored certificate, so the expired material is persisted and subsequently listable. (The ARN/uuid/region/account in the replay line are per-run values, not part of the requirement.)

Why: this is an overly-permissive accept. A client that relies on AWS refusing expired material at the boundary — a certificate-rotation pipeline, an IaC apply, a CI job that imports a freshly minted leaf — gets a 200 and an ARN for a certificate that can never serve TLS. The error is then discovered far downstream, when an ELB/CloudFront/API Gateway association presents an expired chain to clients, instead of at the ImportCertificate call that AWS fails fast. Worse, the emulator's account accumulates phantom expired certificates that count toward listings and quota, and any negative test asserting "expired imports are rejected" silently passes against the emulator while failing against AWS. Code paths that branch on ClientError('ValidationException') never execute.

Fix: belongs in the ImportCertificate handler's input validation in the ACM service crate — the certificate-material parsing/validation step that already decodes the PEM must additionally assert that the current time falls within [notBefore, notAfter] and, when it does not, return ValidationException (HTTP 400) with the message above, BEFORE any certificate is minted or inserted into state, so that neither ListCertificates nor the EXPIRED status bucket observes the refused import.

Related open ACM issues do not cover this: 20261022T143245Z-acm-certificate-representation-dns-validation-and-error-message.md covers certificate representation/DNS-validation and RequestCertificate wildcard-position messages, and 20261211T115629Z-acm-refuses-two-tag-and-certificate-option-requests.md covers the opposite direction (requests AWS accepts that the emulator refuses). This is an ImportCertificate validity-period gap and is net-new.

## Evidence
Check: acm.import-certificate-expired-rejected (verdict: mismatch)

Expected (real AWS): ImportCertificate with a self-signed certificate minted notBefore = now-400d, notAfter = now-30d is refused:
  HTTP 400
  Error.Code    = "ValidationException"
  Error.Message = "The certificate is expired. You can Import a certificate only during its validity period."
  (entire message is fixed text for this error class)
and the effect is ABSENT: ListCertificates (with Includes.keyTypes widened to the whole KeyAlgorithm enum) shows no certificate whose DomainName or SubjectAlternativeNameSummaries contain the expired certificate's domain, and ListCertificates(CertificateStatuses=["EXPIRED"]) likewise shows none.

Actual (emulator): the call returned HTTP 200 and created the certificate:
  AssertionError: expected a rejection, but the call succeeded and returned
  {'CertificateArn': 'arn:aws:acm:us-west-2:000000000000:certificate/9c071b3a-fdb2-4cc5-b57f-def363eea76b',
   'ResponseMetadata': {'HTTPStatusCode': 200,
                        'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1',
                                        'content-length': '104'},
                        'RetryAttempts': 0}}
raised at check_acm_import_certificate_expired_rejected.py line 126 (_error_code), reached from line 181 in run.
(The ARN, uuid, region and account above are per-run values; the requirement is the 400/ValidationException/message and the absence of the resource.)

Control leg: the same check first imports a VALID pair differing only in notAfter; that import is accepted and reaches Status=ISSUED on the emulator, confirming the divergence is specifically the missing validity-period check and not a broken ImportCertificate path.

Smithy citations: ImportCertificate documentation — "The current time must be between the Not Before and Not After certificate fields."; ImportCertificate errors — ValidationException (errorKind: client, httpError: 400, awsQueryError code ValidationError); ImportCertificate.Certificate -> CertificateBodyBlob (blob, @length 1..32768, required); ImportCertificate.PrivateKey -> PrivateKeyBlob (blob, @length 1..8192, required, sensitive).

## Steps to Reproduce
1. git_clone() the repo and boot the emulator (run_behavioral_suite builds and starts it).
2. Mint a throwaway self-signed X.509 pair that is ALREADY EXPIRED — notBefore = now - 400 days, notAfter = now - 30 days (e.g. cryptography's CertificateBuilder with not_valid_before/not_valid_after set accordingly), PEM-encoded with an unencrypted PKCS#8 private key.
3. Call acm.import_certificate(Certificate=<expired cert PEM>, PrivateKey=<key PEM>).
4. Observe: the emulator answers HTTP 200 with a CertificateArn. Expected: HTTP 400, Error.Code "ValidationException", Error.Message "The certificate is expired. You can Import a certificate only during its validity period."
5. Call acm.list_certificates with Includes={"keyTypes": ["RSA_1024","RSA_2048","RSA_3072","RSA_4096","EC_prime256v1","EC_secp384r1","EC_secp521r1"]} and again with CertificateStatuses=["EXPIRED"]. Observe the refused certificate's domain is present in the emulator's listings; on AWS it is absent from both because no resource was created.
6. Control (should keep passing): import a pair identical except notAfter = now + 365 days; it is accepted and reaches Status=ISSUED.
7. Re-replay acm.import-certificate-expired-rejected to confirm the fix.
