Issue-Source: trace-sweep-divergence
Issue-Trace: transfer-certificate-blob-preserved
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: transfer-certificate-blob-preserved
Issue-Shape-Id: com.amazonaws.transfer#TransferService
Issue-Key: transfer|DescribeCertificate|2xx->2xx|$.Certificate.Status
Issue-Finder-Service: com.amazonaws.transfer#TransferService
Issue-Trace-Services: com.amazonaws.transfer#TransferService
Issue-Commit: 4654bfd86b7bc894238474113c1dac777697f956

# transfer DescribeCertificate reports INACTIVE for a certificate AWS reports as ACTIVE

> _Note: this issue was identified against the code base at commit `4654bfd86b7bc894238474113c1dac777697f956`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCertificate

## Description
Cause 1 of 1: DescribeCertificate derives DescribedCertificate.Status from the stored validity window compared against the emulator host's wall clock, and answers INACTIVE for a record whose window members it serves back are exactly the ones AWS serves with Status=ACTIVE.

AWS: Smithy (services/service-com-amazonaws-transfer-transferservice/smithy-model/com-amazonaws-transfer-transferservice.json) — DescribedCertificate.Status: "A certificate's status can be either ACTIVE or INACTIVE. You can set ActiveDate and InactiveDate in the UpdateCertificate call. If you set values for these parameters, those values are used to determine whether the certificate has a status of ACTIVE or INACTIVE. If you don't set values for ActiveDate and InactiveDate, we use the NotBefore and NotAfter date as specified on the X509 certificate to determine when a certificate is active and when it is inactive." The recorded response for this fixture's ImportCertificate + DescribeCertificate round trip reports HTTP 200 with $.Certificate.Status = 'ACTIVE', and every other member of the record — ActiveDate, InactiveDate, NotBeforeDate, NotAfterDate, Serial, Certificate, Type, Usage — matched the emulator byte for byte, so AWS considered the certificate ACTIVE while serving exactly that window.

Emulator: the same step answers HTTP 200 but with $.Certificate.Status = 'INACTIVE'. Replay reports the single key $.Certificate.Status: value_mismatch (expected 'ACTIVE', got 'INACTIVE'); the status is the only diverging member of the response.

Hypothesis: the status is recomputed on every read by comparing the record's resolved window against SystemTime::now() on the emulator host (DescribeCertificate takes `now` for the read and asks the record for its status, which returns INACTIVE as soon as `now >= inactive_date`), and the window's closing bound is defaulted from the imported certificate's own NotAfterDate. A stored record therefore flips to INACTIVE purely because the emulator's clock has moved past a date that AWS served the record as ACTIVE with, rather than because any request or state change made the certificate inactive.

Why: a client that gates AS2 profile/agreement creation, certificate rotation or expiry monitoring on DescribeCertificate.Status sees an imported certificate as unusable the moment it reads it back — the import reports success and returns a CertificateId, but the very next read says the certificate is not active, so the client rotates or re-imports a certificate AWS would have accepted, or aborts the AS2 setup flow entirely.

Fix: the certificate record's status derivation in the transfer service's state (the Certificate status/window resolution that ImportCertificate's handler seeds via apply_window) and the status member DescribeCertificate's handler renders from it — the status a read reports must agree with the ACTIVE/INACTIVE verdict AWS gives for the window the same response serves, not be re-derived from the emulator host's wall clock against a bound defaulted out of the certificate material.

Traces: transfer-certificate-blob-preserved#task#2 (ImportCertificate then DescribeCertificate; DescribeCertificate answers 200 with Status=INACTIVE where the recording has Status=ACTIVE).

## Evidence
Fixture transfer-certificate-blob-preserved, step task#2, operation DescribeCertificate, service transfer.
Expected status 200, actual status 200.
Diverging key (the only one in the cluster): $.Certificate.Status: value_mismatch (expected 'ACTIVE', got 'INACTIVE').
All other members of $.Certificate (ActiveDate, InactiveDate, NotBeforeDate, NotAfterDate, Serial, Certificate, CertificateChain, Type, Usage, Description, Tags, Arn, CertificateId) matched, so the divergence is confined to the derived Status enum and not to the stored validity window the same response reports.
Model citation: DescribedCertificate.Status documentation (ACTIVE/INACTIVE decided by ActiveDate/InactiveDate, defaulting to the X509 NotBefore/NotAfter).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture transfer-certificate-blob-preserved: step task#1 calls transfer ImportCertificate with the PEM certificate material (and chain) the fixture carries; it answers 200 with a cert-<17 hex> CertificateId.
3. Step task#2 calls DescribeCertificate with that CertificateId.
4. Observe the response: HTTP 200, $.Certificate.Status = 'INACTIVE'. The recorded AWS response for the same step is HTTP 200 with $.Certificate.Status = 'ACTIVE', with identical ActiveDate/InactiveDate/NotBeforeDate/NotAfterDate values.
