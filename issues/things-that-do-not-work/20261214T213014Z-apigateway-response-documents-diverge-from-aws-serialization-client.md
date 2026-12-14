Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-client-certificate-tag-refusals
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-client-certificate-tag-refusals apigateway-get-client-certificates-errors apigateway-import-rest-api-root-extensions-reflected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|GenerateClientCertificate|2xx->2xx|$.pemEncodedCertificate
Issue-Key: apigateway|GetClientCertificate|2xx->2xx|$.pemEncodedCertificate
Issue-Key: apigateway|ImportRestApi|2xx->2xx|$.policy
Issue-Key: apigateway|GetRestApi|2xx->2xx|$.policy
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: b9caccbfe8bc54d93fa5abe051b172b7d4582f06

# apigateway response documents diverge from AWS serialization: client-certificate PEM and REST API policy (4 causes)

> _Note: this issue was identified against the code base at commit `b9caccbfe8bc54d93fa5abe051b172b7d4582f06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GenerateClientCertificate

## Description
Four net-new wire divergences in the API Gateway control plane, in two root causes: the client-certificate PEM document is not shaped like the one AWS mints, and the REST API resource-policy string is not escaped the way AWS escapes it. All four clusters are reported by the replay with no owning issue and no blocking stub.

Cause 1 of 4 — GenerateClientCertificate returns a PEM that is not a freshly minted certificate (fixture apigateway-client-certificate-tag-refusals, step task#3).
AWS: Smithy — GenerateClientCertificate is POST /clientcertificates -> 201 ClientCertificate {clientCertificateId, description, pemEncodedCertificate (String), createdDate, expirationDate, tags}. Recorded behavior only: API Gateway mints a NEW X.509 certificate per client certificate, so pemEncodedCertificate is a distinct document for every clientCertificateId — a distinct serial number and subject, and a validity window anchored on the certificate's own createdDate/expirationDate (the two timestamps the same response returns). The fixed parts of the value are the PEM framing (-----BEGIN CERTIFICATE----- / -----END CERTIFICATE----- and the CRLF delimiter); the base64 body is per-certificate and is never a literal requirement.
Emulator: the response body carries a constant certificate document. The same serial (04:0e:51:20:13:68:6c:e9:a4:ea:d0:7c:3c:ee:a9:b1:25:24:aa:84), the same subject (CN=q2dn65) and the same literal validity window (notBefore 2026-12-14T00:00:00Z, notAfter 2027-12-14T00:00:00Z — both exactly midnight, unrelated to the certificate's createdDate) are served here and were served in a different recorded run of the same build family (the open behavioral issue 20261212T102503Z-apigateway-cloudformation-2-net-new-causes-a-client quotes the identical body prefix 'MIICrjCCAZag…'). The replay flags the value as not matching the shape the recording requires.
Hypothesis: the client-certificate generator returns a certificate baked into the build instead of generating one per GenerateClientCertificate call and deriving its validity from createdDate/expirationDate.
Why: pemEncodedCertificate is the trust anchor a backend installs to verify that requests came from API Gateway. With one constant certificate for every client certificate, two distinct client certificates are indistinguishable at the backend, rotating a client certificate changes nothing a backend can observe, and the hard-coded validity window expires on a fixed calendar date regardless of when the certificate was created.
Fix: the API Gateway client-certificate generator/serializer behind GenerateClientCertificate, GetClientCertificate and GetClientCertificates. Note this is NOT the already-open LF-vs-CRLF defect in 20261212T102503Z-apigateway-cloudformation-2-net-new-causes-a-client — the delimiter is now CRLF; the remaining divergence is that the document itself is a constant.
Traces: apigateway-client-certificate-tag-refusals#task#3

Cause 2 of 4 — GetClientCertificate reads back the same constant PEM (fixture apigateway-client-certificate-tag-refusals, step task#4; also apigateway-get-client-certificates-errors#task#2).
AWS: Smithy — GetClientCertificate is GET /clientcertificates/{clientCertificateId} -> 200 ClientCertificate, i.e. the read must return the certificate that was minted for that id.
Emulator: the read serves the same constant document described in Cause 1, so the read path reproduces the defect independently of the create path.
Why: a client that re-reads its certificate to pin or install it gets the shared constant rather than its own certificate.
Fix: same component as Cause 1, read path included (GetClientCertificate / GetClientCertificates serializer).
Traces: apigateway-client-certificate-tag-refusals#task#4, apigateway-get-client-certificates-errors#task#2

Cause 3 of 4 — ImportRestApi returns the resource policy with unescaped forward slashes (fixture apigateway-import-rest-api-root-extensions-reflected, step task#1).
AWS: Smithy — ImportRestApi is POST /restapis?mode=import -> 201 RestApi with member policy (String). Recorded behavior only: the policy a REST API carries is returned as a JSON *string* in which every forward slash is escaped as \/ — the recording's Resource value ends '...:<api-id>\/*'. The fixed part of the requirement is the escaping convention; the account id, region and API id inside the ARN come from the request and from state.
Emulator: the policy string is emitted with bare '/' ('...:<api-id>/*'), so the value is not byte-identical to the document AWS returns.
Why: the policy is round-tripped by clients that compare, diff or hash the stored document against what the service returns (CloudFormation drift detection and 'did my policy change?' checks both do this). An unescaped slash makes every such comparison report a difference where AWS reports none, even though a JSON parse of either string yields the same policy.
Fix: the RestApi serializer's rendering of the policy member (the string-escaping step that embeds the policy document), applied to every RestApi-returning operation.
Traces: apigateway-import-rest-api-root-extensions-reflected#task#1

Cause 4 of 4 — GetRestApi returns the same unescaped policy (fixture apigateway-import-rest-api-root-extensions-reflected, step task#2).
AWS: Smithy — GetRestApi is GET /restapis/{restApiId} -> 200 RestApi with member policy (String); the read returns the policy with \/-escaped slashes, exactly as the import response did.
Emulator: bare '/' again, so the divergence is present on the read path too.
Why: as Cause 3 — the read is the path clients actually diff against.
Fix: same serializer as Cause 3.
Traces: apigateway-import-rest-api-root-extensions-reflected#task#2

## Evidence
Cause 1 — apigateway-client-certificate-tag-refusals#task#3, GenerateClientCertificate, status 201 (expected 201):
  $.pemEncodedCertificate: value_mismatch (expected '<shaped-not-asserted>', got '-----BEGIN CERTIFICATE-----\r\nMIICrjCCAZagAwIBAgIUBA5RIBNobOmk6tB8PO6psSUkqoQwDQYJKoZIhvcNAQEL…-----END CERTIFICATE-----\r\n')
The PEM framing and CRLF delimiter are right; the document is the fixed certificate (serial 04:0e:51:20:13:68:6c:e9:a4:ea:d0:7c:3c:ee:a9:b1:25:24:aa:84, CN=q2dn65, validity 2026-12-14T00:00:00Z..2027-12-14T00:00:00Z) that an unrelated recorded run of this emulator also returned.

Cause 2 — apigateway-client-certificate-tag-refusals#task#4 (and apigateway-get-client-certificates-errors#task#2), GetClientCertificate, status 200 (expected 200): identical $.pemEncodedCertificate value_mismatch on the read.

Cause 3 — apigateway-import-rest-api-root-extensions-reflected#task#1, ImportRestApi, status 201 (expected 201):
  $.policy: value_mismatch (expected '<shaped-not-asserted>', got '{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Principal":"*","Action":"execute-api:Invoke","Resource":"arn:aws:execute-api:us-west-2:000000000000:s5tqw71qi2/*"}]}')

Cause 4 — apigateway-import-rest-api-root-extensions-reflected#task#2, GetRestApi, status 200 (expected 200):
  $.policy: value_mismatch
    expected: …\"Resource\":\"arn:aws:execute-api:us-west-2:000000000000:s5tqw71qi2\/*\"…
    got:      …\"Resource\":\"arn:aws:execute-api:us-west-2:000000000000:s5tqw71qi2/*\"…
The only difference is the escaping of the forward slash before '*'. The region, account id and API id shown are this run's values, not requirements.

## Steps to Reproduce
Causes 1-2:
1. GenerateClientCertificate(description=<any>) and note clientCertificateId and pemEncodedCertificate.
2. GenerateClientCertificate a second time (or in a second fixture/run) and compare the two pemEncodedCertificate values: AWS returns two different certificates, each with its own serial/subject and a validity window matching its own createdDate/expirationDate; the emulator returns the identical constant document for both.
3. GetClientCertificate(clientCertificateId=<either id>) — the read returns the same constant document.

Causes 3-4:
1. ImportRestApi with an OpenAPI body carrying an x-amazon-apigateway-policy root extension (a Deny statement on execute-api:Invoke for arn:aws:execute-api:<region>:<account>:<api-id>/*).
2. Inspect the 201 body's policy member: AWS's string escapes the slash as '<api-id>\/*'; the emulator emits '<api-id>/*'.
3. GetRestApi(restApiId=<the imported id>) and inspect policy again — same divergence on the read path.
