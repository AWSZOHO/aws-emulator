Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.cimd-policy-for-another-pools-app-client-rejected cognito-idp.cimd-policy-parallel-creates-refuse-only-as-concurrent-modification cognito-idp.openid-discovery-advertises-cimd-support-only-while-a-policy-exists
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.cimd-policy-for-another-pools-app-client-rejected|run#6|AssertionError|assert code == "ResourceNotFoundException", (
Issue-Key: cognito-idp.cimd-policy-parallel-creates-refuse-only-as-concurrent-modification|run#11|AssertionError|assert winners, f"none of {_RACERS} simultaneous creates succeeded; refusals: {sorted(set(losers.values()))!r}"
Issue-Key: cognito-identity-provider|CreateCIMDPolicy|NotImplemented
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# Implement cognito-idp CreateCIMDPolicy: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCIMDPolicy

## Description
`CreateCIMDPolicy` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/create_cimd_policy.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `CreateCIMDPolicy` call, so each one unblocks only when `CreateCIMDPolicy` works: `cognito-idp.cimd-policy-for-another-pools-app-client-rejected`, `cognito-idp.cimd-policy-parallel-creates-refuse-only-as-concurrent-modification`, `cognito-idp.openid-discovery-advertises-cimd-support-only-while-a-policy-exists`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/create_cimd_policy.rs`. Replaying the corpus, the emulator refused the `CreateCIMDPolicy` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_cognito_idp_cimd_policy_for_another_pools_app_client_rejected.py", line 81, in run
    assert code == "ResourceNotFoundException", (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: a policy naming another pool's app client was refused with 'NotImplemented': 'operation CreateCIMDPolicy is scaffolded but not implemented in this emulator'

## Steps to Reproduce
Boot the cognito-idp emulator
Call CreateCIMDPolicy and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
