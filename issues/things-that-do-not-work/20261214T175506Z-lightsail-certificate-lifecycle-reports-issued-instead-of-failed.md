Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-certificate-alternative-name-count-limit
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-certificate-alternative-name-count-limit lightsail-certificate-lifecycle lightsail-certificate-wildcard-alternative-name
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetCertificates|2xx->2xx|$.certificates[*].certificateDetail.requestFailureReason
Issue-Key: lightsail|GetCertificates|2xx->2xx|$.certificates[*].certificateDetail.status
Issue-Key: lightsail|GetCertificates|2xx->2xx|$.certificates[*].certificateDetail
Issue-Key: lightsail|CreateCertificate|4xx->4xx|$.code
Issue-Key: lightsail|CreateCertificate|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 15e6471434512a63e44f165f14628b478834bc18

# lightsail certificate lifecycle reports ISSUED instead of FAILED, drops certificateDetail and misnames the duplicate-name refusal

> _Note: this issue was identified against the code base at commit `15e6471434512a63e44f165f14628b478834bc18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCertificates

## Description
Three net-new wire divergences in the lightsail certificate surface: the validation state machine never reaches the terminal state AWS reaches, the detail projection is dropped, and the duplicate-name refusal is authored by the emulator. No open issue carries the replay key for these clusters (the certificate refusal text issues 20261209T131143Z-lightsail-8-refusals-carry-the-wrong-message-text.md and 20261211T084212Z-lightsail-validation-refusals-carry-emulator-authored-messages-and.md cover other operations' messages). There are 3 causes and all 3 must be closed.

Cause 1 of 3: a newly requested certificate is reported ISSUED with an empty requestFailureReason instead of reaching the terminal FAILED state.
AWS: Smithy: Certificate.status targets the CertificateStatus enum and Certificate.requestFailureReason targets RequestFailureReason, documented as "The validation failure reason, if any" with ADDITIONAL_VERIFICATION_REQUIRED meaning "Lightsail requires additional information to process this certificate request. This can happen as a fraud-protection measure". The recordings show that a certificate requested for a domain Lightsail will not validate settles at status FAILED with requestFailureReason ADDITIONAL_VERIFICATION_REQUIRED, and its domainValidationRecords carry validationStatus FAILED / PENDING_VALIDATION per name.
Emulator: immediately settles every requested certificate at status ISSUED and leaves requestFailureReason as an empty string, with no path to FAILED.
Why: a client that polls GetCertificates and branches on status concludes the certificate is usable and attaches it to a distribution or load balancer, when AWS would have told it the request failed and why; requestFailureReason, the only member that explains the failure, is never populated.
Fix: the certificate state machine in lightsail state (CreateCertificate -> validation outcome) and the Certificate projection used by GetCertificates - model the terminal FAILED outcome and set requestFailureReason, leaving it absent rather than "" when there is no failure.
Traces: lightsail-certificate-alternative-name-count-limit#task#4, lightsail-certificate-lifecycle#task#2, lightsail-certificate-wildcard-alternative-name#task#2 (status 200 vs 200).

Cause 2 of 3: GetCertificates omits certificateDetail where AWS returns the full detail object.
AWS: Smithy: GetCertificates input includeCertificateDetails (IncludeCertificateDetails, default false) and output certificates: CertificateSummaryList; CertificateSummary.certificateDetail targets Certificate, and the Certificate doc states "To get a summary of a certificate, use the GetCertificates action and omit includeCertificateDetails from your request" - i.e. when details ARE requested the member must be present. The recording for this step carries a populated certificateDetail (arn, createdAt, domainName, domainValidationRecords, eligibleToRenew, inUseResourceCount, issuerCA, keyAlgorithm, name, requestFailureReason, status, subjectAlternativeNames, supportCode, tags).
Emulator: returns the certificate summary with certificateDetail absent (null) for this request form.
Why: a client that asked for details and reads certificateDetail.status / .domainValidationRecords gets nothing to read and either crashes on the missing member or treats the certificate as having no validation records at all.
Fix: the GetCertificates handler / its read projection in the lightsail crate - honour includeCertificateDetails and serialize the Certificate detail for every returned summary.
Traces: lightsail-certificate-lifecycle#task#3 (status 200 vs 200, $.certificates[0].certificateDetail).

Cause 3 of 3: CreateCertificate's duplicate-name refusal carries the error code NameExists and emulator-authored message text.
AWS: Smithy: CreateCertificate models InvalidInputException (client, HTTP 400). The recorded refusal is HTTP 400 with code InvalidInputException and the message "The resource <certificateName> already exist" - fixed text "The resource " / " already exist", with the certificate name taken verbatim from the request.
Emulator: answers HTTP 400 but with code "NameExists" and the message "Some names are already in use: <certificateName>", text the emulator authors itself.
Why: a client that retries or branches on the error code sees an unmodeled code that no AWS SDK maps to InvalidInputException, so the SDK surfaces it as an unknown error instead of the modeled exception, and any message-matching assertion fails.
Fix: the CreateCertificate handler's validation in the lightsail crate - raise the modeled InvalidInputException with AWS's duplicate-name wording.
Traces: lightsail-certificate-lifecycle#task#4 (status 400 vs 400, $.code, $.message).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 561 steps, 105 mismatched).

Cause 1 - lightsail-certificate-alternative-name-count-limit#task#4, GetCertificates, expected 200 / actual 200 (cluster also covers lightsail-certificate-lifecycle#task#2 and lightsail-certificate-wildcard-alternative-name#task#2):
  $.certificates[0].certificateDetail.status: value_mismatch (expected 'FAILED', got 'ISSUED')
  $.certificates[0].certificateDetail.requestFailureReason: value_mismatch (expected 'ADDITIONAL_VERIFICATION_REQUIRED', got '')

Cause 2 - lightsail-certificate-lifecycle#task#3, GetCertificates, expected 200 / actual 200:
  $.certificates[0].certificateDetail: missing (expected the full Certificate object - arn, createdAt, domainName, domainValidationRecords [{dnsRecordCreationState, domainName, validationStatus FAILED}, {... PENDING_VALIDATION}], eligibleToRenew 'INELIGIBLE', inUseResourceCount 0, issuerCA 'Amazon', keyAlgorithm 'RSA-2048', name, requestFailureReason 'ADDITIONAL_VERIFICATION_REQUIRED', status 'FAILED', subjectAlternativeNames, supportCode, tags - got None)

Cause 3 - lightsail-certificate-lifecycle#task#4, CreateCertificate, expected 400 / actual 400:
  $.code: value_mismatch (expected 'InvalidInputException', got 'NameExists')
  $.message: value_mismatch (expected 'The resource sim2real-probe-ls-cert-9117cf75 already exist', got 'Some names are already in use: sim2real-probe-ls-cert-9117cf75')

In cause 3 the fixed text is "The resource " + " already exist"; the certificate name is the value taken from the request (the recorded 'sim2real-probe-ls-cert-9117cf75' is one run's value, not part of the template). Likewise in causes 1 and 2 the arns, names, uuids and timestamps are per-run; the requirements are the terminal status FAILED, the requestFailureReason value, and the presence of certificateDetail.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a Lightsail client at it.
2. CreateCertificate with a certificateName and a domainName plus a subjectAlternativeName (e.g. a www. form of the domain).
3. GetCertificates with includeCertificateDetails=true -> certificates[0].certificateDetail.status is 'ISSUED' with requestFailureReason '' instead of AWS's terminal 'FAILED' / 'ADDITIONAL_VERIFICATION_REQUIRED', and the per-name domainValidationRecords validationStatus values are not reproduced.
4. Repeat GetCertificates in the filtered/named form used by lightsail-certificate-lifecycle task#3 -> certificateDetail comes back absent entirely even though details were requested.
5. CreateCertificate again with the SAME certificateName -> HTTP 400 with code 'NameExists' and message 'Some names are already in use: <name>' instead of code 'InvalidInputException' and message 'The resource <name> already exist'.
6. Equivalently, replay fixtures lightsail-certificate-alternative-name-count-limit (task#4) and lightsail-certificate-lifecycle (task#3, task#4).
