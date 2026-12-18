Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-client-token-auth-flow-exclusive
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-client-token-auth-flow-exclusive
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|CreateUserPoolClient|4xx->4xx|$.message
Issue-Key: cognito-idp|UpdateUserPoolClient|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5b411c503ca19d77b54204d59fa91b59c7bbfe7d

# cognito-idp: the ALLOW_CLIENT_TOKEN_AUTH exclusivity refusal uses the wrong message

> _Note: this issue was identified against the code base at commit `5b411c503ca19d77b54204d59fa91b59c7bbfe7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPoolClient

## Description
Two causes, one shared fault: the refusal that enforces ALLOW_CLIENT_TOKEN_AUTH's mutual exclusivity with the user authentication flows carries the emulator's own prose instead of the sentence AWS emits. Status (400) and error type match on both steps; only the message diverges, and the message is a requirement.

Cause 1 of 2: CreateUserPoolClient.
AWS: Smithy CreateUserPoolClient.ExplicitAuthFlows -> ExplicitAuthFlowsListType; modelled error InvalidParameterException (client, httpError 400). When ALLOW_CLIENT_TOKEN_AUTH is listed together with user auth flows, the create is refused with HTTP 400 and the message 'ALLOW_CLIENT_TOKEN_AUTH is not a permitted ExplicitAuthFlow when user auth-flows are enabled.' — the whole sentence is fixed text for this error class, with the flow name and the member name ExplicitAuthFlow being the modelled identifiers, not per-run values.
Emulator: refuses with HTTP 400 but the message 'The ALLOW_CLIENT_TOKEN_AUTH flow is mutually exclusive with user authentication flows. It must be the only authentication flow that you configure for the app client.'
Why: clients and operators match on this message to tell this refusal apart from the other InvalidParameterException causes on CreateUserPoolClient (which all share status 400 and __type), so a different sentence breaks that discrimination and any log/assertion keyed on it.
Fix: CreateUserPoolClient's validation in the cognito-idp handler — emit AWS's sentence for the exclusivity refusal.
Traces: cognito-idp-client-token-auth-flow-exclusive#task#3.

Cause 2 of 2: UpdateUserPoolClient.
AWS: the same rule and the same message on the update path (InvalidParameterException, HTTP 400, 'ALLOW_CLIENT_TOKEN_AUTH is not a permitted ExplicitAuthFlow when user auth-flows are enabled.').
Emulator: the same substituted sentence as cause 1.
Why: as cause 1, for clients that reconfigure an existing app client.
Fix: UpdateUserPoolClient's validation (shared exclusivity check).
Traces: cognito-idp-client-token-auth-flow-exclusive#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 (status 400 and error type match; $.message diverges):
- CreateUserPoolClient (cognito-idp-client-token-auth-flow-exclusive#task#3): expected 'ALLOW_CLIENT_TOKEN_AUTH is not a permitted ExplicitAuthFlow when user auth-flows are enabled.', got 'The ALLOW_CLIENT_TOKEN_AUTH flow is mutually exclusive with user authentication flows. It must be the only authentication flow that you configure for the app client.'
- UpdateUserPoolClient (cognito-idp-client-token-auth-flow-exclusive#task#6): identical expected/actual pair.
Smithy: CreateUserPoolClient and UpdateUserPoolClient both take ExplicitAuthFlows (ExplicitAuthFlowsListType) and both model InvalidParameterException with httpError 400.

## Steps to Reproduce
1. Replay fixture cognito-idp-client-token-auth-flow-exclusive step task#3: CreateUserPoolClient with ExplicitAuthFlows containing ALLOW_CLIENT_TOKEN_AUTH alongside user auth flows must answer 400 InvalidParameterException with the message 'ALLOW_CLIENT_TOKEN_AUTH is not a permitted ExplicitAuthFlow when user auth-flows are enabled.'
2. Same fixture step task#6: the same request shape via UpdateUserPoolClient must answer with the same message.
