Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 29f501f973bce0e34e2a0b45895b80f1e01ed498

# CreateChallenge's 404 reports ResourceType "ConnectorArn", a value the member's own documentation excludes

_Filed: 2026-12-19T14:04:44Z_
_Operation: CreateChallenge | Class: error-response_

> _Note: this issue was identified against the code base at commit `29f501f973bce0e34e2a0b45895b80f1e01ed498`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

When `CreateChallenge` cannot resolve the connector its `ConnectorArn` names, it answers the modelled 404 `ResourceNotFoundException` with the required `ResourceType` member set to the string `"ConnectorArn"` — the name of the request MEMBER — instead of a resource type. The model documents that member as carrying one of exactly two values: "The resource type, which can be either Connector or Challenge." A client that branches on `ResourceType` (the only machine-readable half of this error besides `ResourceId`) therefore receives a word the API documentation says it cannot receive, and the SAME missing connector reached through `GetConnector` is reported as `Connector`, so one resource yields two different type words depending on the call.

The crate contradicts itself here too: `state.rs` quotes that very sentence as the closed vocabulary of `ResourceNotFoundException`, `ConflictException` and `ServiceQuotaExceededException`, models it as the `ResourceKind` type precisely so "a builder handed one of these cannot be handed a word this service does not speak", and honours it for the conflict and quota refusals — and then lets `NotFoundReference` put a request-member name into the same wire field for the two creates. The sibling caller `CreateConnector`'s `certificate_authority_not_found` has the same defect (it reports `ResourceType: "CertificateAuthorityArn"`), and both go through the one `not_found(word, resource_id)` builder, so the fix is in that builder's callers.

The `Message` sentence naming the offending member is a separate matter — the model fixes no wording for `Message`; what is wrong is the structured `ResourceType` field carrying a value outside its documented set.

## Evidence

Model (smithy_query query="doc" shape="ResourceNotFoundException" member="ResourceType"): "<p>The resource type, which can be either <code>Connector</code> or <code>Challenge</code>.</p>" — and the shape's three members are all required (smithy_query query="shape" shape="ResourceNotFoundException": `ResourceType` {"target": "String", "required": true}).

Handler, services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_challenge.rs:372-378:
```
fn not_found(connector_arn: &str) -> CreateChallengeError {
    CreateChallengeErrorModeled::ResourceNotFoundException(crate::state::reference_not_found(
        crate::state::NotFoundReference::ConnectorArn,
        connector_arn,
    ))
    .into()
}
```
The word reaches the wire field verbatim — src/state.rs:1049-1055:
```
fn not_found(word: &str, resource_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!("{word} was not found: {resource_id}."),
        resource_id: resource_id.to_string(),
        resource_type: word.to_string(),
    }
}
```
with src/state.rs:1017-1021 spelling that word: `Self::ConnectorArn => "ConnectorArn"`, and src/state.rs:1090-1092 doing the same for `CertificateAuthorityArn` (used by src/ops/create_connector.rs:532-537).

The crate's own statement of the rule it breaks — src/state.rs:77-93:
```
/// The resource KIND vocabulary the CONFLICT and QUOTA errors of this service speak, and the
/// NOT-FOUND of a call addressed AT one of its resources: the two kinds of resource it owns, as
/// `ResourceType`'s own doc spells them ("can be either `Connector` or `Challenge`" —
/// smithy_query: shapes ResourceNotFoundException, ConflictException,
/// ServiceQuotaExceededException).
```
and src/state.rs:95-100: "A kind is a type rather than a `&str` parameter because it is a closed vocabulary that reaches the wire: a builder handed one of these cannot be handed a word this service does not speak" — yet `reference_not_found` (src/state.rs:1075-1080) bypasses `ResourceKind` and writes a member name into the same field.

Test coverage pinning today's value (both must be updated by a fix): tests/all/not_found_subject_vocabulary.rs:52-57 lists `VOCABULARY` as the two kinds PLUS `CertificateAuthorityArn` and `ConnectorArn`, and lines 310-319 assert `ResourceType == "ConnectorArn"` for the challenge create; tests/all/error_resource_type_vocabulary.rs:331-338 asserts the same, while lines 323-329 of that file assert `Connector` for a `GetConnector` addressed at the identical missing ARN.

## Steps to Reproduce

1. Boot the emulator with this service mounted (as tests/all/harness.rs `new_router` does).
2. POST /challenges with body {"ConnectorArn": "arn:aws:pca-connector-scep:eu-west-2:000000000000:connector/11111111-2222-3333-4444-555555555555"} — a well-formed ARN for a connector that was never created.
3. Observe the 404 body: "__type": "ResourceNotFoundException", "ResourceId": "<the ARN>", "ResourceType": "ConnectorArn".
4. Expected per the member's own documentation ("can be either Connector or Challenge"): "ResourceType": "Connector" — which is what GET /connectors/<same ARN> already answers for the identical missing connector.
5. Same defect via CreateConnector: POST /connectors with {"CertificateAuthorityArn": "arn:aws:acm-pca:eu-west-2:000000000000:certificate-authority/11111111-2222-3333-4444-555555555555"} against an emulator whose Private CA holds no such CA returns "ResourceType": "CertificateAuthorityArn".
