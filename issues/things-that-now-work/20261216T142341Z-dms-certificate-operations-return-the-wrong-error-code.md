Issue-Source: trace-sweep-divergence
Issue-Trace: event-subscription-certificate-and-account-reads
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: event-subscription-certificate-and-account-reads
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|ImportCertificate|4xx->4xx|$.__type
Issue-Key: dms|ImportCertificate|4xx->4xx|$.message
Issue-Key: dms|DeleteCertificate|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: 6bc743e2757a0acf813966ea33be8506b1eeb305

# dms certificate operations return the wrong error code and message text

> _Note: this issue was identified against the code base at commit `6bc743e2757a0acf813966ea33be8506b1eeb305`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportCertificate

## Description
Two net-new causes in the dms certificate surface (ImportCertificate, DeleteCertificate): both reach the right HTTP status (400) but serialize an error whose `__type` and/or `message` is not the one AWS DMS produces for that error class. A client that routes on the error code, or that surfaces/matches the message, sees a different failure than AWS gives it.

Cause 1 of 2: ImportCertificate called with neither CertificatePem nor CertificateWallet is rejected as a malformed certificate instead of as a missing parameter.
  AWS: recorded behavior only — the Smithy model (ImportCertificate: input CertificateIdentifier required; optional CertificatePem (SecretString, sensitive) and CertificateWallet (blob); modeled errors InvalidCertificateFault, KMSKeyNotAccessibleFault, ResourceAlreadyExistsFault, ResourceQuotaExceededFault; protocol awsJson1_1) does not model this precondition and does not define InvalidParameterValueException at all. The recorded response is HTTP 400 with `__type` "InvalidParameterValueException" and message "Please provide a value for either for CertificatePem or for CertificateWallet." That message is entirely fixed text — it interpolates nothing from the request or state, so it is reproduced verbatim (including the "either for ... or for ..." phrasing, which is AWS's own wording).
  Emulator: HTTP 400 with `__type` "InvalidCertificateFault" and message "The certificate provided is not a PEM-encoded X.509 certificate." i.e. it runs PEM content validation on an absent/empty CertificatePem and reports a bad certificate rather than first checking that at least one certificate source was supplied.
  Why: a client that branches on InvalidParameterValueException (an argument-validation failure it can fix by filling the field) instead catches InvalidCertificateFault, which says the bytes it sent are not a valid certificate — so it retries with re-encoded material, or reports a corrupt-certificate error to the user, for a request that simply omitted a required-in-practice member. Error-code-based retry/classification logic diverges.
  Fix: ImportCertificate's input validation in the dms handler — order the checks so the "at least one of CertificatePem / CertificateWallet present" precondition is evaluated before any PEM decoding, and have it raise the InvalidParameterValueException shape with AWS's fixed message rather than InvalidCertificateFault.
  Traces: event-subscription-certificate-and-account-reads#task#13 ($.__type: expected 'InvalidParameterValueException', got 'InvalidCertificateFault'; $.message: expected 'Please provide a value for either for CertificatePem or for CertificateWallet.', got 'The certificate provided is not a PEM-encoded X.509 certificate.').

Cause 2 of 2: DeleteCertificate's not-found message drops the word "for" before the ARN.
  AWS: recorded behavior only for the exact wording — the model gives DeleteCertificate (input CertificateArn, required) the errors InvalidResourceStateFault and ResourceNotFoundFault (client, HTTP 400, "The resource could not be found."), but not the message template. The recorded response is HTTP 400, `__type` ResourceNotFoundFault, message of the form "Certificate for <CertificateArn> not found." — the fixed text is "Certificate for " ... " not found." and the single variable part is the CertificateArn taken from the request (the recording's arn:aws:dms:us-west-2:000000000000:cert:KB77G5OPC8TZLXFVX2V468U9TN is one run's value filling that slot, not part of the template).
  Emulator: same status and same `__type`, but the message is "Certificate <CertificateArn> not found." — the fixed preposition "for" is missing from the template.
  Why: the error message is part of the contract. A client, test assertion or log scraper matching AWS's message text does not match the emulator's, and an operator reading emulator output sees wording AWS never emits.
  Fix: the message template used when DeleteCertificate raises ResourceNotFoundFault, in that operation's handler/error construction in the dms service — the ARN interpolation is already correct, only the fixed text needs to read "Certificate for {arn} not found."
  Traces: event-subscription-certificate-and-account-reads#task#16 ($.message: expected 'Certificate for <arn> not found.', got 'Certificate <arn> not found.').

Neither cause is covered by an existing open issue: the open dms issues cover DescribeConnections/DescribeEndpointSettings stubs, the stale static catalog describes (20261213T045949Z-dms-static-catalog-describes-stale-contents-for-endpoint.md), DescribeEventCategories' SourceType validation code (20261213T045949Z-dms-describeeventcategories-refuses-an-invalid-sourcetype-with-validationexception.md) and two cloudformation__dms resource-propagation issues — none touch the certificate operations.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 445 steps, 266 passed).

Cause 1 — fixture event-subscription-certificate-and-account-reads, step task#13, operation ImportCertificate, verdict mismatch, expected_status 400 / actual_status 400:
  $.__type:   expected 'InvalidParameterValueException', got 'InvalidCertificateFault'
  $.message:  expected 'Please provide a value for either for CertificatePem or for CertificateWallet.', got 'The certificate provided is not a PEM-encoded X.509 certificate.'

Cause 2 — fixture event-subscription-certificate-and-account-reads, step task#16, operation DeleteCertificate, verdict mismatch, expected_status 400 / actual_status 400:
  $.message:  expected 'Certificate for arn:aws:dms:us-west-2:000000000000:cert:KB77G5OPC8TZLXFVX2V468U9TN not found.', got 'Certificate arn:aws:dms:us-west-2:000000000000:cert:KB77G5OPC8TZLXFVX2V468U9TN not found.' (the ARN is the request's CertificateArn; the divergence is the missing fixed word "for")
  $.__type matched (ResourceNotFoundFault), so only the message template is wrong.

Smithy citations: ImportCertificate input {CertificateIdentifier required, CertificatePem, CertificateWallet, Tags, KmsKeyId}, errors InvalidCertificateFault|KMSKeyNotAccessibleFault|ResourceAlreadyExistsFault|ResourceQuotaExceededFault; DeleteCertificate input {CertificateArn required}, errors InvalidResourceStateFault|ResourceNotFoundFault; InvalidCertificateFault doc "The certificate was not valid."; ResourceNotFoundFault doc "The resource could not be found."; no InvalidParameterValueException shape exists in the dms model (awsJson1_1, API version 2016-01-01).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture event-subscription-certificate-and-account-reads step task#13 — POST an awsJson1_1 ImportCertificate request (X-Amz-Target AmazonDMSv20160101.ImportCertificate) carrying a CertificateIdentifier but no usable CertificatePem and no CertificateWallet. Observe the 400 body: `__type` is InvalidCertificateFault with message "The certificate provided is not a PEM-encoded X.509 certificate." instead of `__type` InvalidParameterValueException with message "Please provide a value for either for CertificatePem or for CertificateWallet."
4. Cause 2: replay the same fixture's step task#16 — call DeleteCertificate with a CertificateArn that does not exist in emulator state. Observe the 400 ResourceNotFoundFault body's message "Certificate <arn> not found." instead of "Certificate for <arn> not found."
5. Re-replay both steps after the fix; both must match status, `__type` and message.
