Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeartifact.ruby-repository-endpoint-follows-the-format-path-and-serves-its-gem-index codeartifact.authorization-token-needs-sts-bearer-permission-that-a-domain-policy-cannot-grant codeartifact.deploy-repository-behaves-with-external-connection
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact.ruby-repository-endpoint-follows-the-format-path-and-serves-its-gem-index|run#12|AssertionError|assert parts.hostname.split(".")[0] == f"{domain}-{ctx.account}", (
Issue-Key: codeartifact.authorization-token-needs-sts-bearer-permission-that-a-domain-policy-cannot-grant|run#38|AssertionError|assert endpoint.startswith("https://") and domain in endpoint and repository in endpoint, (
Issue-Key: codeartifact.deploy-repository-behaves-with-external-connection|run#8|AssertionError|assert domain_name in endpoint, f"domain {domain_name!r} not present in endpoint {endpoint!r}"
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 624e7f91844db1f059a4b764ed4d9f4a2ec53e51

# codeartifact: GetRepositoryEndpoint publishes the bare listener host as the URL authority, so the endpoint names neither the domain nor its owner account

> _Note: this issue was identified against the code base at commit `624e7f91844db1f059a4b764ed4d9f4a2ec53e51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRepositoryEndpoint

## Description
THIS ISSUE HAS 1 CAUSE; it must be closed before submitting.

Cause 1 of 1: the URL GetRepositoryEndpoint publishes carries no domain qualification at all — its authority is the emulator's bare listener host, instead of an authority whose leading DNS label is '<domain>-<domainOwner>'. The path shape is now correct ('/<format>/<repository>/'), but every variable part that identifies WHICH domain (and which owner account) the repository belongs to has been dropped from the URL. Failing checks: codeartifact.ruby-repository-endpoint-follows-the-format-path-and-serves-its-gem-index, codeartifact.authorization-token-needs-sts-bearer-permission-that-a-domain-policy-cannot-grant, codeartifact.deploy-repository-behaves-with-external-connection.

AWS: Smithy GetRepositoryEndpoint (com.amazonaws.codeartifact#CodeArtifactControlPlaneService) is GET /v1/repository/endpoint, success 200, with @required httpQuery inputs domain (DomainName, @length 2-50, @pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$), repository (RepositoryName, @length 2-100, @pattern ^[A-Za-z0-9][A-Za-z0-9._\-]{1,99}$) and format (PackageFormat enum, which includes npm and ruby), plus optional domain-owner (AccountId, @pattern ^[0-9]{12}$) and endpointType (EndpointType enum); output is GetRepositoryEndpointResult$repositoryEndpoint (String), documented only as "A string that specifies the URL of the returned endpoint". The model does not spell the URL out, so the URL shape is recorded behavior plus AWS's published package-manager configuration guidance (e.g. https://docs.aws.amazon.com/codeartifact/latest/ug/configure-use-rubygems-bundler.html): the URL is https://<domain>-<domainOwner>.d.codeartifact.<region>.amazonaws.com/<format>/<repository>/ — the domain name and the 12-digit domain owner form the LEADING DNS LABEL of the authority (joined by '-'), the region qualifies the authority, and the path is exactly /<format>/<repository>/ with a trailing slash. The fixed text of that template is the '-' join, the '.d.codeartifact.' / '.amazonaws.com' labels and the trailing slash; domain, domainOwner, region, format and repository are the only variable parts and are taken from the request and the domain's state. Two endpoints of the same repository must therefore differ only in the '/<format>/' segment.

Emulator: 200 with repositoryEndpoint = 'https://<listener-host>:<port>/<format>/<repository>/'. The replayed checks read e.g. a ruby endpoint whose hostname's first label was the bare listener host rather than '<domain>-<domainOwner>', and an npm endpoint that contained the repository name but not the domain name anywhere in the URL. The concrete host, port, generated domain/repository names and account in a run are per-environment values filling the template, not the requirement; the requirement the emulator breaks is that the domain and its owner account are absent from the announced URL entirely, so nothing in the URL distinguishes two same-named repositories in different domains.

Why: repositoryEndpoint is consumed as configuration, not merely asserted on. A client that hands the URL to npm/gem/bundler/pip and appends the documented data-plane suffixes, or that parses the endpoint to recover the domain, the domain owner or the region from the authority, reads the emulator's listener identity instead of the repository's identity; a caller holding a bearer token scoped to one domain cannot tell from the URL which domain it is addressing, and two repositories with the same name in different domains are announced on the SAME URL, which is indistinguishable to any consumer that keys configuration (registry entries, .npmrc / bundler sources, caches) by endpoint.

Fix: the endpoint/URL synthesis in the GetRepositoryEndpoint handler's response construction in the codeartifact service crate, together with the repository data-plane routing, which must answer on whatever authority is announced (route by the domain/owner label in the Host header rather than requiring an unqualified authority), and must honour endpointType.

Related issues that do NOT own these checks: fixed 20261217T013415Z-codeartifact-getrepositoryendpoint-publishes-the-format-repository-path-behind.md moved the '/_aws/codeartifact/<region>/ipv4/<domain>-<owner>' prefix out of the PATH, which is why the path assertion now passes, but it did not carry the domain/owner qualification into the AUTHORITY, which is the next requirement of the same endpoint and the one that now fails; this call is answered 200 (no refusal), so it is not reported as a reopening of that issue. Open 20261119T162524Z-codeartifact-wire-envelopes-diverge-digest-mismatch-publish-refused.md describes the same URL-shape divergence from the WIRE corpus (replay key codeartifact|GetRepositoryEndpoint|2xx->2xx|$.repositoryEndpoint); the three behavioral checks here were reported unowned, so they are filed with their own replay keys. The earlier fixed issues 20261109T130849Z / 20261109T164005Z / 20261111T051423Z removed the real-AWS d.codeartifact host because it was unserved — the fix for this cause must announce a domain/owner-qualified authority the emulator ACTUALLY serves, not merely restore an unreachable one.

Traces: codeartifact.ruby-repository-endpoint-follows-the-format-path-and-serves-its-gem-index (ruby endpoint host assertion), codeartifact.authorization-token-needs-sts-bearer-permission-that-a-domain-policy-cannot-grant (npm endpoint must name its own domain), codeartifact.deploy-repository-behaves-with-external-connection (CFN-deployed repository's npm endpoint must name its domain).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, 156/173 passed.

[mismatch] codeartifact.ruby-repository-endpoint-follows-the-format-path-and-serves-its-gem-index:
  check_codeartifact_ruby_repository_endpoint_follows_the_format_path_and_serves_its_gem_index.py, line 97:
    assert parts.hostname.split(".")[0] == f"{domain}-{ctx.account}"
  AssertionError: the ruby endpoint host is '127.0.0.1', expected it to start with the domain name and owner account

[mismatch] codeartifact.authorization-token-needs-sts-bearer-permission-that-a-domain-policy-cannot-grant:
  assert endpoint.startswith("https://") and domain in endpoint and repository in endpoint
  AssertionError: GetRepositoryEndpoint returned 'https://127.0.0.1:37075/npm/sim2real-ca-repo-5d233a2e5180/' for domain 'sim2real-ca-dom-3c6b2375a77f' repository 'sim2real-ca-repo-5d233a2e5180'; the granted session must be able to address its own repository

[mismatch] codeartifact.deploy-repository-behaves-with-external-connection:
  assert domain_name in endpoint
  AssertionError: domain 'sim2real-behav-cfndom-6b416b5f11c0' not present in endpoint 'https://127.0.0.1:33879/npm/sim2real-behav-cfnrepo-ae4a11d18c5b/'

Expected (AWS shape): 'https://<domain>-<domainOwner>.d.codeartifact.<region>.amazonaws.com/<format>/<repository>/' — the authority's leading DNS label is '<domain>-<domainOwner>' and the path is exactly '/<format>/<repository>/' with a trailing slash.
Actual (emulator): 'https://<listener-host>:<port>/<format>/<repository>/' — the authority is the bare listener host:port and the URL contains neither the domain name nor the owner account.
The hosts 127.0.0.1, the ports 37075/33879/43659, account 000000000000 and the generated names sim2real-* are those runs' values filling the template; they are not part of the requirement.

Not yet reached by the ruby check (blocked by the authority assertion, same operation/endpoint): equality of the ruby and npm endpoints modulo the '/<format>/<repo>/' segment; GET <endpoint>versions with header 'Authorization: Bearer <GetAuthorizationToken>' -> 200 with body b'---\n' (an empty compact index); the same GET with no Authorization header -> 401 with body {"errors":[{"detail":"Unauthenticated: request did not include an Authorization header. Please provide your credentials."}]} (that detail string is fixed text with no variable parts).

## Steps to Reproduce
1. create_domain(domain=D); create_repository(domain=D, repository=R) against the emulator.
2. ep = get_repository_endpoint(domain=D, repository=R, format='ruby')['repositoryEndpoint'].
3. urlsplit(ep): assert scheme == 'https', path == '/ruby/<R>/' (passes today) and hostname.split('.')[0] == '<D>-<domainOwner>'. Observe hostname '127.0.0.1' — the domain and owner account appear nowhere in the URL.
4. Repeat with format='npm' and assert the two URLs differ only in the '/npm/<R>/' vs '/ruby/<R>/' segment.
5. Create a SECOND domain D2 with a repository of the SAME name R, and compare its npm endpoint with D's: AWS returns two distinct URLs (different leading authority label), the emulator returns the same URL for both.
6. Same via CloudFormation: deploy AWS::CodeArtifact::Domain + AWS::CodeArtifact::Repository, then get_repository_endpoint(domain=D, repository=R, format='npm') and assert the domain name is present in the returned endpoint.
7. token = get_authorization_token(domain=D)['authorizationToken']; GET ep + 'versions' with 'Authorization: Bearer <token>' -> expect 200 body b'---\n'; the same GET with no Authorization -> expect 401 and body {"errors":[{"detail":"Unauthenticated: request did not include an Authorization header. Please provide your credentials."}]}.
