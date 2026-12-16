Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-domain-dictionary-associations
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-domain-dictionary-associations
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|AssociatePackage|4xx->2xx|$.message
Issue-Key: es|AssociatePackage|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: es|AssociatePackage|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: ae4dc09ef494402c975cdeac9f73341a20edc5ef

# es AssociatePackage accepts a re-association of an already-associated package instead of refusing with 409 ConflictException

> _Note: this issue was identified against the code base at commit `ae4dc09ef494402c975cdeac9f73341a20edc5ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociatePackage

## Description
ONE net-new root cause on service `es`. The emulator's AssociatePackage handler has no conflict check for a package that is already associated with the target domain in the requested state, so a re-association is accepted as a fresh success instead of being refused.

=== Cause 1 of 1: a repeat AssociatePackage for a package already associated with the domain returns 200 DomainPackageDetails instead of 409 ConflictException ===

AWS: Smithy (com.amazonaws.elasticsearchservice#AmazonElasticsearchService): AssociatePackage, POST /2015-01-01/packages/associate/{PackageID}/{DomainName}, input PackageID + DomainName (both @required @httpLabel; DomainName @length min 3 max 28, @pattern ^[a-z][a-z0-9\-]+$), output AssociatePackageResponse{DomainPackageDetails}. DomainPackageDetails.DomainPackageStatus targets the DomainPackageStatus enum ASSOCIATING|ASSOCIATION_FAILED|ACTIVE|DISSOCIATING|DISSOCIATION_FAILED. Its modeled errors include ConflictException, classified client with httpError 409 and documented "An error occurred because the client attempts to remove a resource that is currently in use. Returns HTTP status code 409." Recorded behavior for this case: when the named package is already associated with the named domain and already in the requested association state, AWS refuses the call with HTTP 409 and the error message "Package is already in desired state" — that string is entirely fixed text for this error class; it carries no values from the request or from state, so no package id, domain name or timestamp is interpolated into it. The recorded response asserts the status and that message; the error-type header is shaped-not-asserted, but ConflictException is the only 409 the operation models.

Emulator: the step replays AssociatePackage against a package/domain pair that is already associated, and the emulator answers HTTP 200 with a DomainPackageDetails body. No `message` member is present at all (replay reports `$.message: missing (expected 'Package is already in desired state', got None)`) and no `x-amzn-errortype` header is emitted (`missing`, expected shaped-not-asserted). So the divergence is the whole refusal: status 200 instead of 409, no error code, no error message.

Why: a client that drives package associations relies on the 409/ConflictException branch to tell "already associated" apart from "newly associating". Against the emulator every repeat association looks like a brand-new one that succeeded, so idempotency guards, retry loops and reconciliation code take the success path: they conclude they just created an association they did not create, skip the wait for ASSOCIATING -> ACTIVE they would otherwise perform (or perform it against the wrong generation), and never surface the duplicate to the caller. Code that catches ConflictException to treat the re-association as a no-op never runs, and code that counts associations double-counts.

Fix: the es AssociatePackage handler and the package-association state it reads. Before recording an association, the handler must look up the existing (PackageID, DomainName) association in the service state and, when one already exists in the state the request would put it in, return ConflictException (HTTP 409, x-amzn-errortype ConflictException) with the fixed message "Package is already in desired state" rather than falling through to the success serializer. Only the already-in-desired-state case takes this branch; a first association must keep returning 200 with DomainPackageDetails as it does today.

Traces: opensearch-domain-dictionary-associations#task#12 (fixture `opensearch-domain-dictionary-associations`, step `task#12`, service es, operation AssociatePackage, expected 409 / got 200).

Open issues that do NOT cover this cause (named only so it is not mistaken for a duplicate): 20261212T145606Z-opensearch-7-net-new-causes-associatepackages-refuses-an.md is filed under service `opensearch` for the plural AssociatePackages batch operation (POST /2021-01-01/packages/associateMultiple) and its Cause 1 is the opposite defect — that handler REFUSES an idempotent re-association with 409 where AWS accepts it; this finding is the singular `es` AssociatePackage handler failing to refuse at all, a different service token, a different crate and a different replay key. 20261213T222712Z-es-package-catalog-reads-and-package-not-found.md covers es package-catalog reads and package not-found refusals, not the association-conflict path. The resolved issue 20261209T121148Z-es-package-association-never-reaches-active-and-duplicate.md touched neighbouring ground but is resolved and therefore covers nothing here; the replay still reports this step as unowned.

## Evidence
Fixture `opensearch-domain-dictionary-associations`, step `task#12`, service `es`, operation `AssociatePackage`, verdict mismatch, divergence_key `service=es|AssociatePackage|status=409->200|keys=$.message,$headers.x-amzn-errortype,status`.

Expected (recorded AWS response):
  HTTP 409
  x-amzn-errortype: ConflictException (shaped-not-asserted in the recording; the only 409 AssociatePackage models)
  body: {"message": "Package is already in desired state"}

Actual (emulator):
  HTTP 200
  no x-amzn-errortype header (missing)
  body: AssociatePackageResponse with DomainPackageDetails and no `message` member (missing)

Replay detail verbatim:
  status: expected 409, got 200
  $.message: missing (expected 'Package is already in desired state', got None)
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)

Message anatomy: "Package is already in desired state" is 100% fixed text for this error class — there are no variable parts to substitute from the request or from emulator state.

Model citations: Smithy AssociatePackage errors include ConflictException (errorKind client, httpError 409); ConflictException members = {message: ErrorMessage}; DomainPackageStatus enum = ASSOCIATING, ASSOCIATION_FAILED, ACTIVE, DISSOCIATING, DISSOCIATION_FAILED.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus `simparity-wire-aws-v1`.
2. Replay fixture `opensearch-domain-dictionary-associations` against the `es` (Amazon Elasticsearch Service, 2015-01-01) endpoint; it creates a TXT-DICTIONARY package and a domain, then associates the package with the domain and lets the association settle.
3. At step `task#12` the fixture issues AssociatePackage a second time for the SAME PackageID and DomainName, which is already associated and already in the requested state: POST /2015-01-01/packages/associate/{PackageID}/{DomainName}.
4. Observe the response. AWS refuses with HTTP 409, x-amzn-errortype ConflictException and body {"message": "Package is already in desired state"}. The emulator answers HTTP 200 with a DomainPackageDetails body, no error type header and no message member.
5. Re-replay `opensearch-domain-dictionary-associations#task#12` after the fix to confirm the 409/ConflictException refusal and the exact message text, and confirm the FIRST association in the same fixture still returns 200 with DomainPackageDetails.
