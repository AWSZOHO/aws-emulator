Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: artifact.report-document-url-expiry-is-signed
Issue-Shape-Id: com.amazonaws.artifact#Artifact
Issue-Key: artifact.report-document-url-expiry-is-signed|run#11|AssertionError|assert expires == str(_EXPECTED_EXPIRES_S), (
Issue-Finder-Service: com.amazonaws.artifact#Artifact
Issue-Trace-Services: com.amazonaws.artifact#Artifact
Issue-Commit: 010d2af7ae1110510c581d4d84df721f692c88cb

# artifact GetReport presigns the report document URL with X-Amz-Expires=900 instead of AWS Artifact's 899-second lifetime

> _Note: this issue was identified against the code base at commit `010d2af7ae1110510c581d4d84df721f692c88cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetReport

## Description
One cause (Cause 1 of 1): the SigV4 query-signed document URL `GetReport` returns carries the wrong signed lifetime in `X-Amz-Expires`.

AWS: recorded behavior only. The Smithy model (services/service-com-amazonaws-artifact-artifact/smithy-model/com-amazonaws-artifact-artifact.json, GetReport -> GetReportResponse$documentPresignedUrl, String, @length 1..10240, documented as "Presigned S3 url to access the report content") states nothing about the URL's lifetime, so the requirement comes from the recording: AWS Artifact answers GetReport with an S3 SigV4 query-string presigned GET whose `X-Amz-Expires` is the fixed value `899` (seconds), with `X-Amz-Algorithm=AWS4-HMAC-SHA256`, an `X-Amz-Date` of YYYYMMDDTHHMMSSZ form and an `X-Amz-Credential` scope ending `s3/aws4_request`. Because `X-Amz-Expires` is part of the signed canonical query string, the lifetime is not a client-editable field: the recording shows that the same URL with `X-Amz-Expires` raised by one second is refused HTTP 403 with S3's `<Code>SignatureDoesNotMatch</Code>` and the fixed `<Message>` text "The request signature we calculated does not match the signature you provided. Check your key and signing method." (no variable parts in that message), while the URL exactly as issued serves the document with HTTP 200, `Content-Type: application/pdf` and a body beginning with the `%PDF-` header. The 899 is a fixed property of the issued address, not a per-run value: it is the same integer on every GetReport, unlike the X-Amz-Date, X-Amz-Credential key id, X-Amz-Signature and host, which legitimately differ per run and per environment and are NOT part of this requirement.

Emulator: the presigned URL it announces carries `X-Amz-Expires=900`. The replayed check read the parameter straight off the `documentPresignedUrl` of a PUBLISHED/PASSTHROUGH report fetched with a termToken from GetTermForReport, and asserted it against the recorded value: "AssertionError: X-Amz-Expires is '900', expected 899 seconds". Every other checked property of the address (algorithm, date form, 5-part credential scope ending s3/aws4_request) was reached only after this assertion, so the expiry value is the sole evidenced divergence; the check aborted before its negative control (lifetime raised by one second must be refused 403 SignatureDoesNotMatch) and its positive control (the URL as issued serves the PDF) ran, and those remain unverified.

Why: a client that checks or reproduces the lifetime of an Artifact report URL — a test asserting the issued window, a caller that re-derives the signature to prove the address was not tampered with, or tooling that computes an expiry instant from X-Amz-Expires — reads a one-second-longer window than AWS issues, and any client-side re-signing over the canonical query string computes a signature over `900` that cannot match what AWS would have signed. The off-by-one also hides whether the lifetime is signed at all: with the wrong constant, a conformance check of the tamper refusal can neither pass nor be trusted.

Fix: the document-URL presigner in this service's state — `tokened_document_url` passes the service-wide `DOCUMENT_URL_TTL` into `presigned_document_url` as the signed lifetime for every report, term and export URL, so the constant is where the 899-vs-900 lifetime belongs; `GetReport`'s handler itself only calls `crate::state::report_document_url`. Whatever value is chosen must be the value that is SIGNED, so the tamper refusal above keeps holding.

Traces: artifact.report-document-url-expiry-is-signed (file services/service-com-amazonaws-artifact-artifact/src/state.rs lines 2316-2323, tokened_document_url -> DOCUMENT_URL_TTL; services/service-com-amazonaws-artifact-artifact/src/ops/get_report.rs lines 231-238, the handler's call to report_document_url).

## Evidence
Failing check: [mismatch] artifact.report-document-url-expiry-is-signed

  check_artifact_report_document_url_expiry_is_signed.py, line 54, in run
    assert expires == str(_EXPECTED_EXPIRES_S)
  AssertionError: X-Amz-Expires is '900', expected 899 seconds

Expected (recorded AWS behavior): documentPresignedUrl query carries X-Amz-Expires=899, signed into the SigV4 query string (X-Amz-Algorithm=AWS4-HMAC-SHA256, X-Amz-Credential scope .../<yyyymmdd>/<region>/s3/aws4_request); the same URL with X-Amz-Expires=900 is refused HTTP 403 <Code>SignatureDoesNotMatch</Code> <Message>The request signature we calculated does not match the signature you provided. Check your key and signing method.</Message>; the URL as issued answers 200 application/pdf with a %PDF- body.

Actual (emulator): documentPresignedUrl carries X-Amz-Expires=900.

Not evidenced because the check stopped at this assertion: the 403 SignatureDoesNotMatch refusal of a tampered lifetime and the 200/application/pdf positive control.

## Steps to Reproduce
1. Boot the emulator and point an `artifact` client at it.
2. ListReports (maxResults=100, paging on nextToken) and take the id of the first report with state=PUBLISHED, acceptanceType=PASSTHROUGH and uploadState absent or COMPLETE (id matches ^report-[a-zA-Z0-9]{16}$).
3. termToken = GetTermForReport(reportId=<that id>).termToken
4. url = GetReport(reportId=<that id>, termToken=<termToken>).documentPresignedUrl
5. Parse the query string of `url` and read X-Amz-Expires: the emulator returns '900'; AWS returns '899'.
6. Then confirm the lifetime is signed: replace only the X-Amz-Expires value with 900+1 by string surgery and GET the URL — AWS answers HTTP 403 with Code SignatureDoesNotMatch and the fixed bad-signature Message; GET the URL exactly as issued — AWS answers 200, Content-Type application/pdf, body starting %PDF-.
