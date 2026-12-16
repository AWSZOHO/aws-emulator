Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__iot__sts.role-alias-vends-credentials-of-the-role-it-points-to iam__iot__sts.role-alias-exchange-denied-until-iot-policy-attached-to-certificate iam__iot__sts.role-trust-source-arn-condition-denies-credentials-through-another-role-alias
Issue-Key: iam__iot__sts.role-alias-vends-credentials-of-the-role-it-points-to|run#38|AssertionError|assert first == (200, want_a), f"credentials for the alias resolved to {first!r}"
Issue-Key: iam__iot__sts.role-alias-exchange-denied-until-iot-policy-attached-to-certificate|_granted#23|AssertionError|raise AssertionError(f"credentials provider never granted: last {resp.status_code} {resp.text[:200]!r}")
Issue-Key: iam__iot__sts.role-trust-source-arn-condition-denies-credentials-through-another-role-alias|run#32|AssertionError|assert served == want, f"the {label} alias the trust names resolved to {served!r}"
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.iot#AWSIotService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# iot: the IoT credentials-provider endpoint is not routed — every role-alias credential exchange answers 404 UnknownService

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRoleWithCertificate

## Description
Cause 1 of 1 — requests to the IoT credentials provider (GET /role-aliases/<alias>/credentials on the credentials endpoint, authenticated by the device certificate rather than SigV4) are not dispatched to any service.
AWS: a device presenting its certificate to the IoT credentials provider for a role alias receives temporary credentials of the role the alias points to (AccessKeyId/SecretAccessKey/SessionToken/Expiration under a `credentials` object) once an IoT policy granting iot:AssumeRoleWithCertificate is attached to that certificate, and is refused (HTTP 403 with an access-denied body) until it is; a role whose trust names another role alias as aws:SourceArn refuses the exchange through a second alias. Recorded behavior only — this plane is not in the Smithy model; the recordings show HTTP 200 with a credentials object for the admitted case.
Emulator: every such request answers HTTP 404 with {"__type":"UnknownService","message":"could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)"} — the router cannot attribute the request to a service at all, so neither the grant, the refusal, nor the trust-condition behaviour exists.
Why: the whole device-credential path is unreachable: a client cannot obtain credentials for a role alias, cannot observe the IoT-policy gate on the certificate, and gets a 404 that names no service instead of an IoT answer. The three checks below exercise the admitted exchange, the IoT-policy gate and the aws:SourceArn trust condition; all three stop at the same 404.
Fix: request routing for the IoT credentials-provider endpoint plus the iot handler that serves /role-aliases/<alias>/credentials (certificate-based authentication, IoT-policy authorization of iot:AssumeRoleWithCertificate, and the STS assume of the alias's role with the alias ARN as source).
Traces: iam__iot__sts.role-alias-vends-credentials-of-the-role-it-points-to, iam__iot__sts.role-alias-exchange-denied-until-iot-policy-attached-to-certificate, iam__iot__sts.role-trust-source-arn-condition-denies-credentials-through-another-role-alias

## Evidence
- role-alias-exchange-denied-until-iot-policy-attached-to-certificate: AssertionError: credentials provider never granted: last 404 '{"__type":"UnknownService","message":"could not resolve a target service from the request (no SigV4 credential scope, X-Amz-Target, or Host header)"}'
- role-alias-vends-credentials-of-the-role-it-points-to: AssertionError: credentials for the alias resolved to (404, '{"__type":"UnknownService",...}')
- role-trust-source-arn-condition-denies-credentials-through-another-role-alias: AssertionError: the first alias the trust names resolved to (404, '{"__type":"UnknownService",...}')
The IoT control-plane calls in the same checks (CreateRoleAlias, CreateKeysAndCertificate, AttachPolicy) answered normally.

## Steps to Reproduce
1. CreateKeysAndCertificate, CreateRoleAlias pointing at a role whose trust admits credentials.iot.amazonaws.com, and attach an IoT policy granting iot:AssumeRoleWithCertificate to the certificate.
2. Issue GET /role-aliases/<alias>/credentials to the IoT credentials endpoint with the device certificate as the client certificate.
3. Observe HTTP 404 {"__type":"UnknownService",...} instead of a credentials object (and, before the policy is attached, instead of a 403 refusal).
