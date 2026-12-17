Issue-Source: trace-sweep-divergence
Issue-Trace: list-certificates-includes-key-types-enum
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: list-certificates-includes-key-types-enum request-certificate-key-algorithm-cells
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|ListCertificates|4xx->4xx|$.message
Issue-Key: acm|ListCertificates|2xx->4xx|$.CertificateSummaryList
Issue-Key: acm|ListCertificates|2xx->4xx|status
Issue-Key: acm|RequestCertificate|4xx->4xx|$.message
Issue-Key: acm|DescribeCertificate|2xx->2xx|$.Certificate.SignatureAlgorithm
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: bc8b625f1f3b1b063daeb9945a737bde908b5219

# ACM key-algorithm enum set is stale: ML_DSA values refused and EC-384 signature algorithm wrong

> _Note: this issue was identified against the code base at commit `bc8b625f1f3b1b063daeb9945a737bde908b5219`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCertificates

## Description
Four root causes around the key-algorithm surface. The emulator's accepted key-algorithm set is narrower than the one AWS serves, which both refuses requests AWS accepts and renders the wrong set in refusal messages; separately, the signature algorithm derived from an EC key is wrong. All four must be closed before this issue is submitted.

Cause 1 of 4: ListCertificates refuses a request carrying a post-quantum key type that AWS accepts, returning HTTP 400 instead of HTTP 200 with an (empty) CertificateSummaryList.
AWS: recorded behavior only — Smithy: ListCertificates.Includes targets Filters, whose keyTypes member targets KeyAlgorithmList of KeyAlgorithm; the on-disk model's KeyAlgorithm enum holds only [RSA_1024, RSA_2048, RSA_3072, RSA_4096, EC_prime256v1, EC_secp384r1, EC_secp521r1] and is therefore STALE relative to the recording. The recorded response is HTTP 200 with CertificateSummaryList: [] for a keyTypes filter containing the ML_DSA members, i.e. AWS accepts ML_DSA_44, ML_DSA_65 and ML_DSA_87 as key types and simply matches no certificate.
Emulator: HTTP 400 (ValidationException) and no CertificateSummaryList at all, because it validates keyTypes against the stale 7-value set.
Why: a client filtering for post-quantum certificates gets a hard refusal where AWS returns a well-formed empty page, so enumeration and pagination over the certificate list breaks outright rather than returning nothing.
Fix: the KeyAlgorithm value set used by the acm crate's input validation (and the enum it is generated from) must carry the ML_DSA members; the ListCertificates handler must then filter rather than refuse.
Traces: list-certificates-includes-key-types-enum#task#5.

Cause 2 of 4: when ListCertificates DOES legitimately refuse an unknown keyTypes member, the enum set rendered in the message omits the ML_DSA values, lists the known values in a different order from AWS, and drops the null-constraint clause.
AWS: recorded behavior only (same stale-model caveat). Recorded response: HTTP 400, message "1 validation error detected: Value of the input at 'includes.keyTypes' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [RSA_1024, RSA_2048, ML_DSA_87, ML_DSA_65, ML_DSA_44, EC_secp384r1, EC_prime256v1, EC_secp521r1, RSA_3072, RSA_4096], Member must not be null]". Fixed text: the "1 validation error detected: Value of the input at '" ... "' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [" ... "], Member must not be null]" envelope, with the member path from the request and the enum members in AWS's ordering.
Emulator: HTTP 400 with the same code but "...Member must satisfy constraint: [Member must satisfy enum value set: [RSA_1024, RSA_2048, RSA_3072, RSA_4096, EC_prime256v1, EC_secp384r1, EC_secp521r1]]" — three members missing, a different ordering, and the trailing "Member must not be null" clause of the list-member constraint absent.
Why: a client reading the message is told the post-quantum algorithms do not exist, and text matching on the refusal fails.
Fix: the same KeyAlgorithm value set plus the list-member constraint rendering (both the enum clause and the not-null clause) in the ListCertificates validation path.
Traces: list-certificates-includes-key-types-enum#task#1, list-certificates-includes-key-types-enum#task#2, list-certificates-includes-key-types-enum#task#3.

Cause 3 of 4: RequestCertificate's keyAlgorithm refusal renders the same truncated, reordered enum set.
AWS: recorded behavior only (stale model as above). Smithy: RequestCertificate.KeyAlgorithm targets KeyAlgorithm. Recorded response: HTTP 400, message "1 validation error detected: Value of the input at 'keyAlgorithm' failed to satisfy constraint: Member must satisfy enum value set: [RSA_1024, RSA_2048, ML_DSA_87, ML_DSA_65, ML_DSA_44, EC_secp384r1, EC_prime256v1, EC_secp521r1, RSA_3072, RSA_4096]" — fixed envelope, member name from the request, enum members in AWS's ordering.
Emulator: "...enum value set: [RSA_1024, RSA_2048, RSA_3072, RSA_4096, EC_prime256v1, EC_secp384r1, EC_secp521r1]".
Why: as cause 2; a caller discovering the supported algorithms from the refusal is told ML_DSA is unsupported.
Fix: as causes 1-2, in the RequestCertificate handler's keyAlgorithm validation.
Traces: request-certificate-key-algorithm-cells#task#1.

Cause 4 of 4: a certificate requested with an EC P-384 key reports SignatureAlgorithm SHA256WITHECDSA instead of SHA384WITHECDSA.
AWS: Smithy: CertificateDetail.SignatureAlgorithm is a free String the service populates; the model does not state the mapping, so this is recorded behavior only. The recording shows DescribeCertificate returning SHA384WITHECDSA for a certificate whose KeyAlgorithm is the secp384r1 curve — i.e. the digest strength tracks the EC curve rather than being fixed at SHA-256.
Emulator: HTTP 200 but $.Certificate.SignatureAlgorithm is SHA256WITHECDSA for the same request, so the field is constant per key family instead of per curve.
Why: a client that pins or displays the certificate's signature algorithm (compliance checks, policy gates that require SHA-384 with P-384) reads a weaker algorithm than the certificate actually carries.
Fix: the signature-algorithm derivation in the certificate-issuance state of the acm crate (RequestCertificate's certificate materialisation), which must map each EC curve to its paired digest.
Traces: request-certificate-key-algorithm-cells#task#3.

Related open issue that does NOT cover these: 20261211T115629Z-acm-certificate-and-domain-validation-projections-misreport-four.md (other response projections).

## Evidence
Cause 1 — ListCertificates (list-certificates-includes-key-types-enum#task#5): status expected 200, got 400; $.CertificateSummaryList expected [], got None.
Cause 2 — ListCertificates, status 400 both sides; $.message expected "1 validation error detected: Value of the input at 'includes.keyTypes' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [RSA_1024, RSA_2048, ML_DSA_87, ML_DSA_65, ML_DSA_44, EC_secp384r1, EC_prime256v1, EC_secp521r1, RSA_3072, RSA_4096], Member must not be null]", got "1 validation error detected: Value of the input at 'includes.keyTypes' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [RSA_1024, RSA_2048, RSA_3072, RSA_4096, EC_prime256v1, EC_secp384r1, EC_secp521r1]]" (3 steps).
Cause 3 — RequestCertificate, status 400 both sides; $.message expected "...at 'keyAlgorithm' failed to satisfy constraint: Member must satisfy enum value set: [RSA_1024, RSA_2048, ML_DSA_87, ML_DSA_65, ML_DSA_44, EC_secp384r1, EC_prime256v1, EC_secp521r1, RSA_3072, RSA_4096]", got "...[RSA_1024, RSA_2048, RSA_3072, RSA_4096, EC_prime256v1, EC_secp384r1, EC_secp521r1]".
Cause 4 — DescribeCertificate, status 200 both sides; $.Certificate.SignatureAlgorithm expected 'SHA384WITHECDSA', got 'SHA256WITHECDSA'.
On-disk model cross-check: com.amazonaws.acm#KeyAlgorithm enumerates only RSA_1024, RSA_2048, RSA_3072, RSA_4096, EC_prime256v1, EC_secp384r1, EC_secp521r1 — the recordings show AWS accepting ML_DSA_44/65/87 in addition, so the model is behind the wire.

## Steps to Reproduce
1. Replay fixture list-certificates-includes-key-types-enum step task#5: ListCertificates(Includes={keyTypes:[<ML_DSA members>]}) -> expect HTTP 200 with CertificateSummaryList: [], observe HTTP 400 (cause 1).
2. Replay list-certificates-includes-key-types-enum task#1/task#2/task#3: ListCertificates with an unknown keyTypes member and compare the rendered enum value set and the trailing not-null clause in $.message (cause 2).
3. Replay request-certificate-key-algorithm-cells task#1: RequestCertificate with an unknown KeyAlgorithm and compare the rendered enum value set (cause 3).
4. Replay request-certificate-key-algorithm-cells task#3: RequestCertificate with KeyAlgorithm=EC_secp384r1, then DescribeCertificate and read $.Certificate.SignatureAlgorithm (cause 4).
