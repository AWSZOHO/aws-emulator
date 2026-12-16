Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-stage-method-settings-duplicate-spelling
Issue-Step: teardown#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-stage-method-settings-duplicate-spelling apigateway-authorizer-cognito-test-invoke apigateway-client-certificate-tag-refusals apigateway-get-client-certificates-errors
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|DeleteRestApi|4xx->2xx|status
Issue-Key: apigateway|TestInvokeAuthorizer|2xx->2xx|$.log
Issue-Key: apigateway|GenerateClientCertificate|2xx->2xx|$.pemEncodedCertificate
Issue-Key: apigateway|GetClientCertificate|2xx->2xx|$.pemEncodedCertificate
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: d48f5c6a6fe8031fa35b084aa00c5a8cf389fc9c

# apigateway: 4 net-new causes — a delete of a missing REST API is accepted 202, the authorizer refusal log and generated client-certificate material are emulator-composed

> _Note: this issue was identified against the code base at commit `d48f5c6a6fe8031fa35b084aa00c5a8cf389fc9c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteRestApi

## Description
Four net-new causes on the apigateway (REST, com.amazonaws.apigateway#BackplaneControlService) surface, all four reported by this replay with stub_path "" and owned_by []. ALL FOUR must be closed before this issue is submitted.

Cause 1 of 4: DeleteRestApi accepts (202) the delete of a REST API that no longer exists, where AWS refuses it 404 NotFoundException (fixture apigateway-stage-method-settings-duplicate-spelling, step teardown#12).
AWS: Smithy apigateway DeleteRestApi — DELETE /restapis/{restApiId} (restApiId @httpLabel required), success code 202, output Unit; modeled errors BadRequestException 400, ConflictException 409, NotFoundException 404, TooManyRequestsException 429, UnauthorizedException 401. A restApiId that names no API of the account is NotFoundException/404; the recording for this step shows exactly that — the teardown's DELETE is answered 404, i.e. at that point the account holds no API under that id. The message for this refusal class is the one the same corpus records for the same lookup on GetRestApi (apigateway-http-origin-header-on-signed-requests#task#1): fixed text "Invalid API identifier specified " followed by "<accountId>:<restApiId>" taken from the serving account and the request's path label, with response header x-amzn-ErrorType: NotFoundException. No literal account id or api id from any one run is part of the requirement.
Emulator: answers 202 Accepted with an empty body — it admits the delete instead of refusing it, so its store still holds a RestApi record under an id for which AWS holds none at this point in the fixture. The handler itself does carry the correct refusal (services/service-com-amazonaws-apigateway-backplanecontrolservice/src/ops/delete_rest_api.rs lines 171-176 return NotFoundException with crate::state::no_such_rest_api, whose wording already matches AWS), so the fault is that the record is still present when this delete arrives — the api's lifetime in this emulator's state outlives the lifetime AWS gives it for this scenario (see also accept_rest_api_delete / rest_api_referenceable, which keep an accepted delete referenceable for a write span).
Why: 202-vs-404 is a success/failure class flip on the one call a client uses to establish that a REST API is gone. A cleanup or reconciliation loop that treats 404 as "already deleted" and 202 as "I deleted it" records the wrong outcome; a test asserting that a second delete (or a delete of an api removed earlier in the scenario) is refused passes against AWS and fails against the emulator, and the emulator carries on serving reads for an api AWS reports as nonexistent.
Fix: the DeleteRestApi handler's existence check together with the RestApi record's lifetime in the service state (ops/delete_rest_api.rs around lines 168-216 and the accept_rest_api_delete / *_referenceable helpers in src/state.rs) — the id resolved by this delete must name no record at this point, so the already-correct NotFoundException branch is the one that answers.
Traces: apigateway-stage-method-settings-duplicate-spelling#teardown#12 (DeleteRestApi, expected 404, got 202).

Cause 2 of 4: TestInvokeAuthorizer's execution log on the REFUSAL path is the emulator's own narration and omits what AWS reports about the rejected identity (fixture apigateway-authorizer-cognito-test-invoke, step task#10).
AWS: Smithy apigateway TestInvokeAuthorizer — POST /restapis/{restApiId}/authorizers/{authorizerId}, success code 200, output TestInvokeAuthorizerResponse{clientStatus, log, latency, principalId, policy, authorization, claims}; `log` is documented as "The API Gateway execution log for the test authorizer request". The model does not state the log's text, so this is RECORDED BEHAVIOR ONLY: the recording asserts the SHAPE of the log AWS emits for a COGNITO_USER_POOLS simulation whose presented identity token is NOT accepted — its line sequence and each line's fixed wording — with the per-run values inside it (request id, the "<Day Mon dd HH:MM:SS UTC yyyy> :" stamps, interpolated path/header values) not asserted. That per-run tolerance is demonstrated twice inside this same replay: step task#9 of this very fixture returned a log that PASSED the same check (its only diverging keys were $.claims.*), and TestInvokeMethod at apigateway-resource-method-integration-full-lifecycle#task#23 also passed its $.log check. So the divergence is in the FIXED content of the refusal path's log, not in a timestamp or a request id. Hypothesis: AWS's log for a user-pool authorizer that rejects a token names the verification outcome for that token before the UNAUTHORIZED gateway response line, which is precisely the line class this emulator deliberately withholds.
Emulator: answers 200 and composes the log in ops/test_invoke_authorizer.rs: "Execution log for request <id>"; "Starting execution for request: <id>"; "Authorizer: <authorizerId>, type: COGNITO_USER_POOLS, identity source: <identitySource>" (line builder at lines 330-336); the sibling TestInvokeMethod's method-request narration "Method request path: <path>" / "Method request query string: {}" / "Method request headers: {Authorization=[TRUNCATED]}" / "Method request body before transformations: " (lines 337-361); then on refusal only "Unauthorized request: <id>" and "Gateway response type: UNAUTHORIZED with status code: 401" (lines 486-505). The handler's own comment at lines 486-490 states the design: "what was wrong with the value it presented is about that value and reaches no log" — so the rejection reason is omitted by construction.
Why: the execution log is the only diagnostic a developer gets back from a test invoke; it is what consoles render and what tooling greps to decide which step of the authorizer walk happened and why a token was refused. A refusal log that narrates method-request steps this operation does not even model (it binds no resourceId and no httpMethod) while omitting the line AWS emits about the rejected token tells a developer the wrong story about why the authorizer said no.
Fix: the refusal branch of the TestInvokeAuthorizer execution-log builder (ops/test_invoke_authorizer.rs lines 330-361 for the header/method-request lines and 486-505 for the refusal lines) together with the shared crate::service::invoke::stage_logs helpers it reuses — the refusal path must emit AWS's line set and wording for a user-pool authorizer that does not accept the presented token.
Traces: apigateway-authorizer-cognito-test-invoke#task#10 (TestInvokeAuthorizer, 200 vs 200, key $.log).

Cause 3 of 4: GenerateClientCertificate's 201 body carries a certificate of a different class from the one AWS issues (fixture apigateway-client-certificate-tag-refusals, step task#3).
AWS: Smithy apigateway GenerateClientCertificate — POST /clientcertificates, success code 201, output ClientCertificate{clientCertificateId, description, pemEncodedCertificate, createdDate, expirationDate, tags}; `pemEncodedCertificate` is "The PEM-encoded public key of the client certificate, which can be used to configure certificate authentication in the integration endpoint" (errors BadRequestException 400, ConflictException 409, LimitExceededException 429, TooManyRequestsException 429, UnauthorizedException 401). The model does not state the certificate's contents, so this is RECORDED BEHAVIOR ONLY: the recording asserts the SHAPE/class of the PEM API Gateway returns for a generated client certificate — the key material itself is per-run and is not asserted, which is why no literal certificate from any one run is the requirement. The emulator's material fails that class check.
Emulator: answers 201 with a PEM it mints itself (crate::state::mint_client_certificate_pem, services/service-com-amazonaws-apigateway-backplanecontrolservice/src/state/client_certificates.rs lines 101-118): a self-signed X.509 certificate over a freshly generated RSA-2048 key, whose subject AND issuer distinguished name is just CN=<clientCertificateId> (line 111), with no subject alternative name and no extensions, a drawn 20-octet serial, notBefore/notAfter equal to the record's createdDate/createdDate+365d to the second, wrapped by the module's own PEM encoder with CRLF line terminators (PEM_LINE_ENDING, encode_pem). The replay grades $.pemEncodedCertificate value_mismatch against the recorded class. Hypothesis for which attribute is the mismatch: the subject/issuer DN (AWS does not name the record's own id as the only CN of a certificate it issues) and/or the "\r\n" line terminators, where AWS's PEM members are LF-terminated; a fixer should diff the emulator's PEM against the fixture's recorded certificate attribute by attribute (subject, issuer, extensions, line terminator) rather than against its bytes.
Why: this PEM is the artifact a developer installs on the integration backend to authenticate API Gateway traffic. A certificate whose DN, extension set or encoding is of a different class than AWS's breaks backend trust-store configuration and any client that parses the member and asserts the certificate's subject, so a stage configured against the emulator cannot be configured the same way against AWS.
Fix: the client-certificate material builder in src/state/client_certificates.rs (mint_client_certificate_pem, lines 101-118, and the encode_pem / PEM_LINE_ENDING container it uses) — the issued certificate's naming and PEM container must match the class API Gateway issues.
Traces: apigateway-client-certificate-tag-refusals#task#3 (GenerateClientCertificate, 201 vs 201, key $.pemEncodedCertificate).

Cause 4 of 4: GetClientCertificate reports the same off-class certificate material on the read path (fixture apigateway-client-certificate-tag-refusals, step task#4; the same cluster also covers apigateway-get-client-certificates-errors#task#2).
AWS: Smithy apigateway GetClientCertificate — GET /clientcertificates/{clientCertificateId} (clientCertificateId @httpLabel required), success code 200, output ClientCertificate (same members as Cause 3); errors BadRequestException 400, NotFoundException 404, TooManyRequestsException 429, UnauthorizedException 401. Recorded behavior only, exactly as in Cause 3: the read reports the certificate AWS issued for the record, of the class the recording holds.
Emulator: answers 200 and echoes the stored pem_encoded_certificate minted in Cause 3 (ClientCertificateEntry.pem_encoded_certificate, src/state/client_certificates.rs; the read path in ops/get_client_certificate.rs renders it through client_certificate_body), so the read publishes the same off-class material — the replay reports $.pemEncodedCertificate value_mismatch on a second, independent fixture as well.
Why: the read path is where a backend operator or an automation actually fetches the certificate to install it, so the divergence reaches consumers that never call the generate operation; and it confirms the defect is in the stored material rather than in one response renderer.
Fix: same component as Cause 3 (the minting in src/state/client_certificates.rs) — once the issued material is of AWS's class, this read path needs no separate change; verify it by replaying both steps named below.
Traces: apigateway-client-certificate-tag-refusals#task#4 and apigateway-get-client-certificates-errors#task#2 (GetClientCertificate, 200 vs 200, key $.pemEncodedCertificate).

Related but NOT covering: open issue 20261207T150523Z-apigateway-read-responses-publish-emulator-composed-addresses-cursors.md reports the same execution-log fault class for TestInvokeMethod (replay key apigateway|TestInvokeMethod|2xx->2xx|$.log); Cause 2 is the TestInvokeAuthorizer log on the refusal path, a different operation and a different replay key, and the replay reports it with empty owned_by. Open issue 20261213T053534Z-apigateway-cognito-idp-a-cognito-user-pools-authorizer.md covers the data-plane 403 body a COGNITO_USER_POOLS authorizer serves for a forged token, not the TestInvokeAuthorizer execution log. Open issue 20261209T133528Z-apigateway-control-plane-10-causes-clientcertificateid-refuses-every.md covers clientCertificateId input validation, not the generated pemEncodedCertificate. No open issue mentions DeleteRestApi's missing-api refusal.

NOT filed here, deliberately: apigateway-authorizer-cognito-test-invoke#task#9 diverges only on $.claims.exp and $.claims.iat (epoch-second claim values of the presented identity token) and apigateway-resource-method-integration-full-lifecycle#task#23 only on TestInvokeMethod $.latency (expected 3, got 1 ms) — both are per-run clock/timing values, where one recorded run's number is not a requirement.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true (/__admin/health 200 and the data listener accepts), 269 fixtures replayed, 2592 steps (2575 passed, 17 mismatched, 0 errored, 0 blocked), 14 divergence clusters, score 99.3%, bootstrap_signal false, not_implemented 0. Of those 14 clusters, 8 are owned_by an open issue and 2 are the per-run clock/latency clusters named above; the 4 below are the net-new ones (stub_path "", owned_by []).

Cause 1 — fixture apigateway-stage-method-settings-duplicate-spelling, step teardown#12, service apigateway, operation DeleteRestApi, verdict mismatch, affected_count 1:
  divergence_key: service=apigateway|DeleteRestApi|status=404->202|keys=status
  detail: "status: expected 404, got 202"
  Expected: 404 NotFoundException, body message "Invalid API identifier specified <accountId>:<restApiId>" (fixed text "Invalid API identifier specified " + account id and the request's restApiId), header x-amzn-ErrorType: NotFoundException — the refusal class the same corpus records for this lookup at apigateway-http-origin-header-on-signed-requests#task#1 ('Invalid API identifier specified 000000000000:<id>' in that run).
  Actual:   202 Accepted, empty body — the delete is admitted.
  Smithy: DeleteRestApi DELETE /restapis/{restApiId}, code 202, output Unit; errors BadRequestException 400 / ConflictException 409 / NotFoundException 404 / TooManyRequestsException 429 / UnauthorizedException 401.
  Code: ops/delete_rest_api.rs lines 171-176 (the NotFoundException branch, message from crate::state::no_such_rest_api, src/state.rs lines 3760-3777 — wording already correct) and lines 205-216 (accept_rest_api_delete).

Cause 2 — fixture apigateway-authorizer-cognito-test-invoke, step task#10, service apigateway, operation TestInvokeAuthorizer, verdict mismatch, affected_count 1:
  divergence_key: service=apigateway|TestInvokeAuthorizer|status=200->200|keys=$.log
  status: expected 200, got 200 (no error code or message involved)
  $.log: value_mismatch
    Expected: <shaped-not-asserted> — the line sequence and fixed wording of AWS's execution log for a COGNITO_USER_POOLS test-invoke whose presented token is not accepted; request id and clock stamps inside it are not asserted.
    Actual (per-run values in angle brackets are NOT the complaint): 'Execution log for request <uuid>\n<stamp> : Starting execution for request: <uuid>\n<stamp> : Authorizer: <authorizerId>, type: COGNITO_USER_POOLS, identity source: method.request.header.Authorization\n<stamp> : Method request path: /\n<stamp> : Method request query string: {}\n<stamp> : Method request headers: {Authorization=[TRUNCATED]}\n<stamp> : Method request body before transformations: \n<stamp> : Unauthorized request: <uuid>\n<stamp> : Gateway response type: UNAUTHORIZED with status code: 401\n'.
  Discriminator against a per-run-only difference: step task#9 of this same fixture returned a log that PASSED this check (its only diverging keys were $.claims.exp/$.claims.iat), and TestInvokeMethod#task#23 of apigateway-resource-method-integration-full-lifecycle also passed its $.log check — so stamps and request ids are tolerated.
  Smithy: TestInvokeAuthorizerResponse{clientStatus, log "The API Gateway execution log for the test authorizer request", latency, principalId, policy, authorization, claims}.
  Code: ops/test_invoke_authorizer.rs lines 330-361 (header + method-request lines) and 486-505 (unauthorized_request_line / gateway_response_line; the comment at 486-490 states the rejection reason "reaches no log").

Cause 3 — fixture apigateway-client-certificate-tag-refusals, step task#3, service apigateway, operation GenerateClientCertificate, verdict mismatch, affected_count 1:
  divergence_key: service=apigateway|GenerateClientCertificate|status=201->201|keys=$.pemEncodedCertificate
  status: expected 201, got 201
  $.pemEncodedCertificate: value_mismatch
    Expected: <shaped-not-asserted> — the class of PEM API Gateway returns for a generated client certificate (the key material of any one run is not the requirement).
    Actual:   a self-signed RSA-2048 X.509 PEM minted by the emulator, subject and issuer DN = CN=<clientCertificateId> only, no SAN and no extensions, drawn 20-octet serial, validity = createdDate .. createdDate+365d, CRLF ('\r\n') line terminators.
  Smithy: GenerateClientCertificate POST /clientcertificates, code 201, output ClientCertificate{clientCertificateId, description, pemEncodedCertificate "The PEM-encoded public key of the client certificate...", createdDate, expirationDate, tags}.
  Code: src/state/client_certificates.rs lines 101-118 (mint_client_certificate_pem; CN set at line 111) and lines 60-67 (mint_client_certificate_key_pair), called from ops/generate_client_certificate.rs lines 250-280.

Cause 4 — fixture apigateway-client-certificate-tag-refusals, step task#4, service apigateway, operation GetClientCertificate, verdict mismatch, affected_count 2 (also apigateway-get-client-certificates-errors#task#2):
  divergence_key: service=apigateway|GetClientCertificate|status=200->200|keys=$.pemEncodedCertificate
  status: expected 200, got 200
  $.pemEncodedCertificate: value_mismatch — the stored material from Cause 3, echoed on the read path, failing the same class check on a second independent fixture.
  Smithy: GetClientCertificate GET /clientcertificates/{clientCertificateId}, code 200, output ClientCertificate; errors BadRequestException 400 / NotFoundException 404 / TooManyRequestsException 429 / UnauthorizedException 401.
  Code: ops/get_client_certificate.rs (client_certificate_body over ClientCertificateEntry.pem_encoded_certificate).

Hosts, ports, generated api/certificate ids, serial numbers, key material, request ids, clock stamps and measured latencies differ per run and are not requirements. The asserted requirements here are: a delete of an api the account does not hold is refused 404 NotFoundException with the 'Invalid API identifier specified <accountId>:<restApiId>' message; an authorizer simulation's execution log carries AWS's line set and wording on the refusal path; a generated client certificate is of the class API Gateway issues, on both the create and the read path.

## Steps to Reproduce
0. git_clone(), then replay_wire_corpus(). All four clusters appear with stub_path "" and owned_by [].

Cause 1 (DeleteRestApi 202 vs 404):
  a. Replay fixture apigateway-stage-method-settings-duplicate-spelling and look at step teardown#12, or by hand: POST /restapis to create a REST API, then DELETE /restapis/{restApiId} twice (or DELETE an id the account never held).
  b. Read the second response.
     Expected: 404 with x-amzn-ErrorType: NotFoundException and {"message":"Invalid API identifier specified <accountId>:<restApiId>"}.
     Actual:   202 Accepted with an empty body.
  c. Note that the handler's NotFoundException branch exists (ops/delete_rest_api.rs:171) — so also check GET /restapis/{restApiId} after the fixture's teardown to see whether the emulator still holds a record AWS does not.

Cause 2 (TestInvokeAuthorizer refusal log):
  a. Replay fixture apigateway-authorizer-cognito-test-invoke step task#10, or by hand: create a REST API, create a COGNITO_USER_POOLS authorizer with identitySource method.request.header.Authorization, then POST /restapis/{restApiId}/authorizers/{authorizerId} with headers {"Authorization": "<a token the pool does not accept>"}.
  b. Read `log` in the 200 body.
     Expected: AWS's execution-log line sequence and wording for a user-pool authorizer that does not accept the presented token (per-run request id/stamps aside).
     Actual:   the emulator-composed sequence quoted in Evidence — an "Authorizer: <id>, type: ..., identity source: ..." header line plus the sibling TestInvokeMethod's method-request lines, and no line about why the token was rejected.
  c. Contrast with step task#9 of the same fixture (a token that IS accepted), whose log passes the same check — the difference is in the refusal path's fixed lines, not in per-run values.

Causes 3 and 4 (client certificate material):
  a. Replay fixture apigateway-client-certificate-tag-refusals steps task#3 and task#4 (and apigateway-get-client-certificates-errors step task#2), or by hand: POST /clientcertificates, then GET /clientcertificates/{clientCertificateId}.
  b. Read `pemEncodedCertificate` from both bodies and parse it (openssl x509 -noout -text).
     Expected: a certificate of the class API Gateway issues for a generated client certificate, in AWS's PEM container.
     Actual:   a self-signed certificate whose only DN component is CN=<clientCertificateId> (subject == issuer), with no extensions, delivered with CRLF line terminators.
  c. Diff the parsed attributes (subject, issuer, extensions, line terminator) against the fixture's recorded certificate rather than its bytes — the key material itself is per-run.
