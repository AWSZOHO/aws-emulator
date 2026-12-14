Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm.list-certificate-domain-validations-returns-options
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm.list-certificate-domain-validations-returns-options|_poll_until#6|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 6f55ce40acba2bb5afc0ac26156ed8d4570d228f

# ACM ListCertificateDomainValidations never publishes the DNS validation CNAME: DnsValidationChallenge.ResourceRecord is hard-coded absent, so the challenge never becomes observable (1 cause)

> _Note: this issue was identified against the code base at commit `6f55ce40acba2bb5afc0ac26156ed8d4570d228f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCertificateDomainValidations

## Description
Cause 1 of 1: ListCertificateDomainValidations reports a DNS-validated domain's challenge arm permanently empty — DnsValidationChallenge is emitted with no ResourceRecord, forever — so the CNAME challenge this operation exists to serve is never retrievable from it.

AWS: Smithy com.amazonaws.acm#ListCertificateDomainValidations doc: "You can use the results ... to retrieve the CNAME records required for DNS validation"; DomainValidationSummary{DomainName required, ActiveValidationConfiguration, RequestedValidationConfiguration} -> ValidationConfiguration{ValidationMethod, ValidationStatus, ValidationChallenge}; ValidationChallenge is a union whose DnsValidationChallenge member carries ResourceRecord, documented as "The CNAME record that ACM creates for DNS validation. Add this record to your DNS configuration to prove that you own or control the domain." ResourceRecord{Name, Type=CNAME, Value}. Recorded behavior: for a certificate requested with ValidationMethod=DNS the summary list has exactly one entry per covered name; the DNS arm is empty only for the brief span before ACM has created the record, and from then on DnsValidationChallenge.ResourceRecord carries the CNAME (Type 'CNAME', non-empty Name and Value — the same record DescribeCertificate publishes at DomainValidationOptions[*].ResourceRecord for that name), with ValidationMethod 'DNS' and ValidationStatus 'PENDING_VALIDATION' while the certificate is PENDING_VALIDATION. The check therefore polls the operation until the record lands rather than reading it once.

Emulator: the record NEVER lands. services/service-com-amazonaws-acm-certificatemanager/src/ops/list_certificate_domain_validations.rs builds the DNS arm as ValidationChallenge::DnsValidationChallenge(DnsValidationChallenge { resource_record: None }) unconditionally (see the validation_challenge() helper), deliberately deferring the CNAME to DescribeCertificate only. HTTP 200, DomainValidationSummaryList has the one expected entry with ValidationMethod/ValidationStatus set, but no structure anywhere under ValidationChallenge ever contains Name/Type/Value, so a client that waits for the challenge waits indefinitely (the check consumes its whole 60s poll budget and times out).

Why: a DNS-validation client that drives off this operation — the one the operation's own documentation points it at — can never obtain the CNAME to publish, so validation can never be completed through this path at all; it cannot distinguish "ACM has not minted the record yet" (a transient state it should keep polling through) from "this service will never hand one over", and any code that diffs the active versus requested configuration sees a challenge with no evidence in it.

Note on an apparently conflicting open issue: 20261211T115629Z-acm-certificate-and-domain-validation-projections-misreport-four.md (Cause 1, from the WIRE corpus) records the opposite-looking divergence — the emulator emitting a ResourceRecord where the recording shows DnsValidationChallenge: {}. That recording captures the pre-creation instant immediately after RequestCertificate; the requirement is the TRANSITION (empty until ACM creates the record, populated afterwards). The emulator has since settled on the permanently-empty end of that, which is the divergence filed here. Fixing one end by hard-coding the other does not satisfy both: the arm must start empty and become populated once the record exists.

Fix: the DomainValidationSummary/ValidationChallenge projection in services/service-com-amazonaws-acm-certificatemanager/src/ops/list_certificate_domain_validations.rs — populate the DNS arm's ResourceRecord from the certificate's stored per-domain validation record (the same source DescribeCertificate's DomainValidationOptions[*].ResourceRecord reads, crate::state::DomainValidationRecord::dns_challenge_record) once that record's creation has fallen due, keeping it absent only before then.

Traces: acm.list-certificate-domain-validations-returns-options.

## Evidence
Replay of simparity-behavioral-aws-v1: [mismatch] acm.list-certificate-domain-validations-returns-options — 'Check timed out after 60.0s'. The check requests a DNS-validated certificate for a fresh non-reserved domain, then polls acm.list_certificate_domain_validations(CertificateArn=<arn>) every 2s for up to 60s for exactly one summary whose ActiveValidationConfiguration/RequestedValidationConfiguration carries a ValidationChallenge containing a dict with {Name, Type, Value} (_find_resource_record); it then asserts Type == 'CNAME' and non-empty Name/Value and cross-checks DescribeCertificate Status/DomainValidationOptions[0].ValidationStatus == 'PENDING_VALIDATION'. The emulator answers HTTP 200 throughout with the summary present (DomainName, RequestedValidationConfiguration.ValidationMethod='DNS', ValidationStatus='PENDING_VALIDATION') but ValidationChallenge.DnsValidationChallenge never contains a ResourceRecord, so the predicate never holds and the poll exhausts its budget.
Source confirmation in the checkout: services/service-com-amazonaws-acm-certificatemanager/src/ops/list_certificate_domain_validations.rs lines ~392-413, fn validation_challenge(): the VALIDATION_METHOD_DNS arm returns DnsValidationChallenge { resource_record: None } with no state lookup at all, and its doc comment states the DNS arm 'is reported EMPTY'.
Smithy citations (com-amazonaws-acm-certificatemanager): ListCertificateDomainValidations doc '... and to retrieve the CNAME records required for DNS validation'; DnsValidationChallenge.ResourceRecord doc 'The CNAME record that ACM creates for DNS validation. Add this record to your DNS configuration to prove that you own or control the domain.'; ValidationChallenge union {EmailValidationChallenge, DnsValidationChallenge}; ValidationConfiguration{ValidationMethod, ValidationChallenge, ValidationStatus}; DomainValidationSummary{DomainName required, ActiveValidationConfiguration, RequestedValidationConfiguration}.

## Steps to Reproduce
1. Boot the emulator and point an acm client at it.
2. arn = acm.request_certificate(DomainName='<fresh-unique-label>.com', ValidationMethod='DNS')['CertificateArn'].
3. Poll acm.list_certificate_domain_validations(CertificateArn=arn) for up to 60s: DomainValidationSummaryList[0].RequestedValidationConfiguration.ValidationChallenge.DnsValidationChallenge stays {} on every read — no ResourceRecord with Name/Type='CNAME'/Value ever appears.
4. Contrast acm.describe_certificate(CertificateArn=arn)['Certificate']['DomainValidationOptions'][0]['ResourceRecord'], which the emulator does populate — the same record the DNS challenge arm must carry once ACM has created it.
5. Re-replay acm.list-certificate-domain-validations-returns-options.
