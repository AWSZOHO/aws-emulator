Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: e4f8e359f29e509fb746568fda97f8c92ffbf914

# ResourceNotFoundException from the creates reports a request-member name in ResourceType, outside the member's documented domain

_Filed: 2026-12-14T09:58:51Z_
_Operation: CreateChallenge | Class: error-response_

> _Note: this issue was identified against the code base at commit `e4f8e359f29e509fb746568fda97f8c92ffbf914`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ResourceNotFoundException$ResourceType` is documented as a closed two-word domain: "The resource type, which can be either `Connector` or `Challenge`." The two create operations do not answer with either word when a reference they carry resolves to nothing: they put the NAME OF THE REQUEST MEMBER into that field instead.

`CreateChallenge` against a well-formed `ConnectorArn` that holds no connector answers `ResourceType: "ConnectorArn"` (and a `Message` opening with the same word); `CreateConnector` against a `CertificateAuthorityArn` Private CA does not hold answers `ResourceType: "CertificateAuthorityArn"`. A client that branches on the documented field — the stated purpose of modelling it as a closed vocabulary — sees a value the model says the field cannot carry, while the sibling READS of the very same ARNs (`GetConnector`, `GetChallengeMetadata`, `GetChallengePassword`) correctly report `Connector` / `Challenge` through `crate::state::resource_not_found`.

The crate is aware of the domain — it spells the two kinds out of that exact doc sentence in `ResourceKind` — and carves the creates out of it on purpose, so the fix is to the carve-out (`NotFoundSubject::Reference`), not to the shape builder. Note for the reviewer: `state.rs:1070` asserts "That is the RECORDED behaviour of these creates" without citing a recording, and the only reason the pinning tests state is a design inference about what the refusal is "about" (`not_found_subject_vocabulary.rs:15-18`, `error_resource_type_vocabulary.rs:14-17`), not a trace. If a recording really shows AWS answering `ConnectorArn` here, this should be closed as fidelity-correct and the carve-out documented with that recording.

## Evidence

Model (closed domain), smithy_query doc shape=ResourceNotFoundException member=ResourceType:
  "The resource type, which can be either <code>Connector</code> or <code>Challenge</code>."

Handler side — the word written into that member is a REQUEST MEMBER name:
- services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_challenge.rs:377-383
  `fn not_found(connector_arn: &str) -> CreateChallengeError {`
  `    CreateChallengeErrorModeled::ResourceNotFoundException(crate::state::reference_not_found(`
  `        crate::state::InputMember::ConnectorArn,` ...
- services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_connector.rs:528-534
  `reference_not_found(crate::state::InputMember::CertificateAuthorityArn, certificate_authority_arn)`
- services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1073-1075
  `pub fn reference_not_found(member: InputMember, resource_arn: &str) -> ResourceNotFoundException {`
  `    not_found(NotFoundSubject::Reference(member), resource_arn)`
- services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1038-1044
  `fn not_found(subject: NotFoundSubject, resource_id: &str) -> ResourceNotFoundException {`
  `    let word = subject.as_str();` ... `resource_type: word.to_string(),`
- services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1009-1010
  `Self::Resource(kind) => kind.as_str(),`
  `Self::Reference(member) => member.as_str(),`
- services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:154-157 — `InputMember::as_str` yields `"CertificateAuthorityArn"`, `"ConnectorArn"`, `"ChallengeArn"`.

The crate quotes the same closed domain for this member while carving the creates out of it:
- services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:76-87
  "as `ResourceType`'s own doc spells them (\"can be either `Connector` or `Challenge`\" — the same domain in each of the three error shapes that model that member…)"
  "The one refusal that is not about a resource of this service … reports that member's name ([`reference_not_found`])."

Test coverage that pins the current words (and the reason it states):
- tests/all/not_found_subject_vocabulary.rs:59-66 — `const VOCABULARY: &[&str] = &[KIND_CONNECTOR, KIND_CHALLENGE, MEMBER_CERTIFICATE_AUTHORITY_ARN, MEMBER_CONNECTOR_ARN];`
- tests/all/error_resource_type_vocabulary.rs:50-57 — the same four words, reason given as "it is about the request member that carried the reference" (lines 14-17), citing the operations' models rather than a recording.

## Steps to Reproduce

1. Boot the emulator and sign a request for any Region (e.g. eu-west-2).
2. POST /challenges with body {"ConnectorArn": "arn:aws:pca-connector-scep:eu-west-2:000000000000:connector/11111111-1111-1111-1111-111111111111"} — a well-formed ARN no connector was created under.
3. Observe the 404 body: `ResourceType` is "ConnectorArn" and `Message` is "ConnectorArn was not found: arn:…" — the model documents `ResourceType` as "either Connector or Challenge".
4. Contrast with GET /connectors/<same ARN>, which answers `ResourceType: "Connector"` for the same missing resource (crate::state::resource_not_found).
5. Same shape of divergence for CreateConnector: POST /connectors with a CertificateAuthorityArn Private CA does not hold answers `ResourceType: "CertificateAuthorityArn"`.
