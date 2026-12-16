Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeartifact__iam__sts.bearer-token-grant-conditioned-on-another-service-name-denied
Issue-Key: codeartifact__iam__sts.bearer-token-grant-conditioned-on-another-service-name-denied|_wait_for#29|AssertionError|raise AssertionError(f"still waiting for {about} after {budget_s:.0f}s; got {got!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# codeartifact: the sts:AWSServiceName condition key is never satisfied, so a bearer-token grant conditioned on codeartifact.amazonaws.com leaves GetAuthorizationToken denied forever

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAuthorizationToken

## Description
Cause 1 of 1 — an Allow of sts:GetServiceBearerToken conditioned on StringEquals sts:AWSServiceName = "codeartifact.amazonaws.com" does not authorize CodeArtifact's GetAuthorizationToken.
AWS: GetAuthorizationToken makes CodeArtifact request a service bearer token for the caller, so the caller needs codeartifact:GetAuthorizationToken plus sts:GetServiceBearerToken; AWS sets the sts:AWSServiceName request key to the service asking for the token, so a grant conditioned on codeartifact.amazonaws.com matches and the call returns a token (a five-segment base64url JWE plus an expiration). A grant conditioned on another service's name does not match and the call stays refused with AccessDeniedException. Recorded behavior only (condition-key evaluation is not in the Smithy model).
Emulator: the negative half is right — with the condition naming another service the call is refused with AccessDeniedException. But after the inline policy is rewritten to name codeartifact.amazonaws.com, the identical call keeps answering ('AccessDeniedException', 'User: <session arn> is not authorized to perform: sts:GetServiceBearerToken on resource: <session arn> because no identity-based policy allows the sts:GetServiceBearerToken action') for the whole 10 s+ settle window: the conditioned Allow never matches, i.e. sts:AWSServiceName is not populated for the request (and the denial names the caller's own session ARN as the resource rather than the service being asked for).
Why: the documented least-privilege policy for CodeArtifact login (an sts:GetServiceBearerToken grant scoped by sts:AWSServiceName) can never work against the emulator — a client following AWS's own example is permanently denied, and cannot tell a policy error from a missing condition key.
Fix: the STS authorization path for GetServiceBearerToken (request-context population of sts:AWSServiceName when another service requests a bearer token on the caller's behalf), reached from codeartifact's GetAuthorizationToken handler.
Traces: codeartifact__iam__sts.bearer-token-grant-conditioned-on-another-service-name-denied

## Evidence
AssertionError: still waiting for the grant conditioned on 'codeartifact.amazonaws.com' after 10s; got ('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<role>/token-minter is not authorized to perform: sts:GetServiceBearerToken on resource: arn:aws:sts::<account>:assumed-role/<role>/token-minter because no identity-based policy allows the sts:GetServiceBearerToken action'). Expected: a token response whose authorizationToken is five dot-separated base64url segments with an 'alg'/'enc' protected header and an expiration at durationSeconds from now. The negative phase of the same check (condition naming another service) passed, so the policy plumbing is otherwise live.

## Steps to Reproduce
1. CreateDomain; create a role trusted by the account whose inline policy allows codeartifact:GetAuthorizationToken on * and sts:GetServiceBearerToken on * with Condition StringEquals sts:AWSServiceName = <some other service>.
2. AssumeRole and call codeartifact GetAuthorizationToken — correctly refused with AccessDeniedException naming sts:GetServiceBearerToken.
3. Rewrite the inline policy with sts:AWSServiceName = "codeartifact.amazonaws.com" and repeat the identical call. Observe the same AccessDeniedException instead of a token.
