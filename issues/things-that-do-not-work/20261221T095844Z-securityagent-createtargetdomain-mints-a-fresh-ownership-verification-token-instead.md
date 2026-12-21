Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-target-domain-tagging-and-errors
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-target-domain-tagging-and-errors
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|CreateTargetDomain|2xx->2xx|$.verificationDetails.httpRoute.token
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 697c1e1dccf9b8031cfa47c2e6d3d31f6b5180e5

# CreateTargetDomain mints a fresh ownership-verification token instead of the account's existing challenge for that domain name

> _Note: this issue was identified against the code base at commit `697c1e1dccf9b8031cfa47c2e6d3d31f6b5180e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTargetDomain

## Description
Cause 1 of 1: CreateTargetDomain's `verificationDetails.httpRoute.token` is not the ownership-verification challenge the account already holds for the registered domain name — the emulator answers with a newly minted value instead, so the token a client was told to publish for that domain name does not survive a later registration of the same name.

AWS: Smithy (services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json): CreateTargetDomain -> CreateTargetDomainOutput.verificationDetails (VerificationDetails) -> httpRoute (HttpVerification { token: String, routePath: String }); the model documents verificationDetails as "The verification details for the target domain, including the verification token and instructions" and HttpVerification.token as the value that must be served at routePath. The model pins no value, so the token's IDENTITY is recorded behavior only: the recording binds this response field to the corpus variable `{{http_route_token_2}}`, i.e. the challenge value the account already holds for that domain name, and expects the registration to report THAT value rather than a new one. HTTP status is 200 on both sides; no error code is involved. The requirement is the invariant, not the literal digest: for one account, a registration of a domain name the account already holds a challenge for reports the SAME httpRoute/dnsTxt token (per the normalized domain name — case-insensitive, trailing dot ignored), whatever DomainVerificationMethod either registration chose; two DIFFERENT domain names never share a token.

Emulator: replay step securityagent-target-domain-tagging-and-errors#setup#1 answered 200 with `$.verificationDetails.httpRoute.token` set to a freshly drawn 64-lowercase-hex digest instead of the token already bound for that domain name (replay detail: "$.verificationDetails.httpRoute.token: value_mismatch (expected '{{http_route_token_2}}', got '<64-hex digest>')"). Only this one member diverges; targetDomainId, domainName, verificationStatus, routePath and the status reason all matched, so the defect is confined to how the token is resolved, not to the shape of the response.

Why: HTTP_ROUTE (and DNS_TXT) verification works by the owner PUBLISHING the token — the emulator's own docs for this path put the document at `.well-known/aws/securityagent-domain-verification.json` with a fixed, token-free route path, so the token itself is the only thing that distinguishes a published challenge. A client that published the challenge for an earlier registration of the same domain and then registers it again (the tagging/error flow this fixture exercises) is handed a token that no longer matches what is served at the route, so VerifyTargetDomain can never succeed against the document the owner already published. Clients that cache the challenge per domain name, or that register a name twice to re-tag it, silently break.

Fix: the token-resolution path behind CreateTargetDomain's handler, not its serializer. The handler at services/service-com-amazonaws-securityagent-securityagent/src/ops/create_target_domain.rs:243 takes the token from `state.mint_target_domain_identity(&input.target_domain_name)`, which delegates to `ComAmazonawsSecurityagentSecurityagentState::domain_verification_token` in services/service-com-amazonaws-securityagent-securityagent/src/state.rs:2355 and the `domain_verification_tokens` registry declared at state.rs:2152 (keyed through `normalized_domain_name`, state.rs:2996). The registry lookup must hit for a domain name the account has registered before — including across the earlier registration in the corpus that bound this value — rather than falling through to `IdentifierMint::next_secret(VERIFICATION_TOKEN_CONTEXT)` (state.rs:2027), whose draw mixes a never-reused sequence number and the wall-clock instant and is therefore different on every call. Check both that the registry entry is written and read under the same normalized key and that it is not dropped between registrations (the pruning branch at state.rs:2360 retains only names with a live registration, so a token is lost as soon as the prior registration is deleted, which contradicts the documented intent that "a published challenge stays valid across a deregistration").

Related but NOT covering this: open issue 20261108T133019Z-securityagent-verifytargetdomain-stays-pending-and-omits-arn-ownerid-verificationstatus.md concerns VerifyTargetDomain's terminal status and missing members; it carries no replay key for this CreateTargetDomain step and says nothing about token resolution.

Traces: securityagent-target-domain-tagging-and-errors#setup#1 (CreateTargetDomain, verdict mismatch, expected 200 / actual 200, diverging key $.verificationDetails.httpRoute.token).

## Evidence
Replay cluster (service=securityagent|CreateTargetDomain|status=200->200|keys=$.verificationDetails.httpRoute.token), fixture securityagent-target-domain-tagging-and-errors, step setup#1, affected_count 1:

  Expected (recorded): HTTP 200, $.verificationDetails.httpRoute.token == {{http_route_token_2}}
                       (the ownership-verification challenge already bound to that domain name)
  Actual (emulator):   HTTP 200, $.verificationDetails.httpRoute.token == a freshly minted
                       64-lowercase-hex digest unrelated to that domain's existing challenge

Detail verbatim: "$.verificationDetails.httpRoute.token: value_mismatch (expected '{{http_route_token_2}}', got 'a249c46b113fa6b82caad0cc1fb07f5f8b4850ff8391b2f9c8706b93fd4e6a1b')". The hex digest is this run's value and is NOT the requirement; the requirement is that the member equal the token the account already holds for the normalized domain name. Every other member of the 200 matched.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus).
2. Look at fixture securityagent-target-domain-tagging-and-errors, step setup#1 (CreateTargetDomain).
3. By hand: POST /CreateTargetDomain with {"targetDomainName": "<name>", "verificationMethod": "HTTP_ROUTE"} and record $.verificationDetails.httpRoute.token.
4. POST /CreateTargetDomain again for the SAME domain name (any verificationMethod; also try the trailing-dot and mixed-case spellings of it).
5. Observe the second 200 carries a different httpRoute.token than step 3; AWS reports the same challenge value for every registration of one domain name by one account.
