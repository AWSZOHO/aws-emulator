Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway__route53__s3.rest-mtls-exposes-client-cert-context-and-truststore-warnings
Issue-Key: acm__apigateway__route53__s3.rest-mtls-exposes-client-cert-context-and-truststore-warnings|run#46|Timeout|time.sleep(backoff)
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigateway#BackplaneControlService com.amazonaws.route53#AWSDnsV20130401 com.amazonaws.s3#AmazonS3
Issue-Commit: 3ae91e7f9591c368cb9830e75272e852e0215773

# acm__apigateway__route53__s3: a REGIONAL mTLS REST custom domain never serves (or refuses) a client-certificate request — the mutual-TLS check now consumes the whole 60 s budget with no verdict

> _Note: this issue was identified against the code base at commit `3ae91e7f9591c368cb9830e75272e852e0215773`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomainName

## Description
Cause 1 of 1: with a REGIONAL REST custom domain carrying mutualTlsAuthentication, the mutual-TLS front door produces neither of its two outcomes — a trusted client certificate is never served the mapped stage, and a certificate-less client is never refused at the TLS layer — and the scenario reaches no verdict inside the replay budget.

Why this is not already covered: open issue issues/things-that-do-not-work/20261212T212846Z-acm-apigateway-route53-s3-a-regional-mtls-custom.md names this very check in its Issue-Trace-Ids, but its replay key is a PublishedUrlRejected raised at ctx.endpoint_url on a 'd-<id>.execute-api.<region>.localhost' regionalDomainName — a refusal before any byte was sent — and the replay report marked this check neither ALREADY FILED nor OWNED. In this build the scenario no longer dies that way: it runs on and is killed by the harness budget, so the failure has moved past the published-host refusal into the mTLS data plane behind it, which is a distinct net-new cause. Open issues 20261122T205312Z-acm-apigateway-s3-a-regional-custom-domain-with.md and 20261209T020246Z-apigateway-custom-domain-and-portal-responses-publish-unroutable.md cover neighbouring legs of the same front door for other service tokens/checks and carry neither this check's key nor this symptom.

AWS: the apigateway Smithy model declares mutualTlsAuthentication on DomainName (truststoreUri, truststoreVersion, truststoreWarnings) and regionalDomainName as the regional endpoint's DNS name, but says nothing about the handshake, so this is recorded behavior plus the documented rule (reference: https://docs.aws.amazon.com/apigateway/latest/developerguide/rest-api-mutual-tls.html). Recorded: once the domain is AVAILABLE with a truststore of valid CAs, a TLS connection to the published regional host with SNI/Host = the custom domain that PRESENTS a leaf chaining to a truststore CA is served by the stage bound through the base path mapping — here HTTP 200 whose body renders $context.identity.clientCert, i.e. {"subjectDN": "<the presented leaf's subject>", "issuerDN": "<its issuer>", "serialNumber": "<its decimal serial>"} (the member names and the clientCert mapping are the requirement; the particular DNs and serial are values of the presented certificate) — while a connection presenting NO client certificate gets no HTTP answer at all: it is ended at the TLS layer (connection reset, zero-byte close, or a TLS 1.3 certificate_required / TLS 1.2 handshake_failure alert).

Emulator: the control-plane legs are accepted (the S3 truststore objects, the ISSUED DNS-validated ACM certificate, CreateDomainName with mutualTlsAuthentication, the AVAILABLE status, the truststoreWarnings naming the expired CA and their clearing after the UpdateDomainName patch, CreateBasePathMapping), and then neither mutual-TLS outcome is ever produced: the check is killed with 'Check timed out after 60.0s' having graded no mTLS assertion. Hypothesis (the run reports only the budget kill, not a line): the hang is in the bounded read-until-served loop that dials the published regionalDomainName presenting the trusted leaf and waits for a 200 (its own budget is 600 s, far past the 60 s harness cap) — either the per-domain mTLS listener is not reachable on the dialled port, or it accepts the connection and never completes a handshake or an HTTP response.

Why: mutual TLS is a security control. A client configures it exactly as on AWS, sees a control plane that reports truststoreUri/truststoreWarnings correctly, and then gets neither admission nor refusal — requests hang instead. A CI job meant to prove 'only certificates from our CA reach this API' proves nothing, $context.identity.clientCert is unobservable, and a caller cannot distinguish its own misconfiguration from an emulator gap.

Fix: the custom-domain data plane for apigateway domains carrying mutualTlsAuthentication — the host published as regionalDomainName must be reachable on the port a client dials, present the leaf named by regionalCertificateArn selected by ClientHello SNI, request a client certificate, verify it against the truststore object resolved from truststoreUri through the emulator's own S3 state, serve the mapped stage (rendering $context.identity.clientCert.subjectDN/issuerDN/serialNumber) for a trusted leaf, and end a certificate-less connection at the TLS layer with no HTTP answer — and it must always reach one of those two terminal outcomes rather than hanging.

Blocked assertions of this check (ungraded; re-replay rather than assume they pass): the 200 body equal to {"subjectDN": "O=Example Corp,CN=ok-<label>", "issuerDN": "CN=trusted-<label>", "serialNumber": "<decimal serial of the presented leaf>"} (the member names are the requirement, the DNs and serial come from the presented certificate), and the certificate-less request getting no HTTP answer at all.

Traces: acm__apigateway__route53__s3.rest-mtls-exposes-client-cert-context-and-truststore-warnings (mismatch).

## Evidence
Check acm__apigateway__route53__s3.rest-mtls-exposes-client-cert-context-and-truststore-warnings [mismatch]:

  Error: Check timed out after 60.0s

Expected (AWS): after CreateDomainName(mutualTlsAuthentication={truststoreUri:'s3://<bucket>/mixed.pem'}) reports truststoreWarnings naming the expired CA, the patch to 's3://<bucket>/good.pem' clears them and CreateBasePathMapping binds the 'live' stage; dialling regionalDomainName with SNI/Host=<domain> and 'GET /who' then gives (1) presenting a leaf signed by the truststore CA -> HTTP 200 whose JSON body renders $context.identity.clientCert as {"subjectDN": "O=Example Corp,CN=ok-<label>", "issuerDN": "CN=trusted-<label>", "serialNumber": "<decimal serial>"}; (2) presenting no client certificate -> no HTTP answer (reset, zero-byte close, or TLSV13_ALERT_CERTIFICATE_REQUIRED / SSLV3_ALERT_HANDSHAKE_FAILURE).
Actual (emulator): neither outcome is reached — the check produces no verdict and is killed at the 60 s harness budget; no 200 carrying the clientCert context and no TLS-layer refusal is ever observed.

The previous replay of this same check was refused up front at ctx.endpoint_url with simparity.published.PublishedUrlRejected on a 'd-<id>.execute-api.<region>.localhost' regionalDomainName (open issue 20261212T212846Z); it now consumes the whole budget instead, so the announced host is no longer refused at that gate and the failure sits in the mTLS front door behind it. Hosts, ports, generated labels and serials are per-run values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout, point the SDKs at it, and replay the check id in trace_ids.
2. Find the public hosted zone carrying the DNS baseline tag; <domain> = <label>.<apex>.
3. s3:CreateBucket(<bucket>); mint a valid root CA 'trusted-<label>' and an ALREADY EXPIRED root CA 'stale-<label>'; PutObject good.pem = trusted PEM and mixed.pem = trusted PEM + stale PEM.
4. apigateway:CreateRestApi(endpointConfiguration={types:[REGIONAL]}, disableExecuteApiEndpoint=true); CreateResource('who'); PutMethod(GET, authorizationType='NONE'); PutIntegration(MOCK, '{"statusCode": 200}'); PutMethodResponse(200); PutIntegrationResponse(200, responseTemplates={'application/json': '{"subjectDN": "$context.identity.clientCert.subjectDN", "issuerDN": "$context.identity.clientCert.issuerDN", "serialNumber": "$context.identity.clientCert.serialNumber"}'}); CreateDeployment(stageName='live').
5. acm:RequestCertificate(ValidationMethod='DNS') for <domain>, publish the validation record in the zone, wait for ISSUED.
6. apigateway:CreateDomainName(domainName=<domain>, regionalCertificateArn=<arn>, securityPolicy='TLS_1_2', endpointConfiguration={types:[REGIONAL]}, mutualTlsAuthentication={truststoreUri:'s3://<bucket>/mixed.pem'}); poll to AVAILABLE and confirm truststoreWarnings == ['CN=stale-<label>->Certificate has expired'] (passes today).
7. UpdateDomainName(patchOperations=[{op:'replace', path:'/mutualTlsAuthentication/truststoreUri', value:'s3://<bucket>/good.pem'}]); CreateBasePathMapping(restApiId=<api>, stage='live'); re-read to AVAILABLE and confirm no warnings (passes today); take regionalDomainName.
8. TCP-connect to that host, wrap in TLS with server_hostname=<domain> presenting the TRUSTED leaf + key, send 'GET /who HTTP/1.1' with Host: <domain>. EXPECT HTTP 200 rendering $context.identity.clientCert for the presented leaf. Observed: no answer ever arrives; the scenario is killed at the harness budget with no verdict.
9. Repeat presenting NO client certificate. EXPECT no HTTP answer (reset, zero-byte close, or a certificate-required/handshake-failure alert). Observed: ungraded.
