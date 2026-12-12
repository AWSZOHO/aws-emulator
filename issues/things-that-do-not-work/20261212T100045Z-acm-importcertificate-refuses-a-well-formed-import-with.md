Issue-Source: trace-sweep-divergence
Issue-Trace: acm-certificate-error-paths
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-certificate-error-paths
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|ImportCertificate|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 12692c06ef0fa50321a50f93f8ac8ab8060a7be7

# ACM ImportCertificate refuses a well-formed import with HTTP 400 instead of minting a certificate ARN

> _Note: this issue was identified against the code base at commit `12692c06ef0fa50321a50f93f8ac8ab8060a7be7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportCertificate

## Description
Cause 1 of 1: ImportCertificate refuses an import AWS accepts.

AWS: Smithy (services/service-com-amazonaws-acm-certificatemanager/smithy-model) models ImportCertificate(Certificate: CertificateBodyBlob @required @length 1..32768; PrivateKey: PrivateKeyBlob @required @sensitive; CertificateChain: CertificateChainBlob @length 1..2097152; CertificateArn: Arn @length 20..2048 @pattern ^arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$; Tags: TagList @length 1..50) -> ImportCertificateResponse{CertificateArn}, with client errors ConflictException, InvalidArnException, InvalidParameterException, InvalidTagException, LimitExceededException, ResourceNotFoundException, TagPolicyException, TooManyTagsException and ValidationException (all HTTP 400). An import of PEM material that satisfies the operation's documented guidelines — one PEM-encoded certificate, a matching unencrypted PEM private key, a non-empty Issuer, the serving instant inside the certificate's Not Before/Not After window — is answered with HTTP 200 and the ARN the certificate is stored under. The recorded response for this step is HTTP 200 carrying CertificateArn (the ARN value itself is per-run and not a requirement).

Emulator: the same request is refused with HTTP 400. Because the status itself diverged, the replay compared no response-body members, so the error code and message the emulator returns were not captured by this step; every 400 this handler can produce is one of its modeled client refusals (ValidationException with one of the fixed sentences "The certificate is expired. You can Import a certificate only during its validity period.", "The certificate is not valid yet. You can Import a certificate only during its validity period.", "The certificate field contains more than one certificate. You can specify only one certificate in this field.", "The certificate is not PEM-encoded or is not valid.", "The private key is not PEM-encoded or is not valid.", "ACM does not support this key type.", "The certificate chain is not PEM-encoded or is not valid.", "A certificate in the chain is expired. You can Import a certificate only during its validity period.", or InvalidParameterException for an empty Issuer / no subject name). Each of those sentences is fixed text with nothing of the request interpolated.

Hypothesis: the refusal comes from one of the material gates in imported_certificate() rather than from the request's parameters — most plausibly the validity-window gate, which is evaluated against std::time::SystemTime::now() (the handler takes `now` from the wall clock), so material whose Not Before/Not After window does not bracket the emulator host's current instant is rejected even though the import is otherwise admissible; the one-certificate gate on the Certificate member, the public/private key-pair match in check_private_key(), and the key-type gate in public_key() (which admits only RSA_1024/2048/3072/4096 and EC prime256v1/secp384r1/secp521r1) are the other candidates. The divergence itself — 400 where 200 is required — is recorded regardless of which gate fires.

Why: ImportCertificate is the only way a client gets an IMPORTED, already-ISSUED certificate into ACM. A client that imports its own third-party material gets a modeled client refusal and no ARN, so nothing downstream (DescribeCertificate, GetCertificate, ListCertificates/SearchCertificates, tagging, UpdateCertificateOptions, and every integrated service that references an ACM ARN) can ever observe an imported certificate. In this fixture the refusal happens in setup, so the dependent step of the same fixture is blocked and never exercised at all — the whole imported-certificate error-path surface is unreachable.

Fix: the operation's validation in the ImportCertificate handler — services/service-com-amazonaws-acm-certificatemanager/src/ops/import_certificate.rs, in imported_certificate() and the gates it calls (one_certificate(), certificate_chain(), check_private_key(), public_key()): admit material AWS admits, and keep each refusal for the case its documented guideline names.

Traces: acm-certificate-error-paths#setup#1.

## Evidence
Replayed fixture step acm-certificate-error-paths#setup#1, operation ImportCertificate (service acm), verdict mismatch.
Expected: HTTP 200 with ImportCertificateResponse{CertificateArn: <per-run ARN, shape-asserted only>}.
Actual:   HTTP 400 (a modeled client refusal; the body was not compared because the status diverged).
Replay detail verbatim: "status: expected 200, got 400".
Consequence in the same replay: steps_blocked = 1 — the step of this fixture that depends on the imported certificate could not run.
Source confirmation in the checkout: services/service-com-amazonaws-acm-certificatemanager/src/ops/import_certificate.rs is implemented (not a 501 scaffold stub) and returns Err(...) with ValidationException/InvalidParameterException/InvalidArnException/InvalidTagException/LimitExceededException from the material gates in imported_certificate(); `now` is std::time::SystemTime::now() at line 246, and the validity-window gate refuses material the wall-clock instant falls outside of.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Observe fixture acm-certificate-error-paths, step setup#1: acm ImportCertificate with the recorded Certificate/PrivateKey PEM bodies answers HTTP 400 where the recording has HTTP 200 with a CertificateArn.
4. Equivalently, by hand: call acm.import_certificate(Certificate=<one PEM certificate>, PrivateKey=<the matching unencrypted PEM key>) against the emulator and observe the 400 refusal instead of 200 + CertificateArn; the follow-on step of the fixture that needs the imported ARN is then blocked.
