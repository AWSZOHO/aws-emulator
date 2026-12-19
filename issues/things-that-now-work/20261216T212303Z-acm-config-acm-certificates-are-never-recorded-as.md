Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__config.rsa-check-rule-flags-a-1024-bit-imported-certificate-and-passes-a-2048-bit-one acm__config.rsa-check-rule-scoped-to-a-certificate-id-with-two-resource-types-rejected
Issue-Key: acm__config.rsa-check-rule-flags-a-1024-bit-imported-certificate-and-passes-a-2048-bit-one|_wait_for#13|AssertionError|raise AssertionError(f"{what}: not reached; last read {value!r}")
Issue-Key: acm__config.rsa-check-rule-scoped-to-a-certificate-id-with-two-resource-types-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {got!r}")
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.configservice#StarlingDoveService
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# acm__config: ACM certificates are never recorded as configuration items, and PutConfigRule accepts a resource-id scope with two resource types (2 causes)

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigRule

## Description
Two independent root causes in AWS Config's coverage of ACM. Both must be closed before this issue is submitted.

Cause 1 of 2: no configuration item is ever recorded for an ACM certificate.
AWS: recorded behavior only. With a configuration recorder whose recordingGroup names AWS::ACM::Certificate (recordingStrategy INCLUSION_BY_RESOURCE_TYPES) and is recording, importing a certificate produces a configuration item: GetResourceConfigHistory(resourceType='AWS::ACM::Certificate', resourceId=<certificate arn>) returns at least one configurationItem whose resourceType is AWS::ACM::Certificate and whose resourceId is that ARN. The managed rule ACM_CERTIFICATE_RSA_CHECK then evaluates those items (a 1024-bit certificate NON_COMPLIANT, a 2048-bit one COMPLIANT) in both the per-rule and per-resource compliance views.
Emulator: GetResourceConfigHistory keeps answering an empty configurationItems list for the whole recording budget (last read []), so nothing is ever recorded and no rule can evaluate an ACM certificate.
Why: every Config-based control over certificates (key-size rules, drift history, compliance reporting) is silently empty rather than failing, so a client believes its account is compliant.
Fix: the configuration-recorder ingestion in the config crate — emit a configuration item for AWS::ACM::Certificate resources on ACM state changes.
Traces: acm__config.rsa-check-rule-flags-a-1024-bit-imported-certificate-and-passes-a-2048-bit-one.

Cause 2 of 2: PutConfigRule accepts a Scope that names two ComplianceResourceTypes together with a ComplianceResourceId.
AWS: recorded behavior only (the rule is stated at config/API_Scope). A Scope with ComplianceResourceId set must name exactly one ComplianceResourceTypes entry; two are refused HTTP 400 InvalidParameterValueException "A single resourceType should be provided when resourceId is provided in scope" (entirely fixed text) and no rule is created. The same rule with one type is accepted and stored as sent.
Emulator: the two-type PutConfigRule answers HTTP 200 (empty body) and the rule exists.
Why: a client ends up with a scoped rule whose scope AWS would never store, so the rule evaluates a resource set that cannot be reproduced on AWS, and the validation signal that tells the caller to split the rule is missing.
Fix: the Scope validation in the config PutConfigRule handler.
Traces: acm__config.rsa-check-rule-scoped-to-a-certificate-id-with-two-resource-types-rejected.

## Evidence
Cause 1 — 'a configuration item for an imported certificate: not reached; last read []' — GetResourceConfigHistory(resourceType='AWS::ACM::Certificate', resourceId=<arn>) returned configurationItems [] for the full budget, with a recorder whose recordingGroup names AWS::ACM::Certificate and is recording.
Cause 2 — 'expected a refusal, the call succeeded: {ResponseMetadata: {HTTPStatusCode: 200, content-length: 2}}'; expected ('InvalidParameterValueException', 'A single resourceType should be provided when resourceId is provided in scope').

## Steps to Reproduce
1. PutConfigurationRecorder with recordingGroup {allSupported: false, resourceTypes: ['AWS::ACM::Certificate'], recordingStrategy: {useOnly: 'INCLUSION_BY_RESOURCE_TYPES'}} and start it; ImportCertificate an RSA-1024 and an RSA-2048 certificate; poll GetResourceConfigHistory(resourceType='AWS::ACM::Certificate', resourceId=<arn>) (cause 1).
2. PutConfigRule with Source {Owner: AWS, SourceIdentifier: ACM_CERTIFICATE_RSA_CHECK} and Scope {ComplianceResourceTypes: ['AWS::ACM::Certificate', 'AWS::ApiGateway::RestApi'], ComplianceResourceId: <certificate arn>} and observe HTTP 200 instead of InvalidParameterValueException (cause 2).
