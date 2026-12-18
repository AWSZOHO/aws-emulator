Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigatewayv2__lambda__route53__s3.http-api-mtls-handshake-and-client-cert-context
Issue-Key: acm__apigatewayv2__lambda__route53__s3.http-api-mtls-handshake-and-client-cert-context|run#44|Timeout|time.sleep(backoff)
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.lambda#AWSGirApiService com.amazonaws.route53#AWSDnsV20130401 com.amazonaws.s3#AmazonS3
Issue-Commit: 6c7b2d6cadf009d0ca24feb12d969c3b79a4d143

# acm__apigatewayv2__lambda__route53__s3: the HTTP API mutual-TLS custom-domain scenario never reaches a verdict — the check is consumed by the whole 60 s budget with no answer

> _Note: this issue was identified against the code base at commit `6c7b2d6cadf009d0ca24feb12d969c3b79a4d143`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _RESOLUTION: the capability this report names for the data plane is implemented and tested — a
> custom domain name carrying `MutualTlsAuthentication` now ASKS every client on its own address
> for a certificate, reads the truststore object `TruststoreUri` addresses through the emulator's
> own Amazon S3 per connection, validates the presented chain against the certificate authorities
> in it, serves the stage the record's api mapping names for a client it trusts — reporting the
> presented leaf to that stage's integration as the `clientCert` of the call's request context
> (`subjectDN`, `issuerDN`, the decimal `serialNumber`, `clientCertPem`, `validity`) — refuses a
> client whose chain validates against no authority there with `403 {"message":"Forbidden"}`, and
> ends a connection that presents no certificate at the TLS layer with no HTTP answer. The rule and
> its span are held by
> `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/custom_domain_mutual_tls_front_door.rs`
> and by the unit tests of
> `services/service-com-amazonaws-apigatewayv2-apigatewayv2/src/service/invoke/client_certificate.rs`._
>
> _Still open, and NOT this cause: the recorded check keeps ending at the harness's 60 s cap in its
> dial-and-retry loop, because no connection from that client ever reaches the socket the record is
> served on. A client dials the published `ApiGatewayDomainName` on the port an `https` host is
> dialled at, while a core-owned resource listener answers on a port the core assigns
> (`vendor/server/src/listeners.rs`), and a request carrying the custom domain as its `Host` at the
> emulator's own endpoint is refused by the core's own `Host` allowlist before any service sees it
> (`host_allowed`, same file). That addressing cause is filed on its own in
> `issues/things-that-do-not-work/20261213T161958Z-acm-apigatewayv2-lambda-route53-s3-an-mtls-http.md`,
> `issues/things-that-do-not-work/20261209T133912Z-acm-apigatewayv2-the-custom-domain-s-published-apigatewaydomainname.md`,
> `issues/things-that-do-not-work/20261209T020246Z-apigatewayv2-getdomainname-publishes-apigatewaydomainname-as-an-unserved-localhost.md`
> and `issues/things-that-do-not-work/20261217T015435Z-apigatewayv2-cloudfront-getdomainname-publishes-apigatewaydomainname-as-a-host.md`
> (which requires the same member to be a port-free DNS name), and every custom-domain data-plane
> check of the corpus waits on it. The beats this leaves ungraded — the 200 carrying the clientCert
> context, the 403 for an untrusted authority and the TLS-layer refusal of a certificate-less client
> — must be re-replayed rather than assumed to pass._

## Operation
GetDomainName

## Description
This issue carries 1 net-new root cause for the acm__apigatewayv2__lambda__route53__s3 quintet, grounded in 1 failing behavioral check that the replay report marked neither ALREADY FILED nor OWNED, so no open issue carries its replay key.

Why this is not already covered: open issues 20261212T035710Z-acm-apigatewayv2-a-regional-custom-domain-s-mapped.md, 20261209T133912Z-acm-apigatewayv2-the-custom-domain-s-published-apigatewaydomainname.md and 20261209T020246Z-apigatewayv2-getdomainname-publishes-apigatewaydomainname-as-an-unserved-localhost.md describe neighbouring failures of the same ApiGatewayV2 custom-domain front door (an unserved ApiGatewayDomainName, and mapped requests that never answer), but each is keyed on a different check id and none carries this check's replay key; this check additionally exercises the MutualTlsAuthentication leg (TruststoreWarnings, trusted/untrusted client certificates) that none of them grades.

Cause 1 of 1: the whole HTTP API mutual-TLS custom-domain scenario never completes — the emulator produces no answer for the duration of the check's budget, so every graded beat of the scenario is ungraded.

AWS: apigatewayv2 CreateDomainName/GetDomainName return DomainNameConfigurations[].ApiGatewayDomainName (Smithy com.amazonaws.apigatewayv2#DomainNameConfiguration$apiGatewayDomainName — the target domain name a DNS record for the custom domain points at) and DomainName$MutualTlsAuthentication with TruststoreWarnings. Beyond the model, recorded behavior only (reference: https://docs.aws.amazon.com/apigateway/latest/developerguide/http-api-mutual-tls.html): the announced ApiGatewayDomainName is a resolvable, port-free host that terminates TLS for the custom domain; a truststore object containing an EXPIRED CA leaves the domain usable but is reported in MutualTlsAuthentication.TruststoreWarnings as '<CA subject>->Certificate has expired' (the '->Certificate has expired' text is fixed, the subject is read from the uploaded CA), and warnings disappear once the TruststoreUri is replaced with a clean store; a request over that connection presenting a leaf chaining to a truststore CA is served by the stage reached through the API mapping (here HTTP 200 whose JSON body renders the request context's clientCert subject, issuer, decimal serial and the presence of its PEM); a leaf from a CA OUTSIDE the truststore completes the handshake and is then refused HTTP 403 with body exactly {"message":"Forbidden"} (all fixed text — it carries no domain name, certificate subject or member name); and a connection presenting NO client certificate gets no HTTP answer at all, ended at the TLS layer (reset, zero-byte close, or a certificate-required alert: TLS 1.3 certificate_required / TLS 1.2 handshake_failure).

Emulator: the replay produces no response for the scenario at all — the check is cut off by its wall budget with 'Check timed out after 60.0s' and no assertion is reached, so not one of the graded beats above is produced. The scenario is control-plane heavy (ACM public certificate to ISSUED with a published DNS validation record, a Lambda function and HTTP API with a $default stage, CreateDomainName with MutualTlsAuthentication, polling DomainNameStatus to AVAILABLE, CreateApiMapping) and then dials the published ApiGatewayDomainName; the emulator never gets the scenario to the point where any of it answers. Hypothesis: the dial of the published ApiGatewayDomainName hangs rather than being refused (its sibling REST scenario is refused outright because the announced host is a '.localhost' name the emulator does not serve), or one of the control-plane polls — the certificate leaving PENDING_VALIDATION, or DomainNameStatus reaching AVAILABLE — never converges. Only the timeout itself is recorded, so the locus is a hypothesis; the divergence recorded here is that the emulator answers nothing for the whole budget where AWS completes this scenario.

Why: a client cannot distinguish 'not yet' from 'never' — a hang, unlike an error, gives the caller nothing to branch on, so an SDK call or a CI job that mirrors the AWS flow stalls until its own timeout instead of failing fast or succeeding. Every security-relevant outcome of HTTP API mTLS is left unverifiable: the expired-CA TruststoreWarnings report, the trusted-certificate 200 with the client-certificate request context, the untrusted-CA 403 {"message":"Forbidden"}, and the TLS-layer refusal of a certificate-less client.

Fix: the apigatewayv2 custom-domain path — the DomainName state/serializer that derives DomainNameConfigurations[].ApiGatewayDomainName must announce an own host the emulator serves, and the front door behind it must accept a connection on the port a client dials for that host, present the leaf named by CertificateArn by ClientHello SNI, verify a presented client certificate against the truststore resolved from MutualTlsAuthentication.TruststoreUri via the emulator's own S3 state, and route to the stage named by the API mapping; whichever of the ACM certificate-status or DomainNameStatus transitions does not converge must settle to a terminal value so no poll in this scenario can spin for the whole budget.

Traces: acm__apigatewayv2__lambda__route53__s3.http-api-mtls-handshake-and-client-cert-context (mismatch).

## Evidence
Check acm__apigatewayv2__lambda__route53__s3.http-api-mtls-handshake-and-client-cert-context [mismatch]:

  Error: Check timed out after 60.0s

No assertion was reached: the emulator returned nothing that let the scenario progress to a verdict within the budget. The 60.0 s figure is this run's budget and is not itself the requirement; the divergence is that the scenario never completes.

Expected (AWS), the beats this check grades, none of which was produced:
  1. GetDomainName on the AVAILABLE domain created with MutualTlsAuthentication={TruststoreUri:'s3://<bucket>/mixed.pem'} reports MutualTlsAuthentication == {'TruststoreUri': 's3://<bucket>/mixed.pem', 'TruststoreWarnings': ['CN=stale-<label>->Certificate has expired']} — the '->Certificate has expired' text fixed, the CA subject read from the uploaded expired CA.
  2. After UpdateDomainName replaces TruststoreUri with the clean store, MutualTlsAuthentication == {'TruststoreUri': 's3://<bucket>/good.pem'} with no warnings.
  3. DomainNameConfigurations[0].ApiGatewayDomainName is a served, port-free host; dialling it with SNI/Host=<domain> and GET /who presenting a leaf signed by the truststore CA -> HTTP 200 whose JSON body is {"subjectDN": "O=Example Corp,CN=ok-<label>", "issuerDN": "CN=trusted-<label>", "serialNumber": "<decimal serial of the presented leaf>", "hasPem": true} (member names and the mapping are the requirement; subject, issuer and serial are values from the presented certificate).
  4. Presenting a leaf from a CA outside the truststore -> handshake completes, then HTTP 403 with body exactly {"message":"Forbidden"}.
  5. Presenting NO client certificate -> no HTTP answer at all (reset, zero-byte close, or ssl reason in {TLSV13_ALERT_CERTIFICATE_REQUIRED, SSLV3_ALERT_HANDSHAKE_FAILURE}).

Actual (emulator): the check is killed at its wall budget with no answer; beats 1-5 are all ungraded.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point the SDKs at it; replay the check id in trace_ids, giving it a generous wall budget so the stall is visible as a stall rather than as a harness cut-off.
2. Establish the DNS baseline hosted zone <apex> in route53 and pick <domain> = <label>.<apex>.
3. s3:CreateBucket(<bucket>); mint a private root CA 'trusted-<label>' and an ALREADY EXPIRED root CA 'stale-<label>'; PutObject(Key=good.pem, Body=<trusted root PEM>) and PutObject(Key=mixed.pem, Body=<trusted root PEM>+<stale root PEM>).
4. Create a Lambda function that returns a JSON body rendering the request context's client-certificate fields, and an apigatewayv2 HTTP API with an AWS_PROXY integration to it on GET /who plus a $default stage.
5. Obtain an ISSUED ACM public certificate for <domain> (RequestCertificate, publish the returned DNS validation record in the zone, poll DescribeCertificate out of PENDING_VALIDATION). Note how long each poll takes to converge.
6. apigatewayv2:CreateDomainName(DomainName=<domain>, DomainNameConfigurations=[{CertificateArn:<arn>, EndpointType:'REGIONAL', SecurityPolicy:'TLS_1_2'}], MutualTlsAuthentication={TruststoreUri:'s3://<bucket>/mixed.pem'}); poll GetDomainName until DomainNameStatus=='AVAILABLE' and assert TruststoreWarnings names the expired CA.
7. UpdateDomainName with MutualTlsAuthentication={TruststoreUri:'s3://<bucket>/good.pem'}; CreateApiMapping(DomainName=<domain>, ApiId=<api>, Stage='$default'); re-poll to AVAILABLE and assert the warnings are gone; read DomainNameConfigurations[0].ApiGatewayDomainName.
8. TCP-connect to that host on 443 and send 'GET /who HTTP/1.1' with Host: <domain> and SNI=<domain>, presenting (a) the trusted leaf, (b) an untrusted leaf, (c) no client certificate. Expect 200 with the clientCert JSON, 403 {"message":"Forbidden"}, and no HTTP answer respectively. Observed: the scenario never gets this far — it produces no answer for the whole budget.
