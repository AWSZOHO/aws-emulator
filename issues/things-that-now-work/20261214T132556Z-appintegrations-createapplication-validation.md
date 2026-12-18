Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 1679840d9528b6596fa60cb1b71a7c02b1290513

# CreateApplication persists an AuthConfig whose members break the model's documented AuthType rules

_Filed: 2026-12-14T13:25:56Z_
_Operation: CreateApplication | Class: validation_

> _Note: this issue was identified against the code base at commit `1679840d9528b6596fa60cb1b71a7c02b1290513`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model documents three member-level rules INSIDE `AuthConfig` that constrain which members may travel together: `CredentialProviderIdentifier` is forbidden with `AuthType: CONNECT_JWT`, `AudienceOverride` is allowed ONLY with `AuthType: CONNECT_JWT`, and an `AudienceOverride` value may not contain `connect.amazonaws.com`. `CreateApplication` reads none of them: it moves `input.auth_config` into the stored record unchecked, answers 200, and `GetApplication` reports the contradictory configuration back as if the service had accepted it.

This is a check the crate skips, not a capability it lacks: this same crate already enforces an analogous documented cross-member rule for another configuration shape through one shared helper, `crate::state::execution_configuration_problem`, which `CreateDataIntegrationAssociation` and `UpdateDataIntegrationAssociation` both call before anything is written and report as the modelled `InvalidRequestException` (HTTP 400) — the exact error `CreateApplication` also models. There is no helper, no call, and no comment for `AuthConfig`; the only code in the crate that touches its members is the `SameValue` comparison used to decide whether an update moved the clock.

`UpdateApplication` binds the same `AuthConfig` member and stores it with the same absence of checks (`src/ops/update_application.rs:291-298`), so the fix belongs in one shared helper applied by both paths; it is described here on the create because that is the path that first persists the value.

OUT OF SCOPE deliberately: the fourth sentence in the same shape, `AuthType`'s "You must specify an authentication type for A2A_SERVER applications". An existing test creates an `A2A_SERVER` application with no `AuthConfig` at all and asserts HTTP 200 (`tests/all/applications.rs:400-422`), so that sub-rule should not be changed under this issue.

## Evidence

Smithy, `smithy_query(query="shape", shape="AuthConfig")` — `com.amazonaws.appintegrations#AuthConfig` member docs, verbatim:

- `CredentialProviderIdentifier`: "The ARN of the Secrets Manager secret that stores the credentials. The secret must be accessible to Connect Customer. You must specify this ARN when `AuthType` is `API_KEY`. Don't specify it when `AuthType` is `CONNECT_JWT`."
- `AudienceOverride`: "The value that Connect Customer uses as the audience (`aud`) claim of the JSON Web Token (JWT) that it issues. You can specify this parameter only when `AuthType` is `CONNECT_JWT`. If you don't specify it, the audience is the `AccessUrl` of the application. The value can't contain `connect.amazonaws.com`."

Handler, `src/ops/create_application.rs:291-299` — the member is stored with no inspection of the combination:

            application_type: input
                .application_type
                .unwrap_or_else(|| crate::state::assigned_application_type(input.is_service).to_string()),
            auth_config: input.auth_config,
            client_token: input.client_token.clone(),

Nothing earlier in `handle` looks at `auth_config`: the only pre-write checks are the idempotency replay (`src/ops/create_application.rs:216-227`), the (Namespace, Name) duplicate (`:231-242`) and the store ceiling (`:244-261`).

The precedent the crate already has for a documented cross-member rule — `src/state.rs:696-711`:

    /// Why `config` is not a valid `ExecutionConfiguration`, or `None` when it is.
    ///
    /// ONE rule, shared by the create and the update of an association so the two cannot
    /// disagree: `ExecutionMode` ("the mode for data import/export execution") selects which
    /// nested configuration the association runs on, so exactly the block belonging to the
    /// named mode has to be there
    ...
    pub fn execution_configuration_problem(config: &ExecutionConfiguration) -> Option<String> {

called before the write in `src/ops/create_data_integration_association.rs:253-257`:

        if let Some(problem) = input
            .execution_configuration
            .as_ref()
            .and_then(crate::state::execution_configuration_problem)

and in `src/ops/update_data_integration_association.rs:188-199`, both reporting it as the modelled `InvalidRequestException`. `CreateApplication` models the same error (`src/ops/create_application.rs:148` `InvalidRequestException(InvalidRequestException),`).

Test coverage: the only `AuthConfig` values any test sends are LEGAL ones — `tests/all/applications.rs:150-153` (`"AuthType": "CONNECT_JWT", "AudienceOverride": "https://audience.example.com"`), `tests/all/application_updates.rs:138-141` and `:270`, `tests/all/application_deletion.rs:145` (`{ "AuthType": "CONNECT_JWT" }`). No test sends `CONNECT_JWT` together with `CredentialProviderIdentifier`, `API_KEY` together with `AudienceOverride`, or an `AudienceOverride` containing `connect.amazonaws.com`, so nothing pins the permissive behaviour.

## Steps to Reproduce

1. POST /applications with body {"Name":"jwt-with-secret","Namespace":"ns","ApplicationSourceConfig":{"ExternalUrlConfig":{"AccessUrl":"https://example.com/a"}},"AuthConfig":{"AuthType":"CONNECT_JWT","CredentialProviderIdentifier":"arn:aws:secretsmanager:us-east-1:123456789012:secret:x"}} — observe HTTP 200 and a minted Id. Expected: the documented rule "Don't specify it when AuthType is CONNECT_JWT" is enforced, i.e. the modelled InvalidRequestException (HTTP 400) and nothing persisted.
2. GET /applications/{Id} — the stored application reports both AuthType CONNECT_JWT and the CredentialProviderIdentifier, a combination the model forbids.
3. POST /applications with AuthConfig {"AuthType":"API_KEY","CredentialProviderIdentifier":"arn:aws:secretsmanager:us-east-1:123456789012:secret:x","AudienceOverride":"https://aud.example.com"} — observe HTTP 200. Expected per "You can specify this parameter only when AuthType is CONNECT_JWT": InvalidRequestException.
4. POST /applications with AuthConfig {"AuthType":"CONNECT_JWT","AudienceOverride":"https://connect.amazonaws.com/x"} — observe HTTP 200. Expected per "The value can't contain connect.amazonaws.com": InvalidRequestException.
5. PATCH /applications/{Arn} with the same illegal AuthConfig bodies — observe HTTP 200 as well (src/ops/update_application.rs:291-298), confirming both write paths share the gap.
