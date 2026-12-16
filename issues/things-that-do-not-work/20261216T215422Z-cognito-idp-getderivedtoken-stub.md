Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.derived-token-actor-on-impersonation-only-client-rejected cognito-idp.derived-token-confidential-client-without-secret-rejected cognito-idp.derived-token-from-client-without-oauth-rejected cognito-idp.derived-token-impersonation-issues-usable-access-token
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.derived-token-actor-on-impersonation-only-client-rejected|run#14|AssertionError|assert refused == (
Issue-Key: cognito-idp.derived-token-confidential-client-without-secret-rejected|run#18|AssertionError|assert got == ("NotAuthorizedException", "Invalid client or secret"), (
Issue-Key: cognito-idp.derived-token-from-client-without-oauth-rejected|run#17|AssertionError|assert got == ("NotAuthorizedException", "Client is not enabled for the requested flow"), (
Issue-Key: cognito-identity-provider|GetDerivedToken|NotImplemented
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# Implement cognito-idp GetDerivedToken: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDerivedToken

## Description
`GetDerivedToken` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/get_derived_token.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

4 recorded unit(s) fail on their `GetDerivedToken` call, so each one unblocks only when `GetDerivedToken` works: `cognito-idp.derived-token-actor-on-impersonation-only-client-rejected`, `cognito-idp.derived-token-confidential-client-without-secret-rejected`, `cognito-idp.derived-token-from-client-without-oauth-rejected`, `cognito-idp.derived-token-impersonation-issues-usable-access-token`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/get_derived_token.rs`. Replaying the corpus, the emulator refused the `GetDerivedToken` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_cognito_idp_derived_token_actor_on_impersonation_only_client_rejected.py", line 109, in run
    assert refused == (
           ^^^^^^^^^^^^
AssertionError: a delegation exchange on an impersonation-only client answered ('NotImplemented', 'operation GetDerivedToken is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the cognito-idp emulator
Call GetDerivedToken and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
