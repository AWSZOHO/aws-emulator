Issue-Source: trace-sweep-divergence
Issue-Trace: pca-connector-scep-error-create-connector-bad-ca
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pca-connector-scep-error-create-connector-bad-ca pca-connector-scep-error-not-found-resources
Issue-Shape-Id: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Key: pca-connector-scep|CreateConnector|4xx->4xx|$.Message
Issue-Key: pca-connector-scep|CreateConnector|4xx->4xx|$.ResourceType
Issue-Key: pca-connector-scep|CreateChallenge|4xx->4xx|$.Message
Issue-Key: pca-connector-scep|CreateChallenge|4xx->4xx|$.ResourceType
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Trace-Services: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 194ac353662456ec29bf3c82a1176da4f46c26c3

# ResourceNotFoundException reports the resource TYPE where AWS reports the request member name, in both Message and ResourceType, on the create operations

> _Note: this issue was identified against the code base at commit `194ac353662456ec29bf3c82a1176da4f46c26c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnector

## Description
Two net-new root causes, both in this service's ResourceNotFoundException on the CREATE operations, where an identifier that arrives in a request MEMBER resolves to nothing. AWS names that member in BOTH the sentence's opening word and the ResourceType field; the emulator names the resource KIND in both instead, because one builder derives both fields from a single resource-type word. The HTTP status (404) and the error code (ResourceNotFoundException) match in both causes — only the two payload fields diverge.

Cause 1 of 2: CreateConnector with a syntactically valid but nonexistent CertificateAuthorityArn. Fixture pca-connector-scep-error-create-connector-bad-ca, step task#1.
AWS: Smithy: CreateConnector input CertificateAuthorityArn @required, @length 5..200, pattern ^arn:aws(-[a-z]+)*:acm-pca:...:certificate-authority/<uuid>$; error ResourceNotFoundException httpError 404; ResourceNotFoundException members Message/ResourceId/ResourceType all @required, ResourceType's own doc says only "can be either Connector or Challenge". The model does not state the Message text, so for the wording this is recorded behavior only: the recording shows HTTP 404 ResourceNotFoundException with ResourceType = 'CertificateAuthorityArn' and Message = 'CertificateAuthorityArn was not found: <the CertificateAuthorityArn from the request>.' Fixed text: '<member name> was not found: ' and the terminating '.'; variable part: the ARN, taken verbatim from the request. The leading word and the ResourceType value are the REQUEST MEMBER NAME the identifier arrived in, i.e. CertificateAuthorityArn.
Emulator: answers 404 ResourceNotFoundException (status and code correct) but with ResourceType = 'CertificateAuthority' and Message = 'CertificateAuthority was not found: <the same ARN>.' — the acm-pca resource type in place of the member name, in both fields.
Why: a client handed a bad CA reference branches on ResourceType or parses the Message to decide WHICH input to correct. It is told 'CertificateAuthority', a token the modelled ResourceType vocabulary does not even contain, instead of the input member it must fix, so a dispatch table keyed on the AWS value takes the default branch and message-matching diagnostics diverge.
Fix: the CreateConnector handler's CA-reference not-found path and the error builder it reaches — the word fed into both Message and ResourceType must be the request member name for the create path, not a resource type. This is a state/error-construction change, not a serializer one.
Traces: pca-connector-scep-error-create-connector-bad-ca#task#1. Builder cited: services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1054-1061 (not_found formats "{word} was not found: {resource_id}." and assigns the SAME word to resource_type), :1087-1089 (certificate_authority_not_found), :1020-1028 (NotFoundSubject::as_str).

Cause 2 of 2: CreateChallenge with a syntactically valid but nonexistent ConnectorArn. Fixture pca-connector-scep-error-not-found-resources, step task#3.
AWS: Smithy: CreateChallenge input ConnectorArn @required, @length 5..200, pattern ^arn:aws(-[a-z]+)*:pca-connector-scep:...:connector/<uuid>$; error ResourceNotFoundException httpError 404. The Message text is recorded behavior only: the recording shows ResourceType = 'ConnectorArn' and Message = 'ConnectorArn was not found: <the ConnectorArn from the request>.' Fixed text '<member name> was not found: ' + '.'; variable part the ARN from the request. Note the same corpus has the READ paths answering the resource-kind word ('Connector was not found: ...'), which the emulator already gets right — so AWS words this per operation and this is specifically the create path, not a blanket rewording.
Emulator: answers 404 ResourceNotFoundException with ResourceType = 'Connector' and Message = 'Connector was not found: <the same ARN>.' — resource kind in place of the member name, again in both fields.
Why: same as Cause 1 — a caller cannot distinguish "the connector reference you passed to CreateChallenge does not resolve" from the read-path refusal, and gets a ResourceType that does not identify the input to correct.
Fix: the CreateChallenge handler's connector-reference not-found path, which currently reaches the shared resource-kind builder (state.rs:1071-1076 resource_not_found). The READ paths must keep answering the kind word.
Traces: pca-connector-scep-error-not-found-resources#task#3.

Relation to already-filed work: open issue 20261218T071238Z-pca-connector-scep-resourcenotfoundexception-messages-on-the-two-create-operations-open covers the Message wording for these two operations from the BEHAVIORAL corpus, and states explicitly that it excludes ResourceType ("the ResourceType member is a separate field and no check asserts a change to it, so this is the Message only"). Neither replayed step here is owned by it (owned_by empty), and the wire fixtures assert BOTH $.Message and $.ResourceType, so this issue carries the wire replay keys and the ResourceType half. The other four open pca-connector-scep issues concern ValidationException.Reason values, tagging-endpoint 404-vs-400, the unreachable PRIVATECA_INVALID_STATE status reason and a duplicated ACTIVE-connector rule — none touches these fields.

## Evidence
Replay of trace set simparity-wire-aws-v1: 16 steps, 14 passed, 2 mismatched, score 87.5%.

Cause 1 — fixture pca-connector-scep-error-create-connector-bad-ca, step task#1, operation CreateConnector, verdict mismatch, expected_status 404 / actual_status 404:
  $.Message: value_mismatch — expected 'CertificateAuthorityArn was not found: arn:aws:acm-pca:us-west-2:000000000000:certificate-authority/82254a48-10be-483a-ac6e-d68a1eae9a47.', got 'CertificateAuthority was not found: arn:aws:acm-pca:us-west-2:000000000000:certificate-authority/82254a48-10be-483a-ac6e-d68a1eae9a47.'
  $.ResourceType: value_mismatch — expected 'CertificateAuthorityArn', got 'CertificateAuthority'
  The region, account and uuid in that ARN are that run's values filling the template; the requirement is the fixed text 'CertificateAuthorityArn was not found: ' + the CertificateAuthorityArn from the request + '.', and ResourceType = 'CertificateAuthorityArn'.

Cause 2 — fixture pca-connector-scep-error-not-found-resources, step task#3, operation CreateChallenge, verdict mismatch, expected_status 404 / actual_status 404:
  $.Message: value_mismatch — expected 'ConnectorArn was not found: arn:aws:pca-connector-scep:us-west-2:000000000000:connector/fa9ce23c-aedb-47ef-94d6-505cf953adba.', got 'Connector was not found: arn:aws:pca-connector-scep:us-west-2:000000000000:connector/fa9ce23c-aedb-47ef-94d6-505cf953adba.'
  $.ResourceType: value_mismatch — expected 'ConnectorArn', got 'Connector'
  Again the ARN shown is that run's value; the requirement is 'ConnectorArn was not found: ' + the ConnectorArn from the request + '.', and ResourceType = 'ConnectorArn'. The other steps of this same fixture — the read-path not-found refusals that expect the kind word — PASSED, which is what localises the defect to the create path.

Smithy consulted (services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/smithy-model/com-amazonaws-pcaconnectorscep-pcaconnectorscep.json): query=operation CreateConnector,CreateChallenge (both model ResourceNotFoundException httpError 404; neither models the Message text) and query=shape ResourceNotFoundException (Message/ResourceId/ResourceType all @required; ResourceType doc lists only Connector|Challenge).

Emulator source: state.rs:1036-1061 documents the deliberate coupling — "The word the sentence opens with and the word ResourceType carries are the SAME word — the TYPE of the resource that was not found" — and :1086 states "never the parameter it arrived in, which is no resource type", which is exactly the behaviour the recordings contradict for the create operations.

## Steps to Reproduce
Cause 1 (fixture pca-connector-scep-error-create-connector-bad-ca, step task#1):
1. POST /connectors (CreateConnector) with a CertificateAuthorityArn that matches the modelled acm-pca pattern for this partition/region/account but under which no certificate authority exists, plus any ClientToken.
2. Observe HTTP 404 ResourceNotFoundException with ResourceType 'CertificateAuthority' and Message 'CertificateAuthority was not found: <arn>.'
3. Expected: ResourceType 'CertificateAuthorityArn' and Message 'CertificateAuthorityArn was not found: <the CertificateAuthorityArn from the request>.'

Cause 2 (fixture pca-connector-scep-error-not-found-resources, step task#3):
1. POST /challenges (CreateChallenge) with a ConnectorArn matching the modelled connector pattern for which no connector exists.
2. Observe HTTP 404 ResourceNotFoundException with ResourceType 'Connector' and Message 'Connector was not found: <arn>.'
3. Expected: ResourceType 'ConnectorArn' and Message 'ConnectorArn was not found: <the ConnectorArn from the request>.'
4. Control that must not regress: the read paths in the same fixture (e.g. ListChallengeMetadata / GetConnector on a nonexistent ARN) must keep answering the resource-KIND word ('Connector', 'Challenge') in both fields — those steps pass today.

Re-replay both fixture steps above to confirm the fix; the status and error code already match, so assert on $.Message and $.ResourceType.
