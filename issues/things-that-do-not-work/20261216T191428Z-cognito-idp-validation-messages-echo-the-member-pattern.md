Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-admin-revoke-user-session-parameter-refusals
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-admin-revoke-user-session-parameter-refusals cognito-idp-cimd-policy-lifecycle cognito-idp-describe-cimd-policy-id-constraint-violations
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|AdminRevokeUserSession|4xx->4xx|$.message
Issue-Key: cognito-idp|CreateCIMDPolicy|4xx->4xx|$.message
Issue-Key: cognito-idp|DescribeCIMDPolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5b411c503ca19d77b54204d59fa91b59c7bbfe7d

# cognito-idp: validation messages echo the member pattern without its anchors

> _Note: this issue was identified against the code base at commit `5b411c503ca19d77b54204d59fa91b59c7bbfe7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AdminRevokeUserSession

## Description
Three causes, one shared fault: when the framework-validation refusal quotes the regular expression a member must satisfy, the emulator strips the leading ^ and trailing $ from the pattern the model declares. Status (400) and error type (InvalidParameterException) are correct on all three; only the message text diverges, and the message is a requirement.

The message template AWS emits for this error class is "<n> validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" (for a member with several constraints, the clause list form shown in cause 2). Its fixed text is everything outside the angle brackets; its variable parts are the error count, the rejected value and the lowerCamel member name — taken from the request — and <pattern>, taken verbatim from the member's @pattern trait in the model, anchors included.

Cause 1 of 3: AdminRevokeUserSession.SessionId.
AWS: Smithy AdminRevokeUserSession.SessionId -> SessionIdType, @required, @length min 28 max 28, @pattern ^(tkn|sso)[a-z0-9]{25}$; error InvalidParameterException (400). The message echoes the pattern as ^(tkn|sso)[a-z0-9]{25}$.
Emulator: echoes (tkn|sso)[a-z0-9]{25} — anchors removed.
Why: a client that surfaces or re-uses the quoted pattern to pre-validate input accepts values the service will reject, because the unanchored expression matches any string containing a conforming substring.
Fix: the cognito-idp validation message formatter — emit the member's @pattern string verbatim.
Traces: cognito-idp-admin-revoke-user-session-parameter-refusals#task#6, #task#7.

Cause 2 of 3: CreateCIMDPolicy.URLPatterns member constraints.
AWS: the refusal lists every violated clause: "Member must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 12, Member must satisfy regular expression pattern: ^https://[!$-;=@-\[\]_a-z~]+$]" at 'uRLPatterns'.
Emulator: same clause list but the pattern clause reads https://[!$-;=@-\[\]_a-z~]+ — anchors removed.
Why: as cause 1; an unanchored https:// pattern also matches values that merely contain a URL.
Fix: as cause 1.
Traces: cognito-idp-cimd-policy-lifecycle#task#7.

Cause 3 of 3: DescribeCIMDPolicy.CIMDPolicyId.
AWS: Smithy DescribeCIMDPolicy.CIMDPolicyId -> CIMDPolicyIdType, @required, @length 1..64, @pattern ^[a-z0-9]+$; error InvalidParameterException (400). The message echoes ^[a-z0-9]+$ at 'cIMDPolicyId'.
Emulator: echoes [a-z0-9]+.
Why: as cause 1 — an uppercase id is rejected by the service but accepted by the pattern the service quoted.
Fix: as cause 1.
Traces: cognito-idp-describe-cimd-policy-id-constraint-violations#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 (status 400 and __type InvalidParameterException match; $.message diverges):
- AdminRevokeUserSession (cognito-idp-admin-revoke-user-session-parameter-refusals#task#6, 2 affected steps): expected "…at 'sessionId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(tkn|sso)[a-z0-9]{25}$", got "…Member must satisfy regular expression pattern: (tkn|sso)[a-z0-9]{25}".
- CreateCIMDPolicy (cognito-idp-cimd-policy-lifecycle#task#7): expected "…pattern: ^https://[!$-;=@-\\[\\]_a-z~]+$]", got "…pattern: https://[!$-;=@-\\[\\]_a-z~]+]".
- DescribeCIMDPolicy (cognito-idp-describe-cimd-policy-id-constraint-violations#task#7): expected "…at 'cIMDPolicyId' … pattern: ^[a-z0-9]+$", got "…pattern: [a-z0-9]+".
Smithy: SessionIdType @pattern ^(tkn|sso)[a-z0-9]{25}$ @length 28..28; CIMDPolicyIdType @pattern ^[a-z0-9]+$ @length 1..64 — both anchored in the model, and the recorded AWS messages echo them anchored.

## Steps to Reproduce
1. Replay cognito-idp-admin-revoke-user-session-parameter-refusals steps task#6/task#7: call AdminRevokeUserSession with an uppercase 28-character SessionId and compare the quoted pattern in $.message against the model's ^(tkn|sso)[a-z0-9]{25}$.
2. Replay cognito-idp-cimd-policy-lifecycle step task#7 (CreateCIMDPolicy with URLPatterns=['https://*']).
3. Replay cognito-idp-describe-cimd-policy-id-constraint-violations step task#7 (DescribeCIMDPolicy with CIMDPolicyId='ABCDEF0123456789').
