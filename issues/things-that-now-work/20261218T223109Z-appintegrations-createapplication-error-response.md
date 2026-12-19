Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 335e5b77ecc6ccc2e3f8ffbdcdf3625b7aaa07cb

# CreateApplication checks the stored-name collision before the AuthConfig rule its sibling update checks first, breaking the precedence rule this crate states and pins

_Filed: 2026-12-18T22:31:09Z_
_Operation: CreateApplication | Class: error-response_

> _Note: this issue was identified against the code base at commit `335e5b77ecc6ccc2e3f8ffbdcdf3625b7aaa07cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateApplication` and `UpdateApplication` share one `AuthConfig` rule (`crate::state::auth_config_problem`) and both say so in their own comments. `UpdateApplication` states the ORDER that rule is applied in as a principle — the request is judged before the state it would collide with, because "a request that is invalid in itself is invalid whatever else is stored" — and runs the shared check BEFORE the (Namespace, Name) duplicate lookup. A test in this crate pins exactly that ordering.

`CreateApplication` runs the two checks the other way round: the (Namespace, Name) duplicate lookup against stored state comes first (src/ops/create_application.rs:235-246) and the shared `auth_config_problem` call only afterwards (src/ops/create_application.rs:253-264) — while its own comment on that call claims it is "The same shared rule the update applies". So a create that both reuses a taken (Namespace, Name) pair AND carries an `AuthConfig` the model forbids is refused with the name-clash sentence, while the mirrored PATCH is refused with the AuthConfig sentence the pinned rule demands. The two write paths of the same resource therefore disagree about which of the two refusals a caller is told about, even though both claim to apply one shared rule, and the create's answer never names the member the caller must actually fix before the request can ever succeed.

## Evidence

The principle, stated in the sibling handler — services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/ops/update_application.rs:192-197:

        // The same shared rule the create applies, so the two cannot disagree about which
        // members an `AuthConfig` may carry. It judges the REQUEST rather than the stored
        // resource, so it runs before the state the request would collide with is read: a
        // request that is invalid in itself is invalid whatever else is stored. Nothing is
        // written either way, so a refused update leaves the record, timestamp included,
        // as it was.

and the order that comment describes, with the `auth_config_problem` call at update_application.rs:198-209 and the duplicate-name lookup only afterwards at update_application.rs:223-241:

        if let Some(name) = input.name.as_deref() {
            let namespace = state
                .applications
                .get(&id)

The create reverses it — services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/ops/create_application.rs:233-246, the STORED-state collision first:

        // An application's identity is its (`Namespace`, `Name`) pair, so a create whose
        // pair is taken is refused and persists nothing.
        if state
            .applications
            .values()
            .any(|record| record.namespace == input.namespace && record.name == input.name)
        {
            return Err(CreateApplicationErrorModeled::InvalidRequestException(
                InvalidRequestException {
                    message: Some(NAME_ALREADY_IN_USE.to_string()),
                },
            )
            .into());
        }

and only then the shared request-level rule it claims to apply identically — create_application.rs:248-257:

        // Which members an authentication setting may carry is checked before anything is
        // written, ... The same shared rule the update applies
        // ([`crate::state::auth_config_problem`]), reported as the modelled
        // `InvalidRequestException` naming the member and the constraint it broke.
        if let Some(problem) = input
            .auth_config
            .as_ref()
            .and_then(crate::state::auth_config_problem)

Test coverage: the rule is PINNED for the update and for the update only — services/service-com-amazonaws-appintegrations-amazonappintegrationservice/tests/all/application_auth_config.rs:250-286:

    /// RULE: the request is judged before the state it would collide with, so an update
    /// that is invalid in itself is refused as an invalid request whatever else is stored —
    /// here a PATCH that both renames onto a name another application already holds and
    /// carries a forbidden `AuthConfig`.
    #[tokio::test]
    async fn an_update_invalid_in_itself_is_refused_before_the_state_it_collides_with() {
    ...
        "expected the invalid AuthConfig to be reported rather than the name clash, got {} / {:?} \

No test sends a CREATE that is both a duplicate and carries an illegal `AuthConfig`: `a_create_whose_auth_config_breaks_the_model_is_refused_and_persists_nothing` (application_auth_config.rs:210-218) names a fresh `illegal-{index}` application per case, so the duplicate branch is never reached and nothing pins the create's ordering.

## Steps to Reproduce

1. POST /applications with {"Name":"taken-name","Namespace":"ns","ApplicationSourceConfig":{"ExternalUrlConfig":{"AccessUrl":"https://example.com/a"}},"AuthConfig":{"AuthType":"CONNECT_JWT"}} — HTTP 200.
2. POST /applications again with the SAME Name and Namespace and an AuthConfig the model forbids: {"AuthType":"CONNECT_JWT","CredentialProviderIdentifier":"arn:aws:secretsmanager:us-east-1:123456789012:secret:x"} — observe HTTP 400 InvalidRequestException whose message is "Application name is invalid. Name already in use." (src/ops/create_application.rs:133), i.e. the stored-state collision, with the forbidden AuthConfig never reported.
3. Compare the mirrored update: create a second application "renamed" in the same namespace, then PATCH /applications/{Arn} with {"Name":"taken-name","AuthConfig":{"AuthType":"CONNECT_JWT","CredentialProviderIdentifier":"arn:..."}} — the refusal names the AuthConfig, not the name clash (pinned by tests/all/application_auth_config.rs:278-286).
4. Observe that the two write paths order the same two checks oppositely although src/ops/create_application.rs:251 and src/ops/update_application.rs:192 both state they apply one shared rule.
