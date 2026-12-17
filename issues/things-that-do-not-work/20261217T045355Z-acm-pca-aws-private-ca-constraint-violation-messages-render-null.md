Issue-Source: trace-sweep-divergence
Issue-Trace: acm-pca-create-ca-association-refusals
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-pca-create-ca-association-refusals acm-pca-describe-audit-report-id-length-bounds
Issue-Shape-Id: com.amazonaws.acmpca#ACMPrivateCA
Issue-Key: acm-pca|CreateCertificateAuthorityAssociation|4xx->4xx|$.message
Issue-Related: 20261217T045355Z-acm-pca-aws-private-ca-malformed-certificateauthorityarn-resourcearn-returns-resourcenotfoundexception.md
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: 5547f002e6ee2301eb3550b16cce41ea9ce5b220

# AWS Private CA: constraint-violation messages render null values and multi-error order wrongly

> _Note: this issue was identified against the code base at commit `5547f002e6ee2301eb3550b16cce41ea9ce5b220`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateAuthorityAssociation

## Description
The emulator builds AWS's standard 'N validation error[s] detected: ...' body itself, and gets two parts of that template wrong: how a null member is rendered, and the order in which several violations on one member are concatenated. Status (400) and error code match; only the message text diverges, so both causes live in the shared constraint-violation message builder.

Cause 1 of 2 — CreateCertificateAuthorityAssociation, null member rendering (fixture acm-pca-create-ca-association-refusals, step task#4).
AWS: recorded behavior only — this operation is not present in the checked-out acm-pca Smithy model, so the recording is the authority. Recorded response: HTTP 400 with message "1 validation error detected: Value at 'associatedResourceArn' failed to satisfy constraint: Member must not be null". Template anatomy: the fixed text is "<n> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must not be null"; the only variable parts are the count and the member name taken from the request shape. For a MISSING/null member AWS emits no value token after 'Value' — it is 'Value at' with no rendered value, unlike the 'Value <v> at' form used when an actual value violates a length/pattern/range constraint.
Emulator: HTTP 400 with message "1 validation error detected: Value null at 'associatedResourceArn' failed to satisfy constraint: Member must not be null" — it interpolates the literal word 'null' as the offending value.
Why: callers and test suites that assert on AWS's validation text (and log scrapers keyed to it) do not match; the message is also self-contradictory, reporting a value for a member that was not sent.
Fix: the shared validation-error message serializer — omit the value token entirely for a not-null violation.

Cause 2 of 2 — DescribeCertificateAuthorityAuditReport, multi-violation ordering (fixture acm-pca-describe-audit-report-id-length-bounds, step task#3; same cluster also covers task#4).
AWS: Smithy: DescribeCertificateAuthorityAuditReport.AuditReportId @length min 36 max 36 and @pattern ^[a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}$. When one member violates both, AWS reports them in one body, length constraint FIRST, pattern constraint SECOND, joined by '; ': "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36; Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}". Fixed text: the count, the 'Value at '<member>' failed to satisfy constraint: ' frame and the constraint clauses; variable parts: the member name, the limit (36) and the pattern, all taken from the model's constraints on that member.
Emulator: emits the same two clauses in the opposite order — pattern first, length second.
Why: the message is a documented, asserted-on part of the response; an ordering difference breaks equality assertions and golden-file comparisons even though the violations found are the same.
Fix: the shared validation-error message builder — emit a member's violations in AWS's fixed order (length before pattern) rather than in checker-registration order.

## Evidence
Replay of simparity-wire-aws-v1, 2 mismatch clusters, status 400 -> 400, diverging on $.message only (error code matched).
Cause 1 — acm-pca-create-ca-association-refusals#task#4, CreateCertificateAuthorityAssociation:
  expected: "1 validation error detected: Value at 'associatedResourceArn' failed to satisfy constraint: Member must not be null"
  actual:   "1 validation error detected: Value null at 'associatedResourceArn' failed to satisfy constraint: Member must not be null"
Cause 2 — acm-pca-describe-audit-report-id-length-bounds#task#3 (cluster also covers task#4), DescribeCertificateAuthorityAuditReport:
  expected: "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36; Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}"
  actual:   "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}; Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36"

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the acm-pca wire fixtures (replay_wire_corpus).
2. Call CreateCertificateAuthorityAssociation omitting associatedResourceArn; observe the message contains 'Value null at' where AWS writes 'Value at'.
3. Call DescribeCertificateAuthorityAuditReport with an AuditReportId that violates BOTH the length (>36) and the pattern constraint; observe the two constraint clauses are emitted pattern-first.
4. Expected in both cases: AWS's message text verbatim — no value token for a not-null violation, and length-before-pattern ordering for multiple violations on one member.
