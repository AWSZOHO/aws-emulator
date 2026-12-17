Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeartifact.ruby-repository-endpoint-follows-the-format-path-and-serves-its-gem-index
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact.ruby-repository-endpoint-follows-the-format-path-and-serves-its-gem-index|run#11|AssertionError|assert parts.scheme == "https" and parts.path == f"/ruby/{repo}/", (
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# codeartifact: GetRepositoryEndpoint publishes the format/repository path behind an /_aws/codeartifact/<region>/ipv4/<domain>-<owner> route prefix instead of qualifying the authority

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRepositoryEndpoint

## Description
THIS ISSUE HAS 1 CAUSE; it must be closed before submitting.

Cause 1 of 1: the URL GetRepositoryEndpoint publishes does not have AWS's path shape — the domain, domain owner and region have been moved out of the URL authority into a synthetic path prefix, so the endpoint's path is not /<format>/<repository>/.

AWS: Smithy GetRepositoryEndpoint (com.amazonaws.codeartifact#CodeArtifactControlPlaneService) is GET /v1/repository/endpoint, success 200, with @required httpQuery inputs domain (DomainName, @length 2-50, @pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$), repository (RepositoryName, @length 2-100, @pattern ^[A-Za-z0-9][A-Za-z0-9._\-]{1,99}$) and format (PackageFormat enum, which includes ruby), optional domain-owner (AccountId, ^[0-9]{12}$) and endpointType (EndpointType enum); output GetRepositoryEndpointResult$repositoryEndpoint (String), documented only as "A string that specifies the URL of the returned endpoint". The model does not spell the URL out, so the shape is recorded behavior plus AWS's published RubyGems/Bundler configuration guidance (https://docs.aws.amazon.com/codeartifact/latest/ug/configure-use-rubygems-bundler.html): the URL is https://<domain>-<domainOwner>.d.codeartifact.<region>.amazonaws.com/<format>/<repository>/ — the domain name and the 12-digit domain owner are the LEADING DNS LABEL of the authority (joined by '-'), the region qualifies the authority, and the path is exactly /<format>/<repository>/ with a trailing slash. domain, domainOwner, region, format and repository are the only variable parts, taken from the request and the domain's state; package managers then append the data-plane suffixes to that URL verbatim (for ruby, <endpoint>versions and <endpoint>info/<gem> of the compact index).

Emulator: 200 with repositoryEndpoint = '<scheme>://<host>:<port>/_aws/codeartifact/<region>/ipv4/<domain>-<domainOwner>/<format>/<repository>/'. The replayed check read a ruby endpoint whose path was '/_aws/codeartifact/us-west-2/ipv4/<domain>-<owner>/ruby/<repo>/' where the path must be '/ruby/<repo>/', and whose authority's leading label is the bare listener host rather than '<domain>-<domainOwner>'. The concrete host, port and generated domain/repository names in that run are per-environment values and are not the requirement; the requirement the emulator breaks is that /_aws/codeartifact/<region>/ipv4/<domain>-<domainOwner> is inserted ahead of the modeled /<format>/<repository>/ path and the domain/owner qualification is not carried in the authority. Because the check fails on the first assertion, the remaining requirements of this endpoint are not yet observed and must also hold once the shape is fixed: the ruby URL equals the npm URL with only the /npm/<repo>/ segment replaced by /ruby/<repo>/; GET <endpoint>versions with an Authorization: Bearer <GetAuthorizationToken> header answers 200 with an empty compact index body '---\n'; and the same GET with no Authorization header answers 401 with body {"errors":[{"detail":"Unauthenticated: request did not include an Authorization header. Please provide your credentials."}]} (that detail string is fixed text, with no variable parts).

Why: repositoryEndpoint is consumed as configuration, not just asserted on. A client that hands the URL to bundler/gem (or npm/pip/twine for the other formats) and appends the documented data-plane suffixes builds requests against a prefix that is not part of the API, and any consumer that parses the endpoint to recover the domain, the domain owner or the region from the authority reads the listener host instead. Tooling that round-trips the endpoint between formats by rewriting only the /<format>/ segment also breaks, since the format now appears after four synthetic segments.

Fix: the endpoint/URL synthesis in the GetRepositoryEndpoint handler's response construction in the codeartifact service crate, together with the repository data-plane routing, which must answer on whatever authority is announced so the /_aws/codeartifact/.../ipv4/... prefix is not needed to route (announce the domain-owner qualification in the authority and keep the path exactly /<format>/<repository>/), honouring endpointType.

Related issues that do NOT own this check: open 20261119T162524Z-codeartifact-wire-envelopes-diverge-digest-mismatch-publish-refused.md describes the same URL-shape divergence from the WIRE corpus (replay key codeartifact|GetRepositoryEndpoint|2xx->2xx|$.repositoryEndpoint); this behavioral check was reported unowned, so it is filed here with its own replay key. The earlier fixed issues 20261109T130849Z / 20261109T164005Z / 20261111T051423Z moved the authority off the real-AWS d.codeartifact host; this call is served 200 (no refusal), so this is not a reopening of those — it is the path/authority shape that replaced them.

Traces: codeartifact.ruby-repository-endpoint-follows-the-format-path-and-serves-its-gem-index.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, 123/173 passed. [mismatch] codeartifact.ruby-repository-endpoint-follows-the-format-path-and-serves-its-gem-index:

  check_codeartifact_ruby_repository_endpoint_follows_the_format_path_and_serves_its_gem_index.py, line 94:
    assert parts.scheme == "https" and parts.path == f"/ruby/{repo}/"
  AssertionError: the ruby endpoint is 'https://127.0.0.1:43659/_aws/codeartifact/us-west-2/ipv4/sim2real-rbep-b2e3c4fb90e7-000000000000/ruby/sim2real-rbep-gems-a40f4a303683/', expected an https URL with path /ruby/sim2real-rbep-gems-a40f4a303683/

Expected (AWS shape): authority '<domain>-<domainOwner>.d.codeartifact.<region>.amazonaws.com' (leading DNS label '<domain>-<domainOwner>'), URL path exactly '/ruby/<repository>/' with trailing slash.
Actual (emulator): authority is the bare listener host:port and the path is '/_aws/codeartifact/<region>/ipv4/<domain>-<domainOwner>/ruby/<repository>/'.
The host 127.0.0.1, port 43659 and the generated names sim2real-rbep-b2e3c4fb90e7 / sim2real-rbep-gems-a40f4a303683 / account 000000000000 are that run's values filling the template, not part of the requirement.

Not yet reached by the check (blocked by the first assertion, same operation/endpoint): equality of the ruby and npm endpoints modulo the /<format>/<repo>/ segment; GET <endpoint>versions with a bearer token -> 200 body '---\n'; GET <endpoint>versions with no Authorization -> 401 body {"errors":[{"detail":"Unauthenticated: request did not include an Authorization header. Please provide your credentials."}]}.

## Steps to Reproduce
1. create_domain(domain=D) and create_repository(domain=D, repository=R) against the emulator.
2. ep = get_repository_endpoint(domain=D, repository=R, format='ruby')['repositoryEndpoint'].
3. urlsplit(ep): expect scheme 'https', path exactly '/ruby/<R>/', and hostname's first dot-separated label == '<D>-<domainOwner>'. Observe path '/_aws/codeartifact/<region>/ipv4/<D>-<owner>/ruby/<R>/' and a hostname that is the bare listener host.
4. Repeat with format='npm' and assert the two URLs differ only in the '/npm/<R>/' vs '/ruby/<R>/' segment.
5. token = get_authorization_token(domain=D)['authorizationToken']; GET ep + 'versions' with header 'Authorization: Bearer <token>' -> expect 200 with body b'---\n'.
6. GET ep + 'versions' with no Authorization header -> expect 401 and body {"errors":[{"detail":"Unauthenticated: request did not include an Authorization header. Please provide your credentials."}]}.
