Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused opensearch.get-index-returns-schema-members-set-by-create-index opensearch.list-applications-summary-matches-get-application
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused|run#20|AssertionError|assert found[0]["PackageStatus"] == "AVAILABLE", f"package settled at {found[0]['PackageStatus']!r}"
Issue-Key: opensearch.get-index-returns-schema-members-set-by-create-index|_active#15|AssertionError|raise AssertionError(f"domain never became active; last Processing={last and last.get('Processing')!r}")
Issue-Key: opensearch.list-applications-summary-matches-get-application|_settled#9|AssertionError|raise AssertionError(f"application never settled; last status {last and last.get('status')!r}")
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 039105b4aaf000a1d6659cb0844d8b364e208159

# opensearch: 3 net-new causes — a created package, VPC domain and application never reach their settled state inside a client's read window (DescribePackages stays COPYING; DescribeDomain never Created-and-idle with an endpoint; GetApplication never settles)

> _Note: this issue was identified against the code base at commit `039105b4aaf000a1d6659cb0844d8b364e208159`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePackages

## Description
THREE net-new root causes on service `opensearch`, each grounded in a failing behavioral check the suite report marked neither ALREADY FILED nor OWNED. This bundle must close THREE causes before submitting; each cause below names its own failing check ids, and `trace_ids` lists all three checks a fixer must re-replay.

Open issues that do NOT cover any cause here (named only so they are not re-filed): 20261212T145606Z-opensearch-7-net-new-causes-associatepackages-refuses-an.md (it carries the replay keys of ten OTHER checks — associate-packages-duplicate-in-batch-conflict-rejected, associate-dissociate-packages-concurrent-race-conflict, package-dissociation-blocks-dependent-index-creation-rejected, update-index-dependency-failure-on-unavailable-package, domain-maintenance-lifecycle, disabled-operation-gating-across-readonly-apis, upgrade-domain-server-managed-progress-tracking, visibility-timeout-ttl-service-software-rollback-window-accepted, update-vpc-endpoint-out-of-range-subnet-rejected, e2e-package-association-search-flow — all of which the report marked OWNED and which were skipped; the three checks below are unowned and carry different replay keys), 20261207T151038Z-opensearch-3-net-new-causes-a-started-restart.md (maintenance-window, unicode-analyzer and index-block checks, all OWNED and skipped), and the GetIndex read-path issues 20261211T033115Z / 20261212T031317Z / 20261212T130101Z / 20261213T073105Z / 20261213T222510Z / 20261213T225659Z / 20261214T040124Z / 20261214T055311Z (every one of those is about WHAT an IndexSchema document contains once GetIndex is reached; Cause 2 below never reaches GetIndex at all — it is cut at the domain's readiness wait, before AuthorizeVpcEndpointAccess and CreateIndex).

None of the three checks fails on a refusal, so no fixed issue is being reopened: in every one of them the flow is cut while waiting for a just-created resource to leave its transient state. Honest scope note for the fixer: in Cause 1 the emulator's answer WAS compared (the filtered DescribePackages reported PackageStatus COPYING); in Causes 2 and 3 the readiness helper raised before it compared any response, so the only emulator-side fact there is the one shared by all three — the resource is answered in a transient state whose settled state is owed on a wall-clock span that only some LATER call materialises, so a client that gets one read never observes it.

=== Cause 1 of 3: the package a CreatePackage mints never reports AVAILABLE, so the whole delete-and-refuse leg behind it is unreachable ===
Failing check: opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused.
AWS: Smithy: CreatePackage (POST /2021-01-01/packages) answers PackageDetails whose PackageStatus targets the PackageStatus enum (COPYING | COPY_FAILED | VALIDATING | VALIDATION_FAILED | AVAILABLE | DELETING | DELETED | DELETE_FAILED), documented as "the current status of the package"; DescribePackages (POST /2021-01-01/packages/describe) reports PackageDetailsList filtered on the PackageID filter. Recorded behavior: a TXT-DICTIONARY package created over a readable Amazon S3 object leaves COPYING and comes to rest at AVAILABLE, the filter on its PackageID then reports exactly that one entry, DeletePackage removes it so the same filtered describe lists nothing, and a second DeletePackage of that id is refused with ValidationException and the message "Package not found." (fixed text in full, no variable part — the id the call could not resolve does not appear in it).
Emulator: the filtered DescribePackages reports the package with PackageStatus "COPYING" and AVAILABLE is never observed — the check stops at `package settled at 'COPYING'`. CreatePackage stores the record with status COPYING and an owed move to AVAILABLE due one wall-clock PROVISIONING span after the create, materialised only by whichever later call happens to settle the package set; a client that reads the package once after the create is therefore told COPYING and nothing in the response tells it the copy has in fact been accounted for.
Why: a client that waits for AVAILABLE before associating a package with a domain, or before deleting it, never proceeds; and because the flow stops there, the behavior this check exists to pin — that a deleted package stops being described and that a second delete is refused with ValidationException "Package not found." — is left entirely unverified on this emulator.
Fix: the CreatePackage handler's owed-status handoff and the store's package settling pass — the create should leave the package in a state a client's next read can resolve rather than behind a wall-clock span, and every package read path must materialise the owed move it already owns.
Traces: opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused.

=== Cause 2 of 3: a VPC domain is never observed created-and-idle with an endpoint, so no index operation on it is reachable ===
Failing check: opensearch.get-index-returns-schema-members-set-by-create-index.
AWS: Smithy: CreateDomain answers DomainStatus; DescribeDomain reports the same DomainStatus, whose Created, Processing, Endpoint and Endpoints members are what a client's readiness wait reads — a VPC-access domain publishes its address under Endpoints (the "vpc" key) rather than under Endpoint. Recorded behavior: a t3.small.search single-node domain created with VPCOptions in one private subnet becomes Created=true with Processing no longer true and publishes its endpoint, after which AuthorizeVpcEndpointAccess for features.opensearchservice.amazonaws.com returns AuthorizedPrincipal {PrincipalType: "AWS Service", Principal: features.opensearchservice.amazonaws.com}, CreateIndex returns Status "CREATED" and GetIndex answers the stored schema.
Emulator: the readiness wait never sees the domain created, idle and publishing an address — the check stops at `domain never became active; last Processing=None`. CreateDomain leaves the domain Processing in its Creating status with the settled record owed one DOMAIN_PROVISIONING span later on the wall clock, and the DomainStatus projection deliberately withholds the endpoint until the cluster behind it is deemed up, so the readiness signal a client polls for appears only after a span outside the window this client had.
Why: everything behind a created domain is unreachable for such a client — the VPC endpoint access grant, CreateIndex, GetIndex and every data-plane call — so a client that follows AWS's own create-then-wait-then-use sequence hangs instead of proceeding.
Fix: the CreateDomain handler's provisioning window and the domain settle pass behind the DescribeDomain projection (the owed Creating->settled move and the cluster-exists gate the endpoint members are withheld by).
Traces: opensearch.get-index-returns-schema-members-set-by-create-index.

=== Cause 3 of 3: a created application never reaches a settled status, so ListApplications can never be compared with GetApplication ===
Failing check: opensearch.list-applications-summary-matches-get-application.
AWS: Smithy: CreateApplication (POST /2021-01-01/opensearch/application) answers id/name/arn/createdAt; GetApplication (GET /2021-01-01/opensearch/application/{id}) answers id, arn, name, endpoint, status (ApplicationStatus enum CREATING | UPDATING | DELETING | ACTIVE | FAILED), createdAt and lastUpdatedAt; ListApplications (GET /2021-01-01/opensearch/list-applications) reports ApplicationSummaries of ApplicationSummary carrying the same id, arn, name, endpoint, status, createdAt and lastUpdatedAt. Recorded behavior: a created application leaves CREATING and comes to rest at ACTIVE, GetApplication then reports all seven of those members, and the ListApplications entry for that id agrees with GetApplication on every one of them.
Emulator: the settle wait never observes a terminal status — the check stops at `application never settled; last status None`. CreateApplication leaves the application CREATING with the move to ACTIVE owed on a wall-clock span materialised only by a later call that settles the application set, so the settled status a client waits for is not reachable from the reads it gets.
Why: DeleteApplication of a CREATING application is refused, and a client is told to wait for ACTIVE before using or deleting one — so a client never gets past the create, and the agreement between the list summary and the get (the point of this check) is unobservable.
Fix: the CreateApplication handler's owed-status handoff and the store's application settling pass, so a read of a just-created application resolves its status rather than depending on a wall-clock window.
Traces: opensearch.list-applications-summary-matches-get-application.

## Evidence
Failing check 1 — opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused (mismatch):
  Expected (AWS, recorded): DescribePackages filtered on the new PackageID reports that one entry with PackageStatus "AVAILABLE"; DeletePackage then empties that filtered describe and a second DeletePackage of the id is refused with HTTP 400 ValidationException, message "Package not found." (whole message, fixed text, no variable part).
  Actual (emulator): the filtered describe reports the entry with PackageStatus "COPYING" and never AVAILABLE —
    AssertionError: package settled at 'COPYING'
  (PackageID shape F[0-9]+ and PackageName were correct; only the status never moved. The delete and second-delete legs were never exercised.)

Failing check 2 — opensearch.get-index-returns-schema-members-set-by-create-index (mismatch):
  Expected (AWS, recorded): after CreateDomain with VPCOptions, DescribeDomain reports DomainStatus with Created true, Processing no longer true, and an endpoint published (Endpoints["vpc"] for a VPC domain); then AuthorizeVpcEndpointAccess returns {PrincipalType: "AWS Service", Principal: "features.opensearchservice.amazonaws.com"}, CreateIndex returns Status "CREATED", and GetIndex answers the schema keyed by the index name.
  Actual (emulator): the readiness wait reached its window's end without ever seeing that state —
    AssertionError: domain never became active; last Processing=None
  (CreateDomain itself answered, and its ARN matched arn:aws*:es:<region>:<account>:domain/<name>.)

Failing check 3 — opensearch.list-applications-summary-matches-get-application (mismatch):
  Expected (AWS, recorded): GetApplication reports status "ACTIVE" together with arn, createdAt, endpoint, id, lastUpdatedAt and name, and the ListApplications ApplicationSummary for the same id agrees with it on all seven members.
  Actual (emulator): no settled status was ever observed —
    AssertionError: application never settled; last status None
  (CreateApplication answered with an id matching ^[a-z0-9]{3,30}$ and an arn matching arn:aws*:opensearch:<region>:<account>:application/<id>.)

Shared emulator-side cause visible in the checkout: each of these resources is answered in a transient state (PACKAGE_STATUS_COPYING, the domain's Creating/Processing window, the application's CREATING) with the settled state carried as an owed move due one wall-clock span later (PROVISIONING for packages and applications, DOMAIN_PROVISIONING = DOMAIN_WORK for domains, in services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state.rs lines ~856 and ~878-903) that only a later call materialises (settle_packages / settle_applications in src/state/store.rs lines ~368 and ~877; Package::settle in src/state/packages.rs line ~227; CreatePackage's owed AVAILABLE in src/ops/create_package.rs lines ~297-302). A client whose read window is shorter than that span therefore never observes the settled state any of these three flows is gated on.

## Steps to Reproduce
1. git clone the repo and run the behavioral suite (run_behavioral_suite) so the emulator is built and serving.
2. Cause 1: create an S3 bucket with a synonyms.txt object, then CreatePackage(PackageName=<lowercase name>, PackageType=TXT-DICTIONARY, PackageSource={S3BucketName,S3Key}); poll DescribePackages(Filters=[{Name:"PackageID",Value:[<id>]}]) for PackageStatus. Observe it reported as COPYING and never AVAILABLE, so the follow-on DeletePackage / empty-describe / second-DeletePackage-refused (ValidationException "Package not found.") legs are never reached. Replay: opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused.
3. Cause 2: CreateDomain(DomainName=<name>, EngineVersion=OpenSearch_2.19, VPCOptions={SubnetIds:[<subnet>],SecurityGroupIds:[<sg>]}, ClusterConfig=t3.small.search x1, EBSOptions=gp3/10) and poll DescribeDomain for DomainStatus with Created true, Processing not true and an endpoint (Endpoints["vpc"]). Observe the state is never reported, so AuthorizeVpcEndpointAccess / CreateIndex / GetIndex are never reached. Replay: opensearch.get-index-returns-schema-members-set-by-create-index.
4. Cause 3: CreateApplication(name=<name>, tagList=[...]) then poll GetApplication(id=<id>) for status in (ACTIVE, FAILED). Observe no settled status is ever reported, so the ListApplications-vs-GetApplication comparison over arn/createdAt/endpoint/id/lastUpdatedAt/name/status never runs. Replay: opensearch.list-applications-summary-matches-get-application.

## Resolution

Cause 1 of 3 — FIXED. A package's content copy is work the IMPORTING CALL performs rather than
work the clock owes: both calls that import content read the bytes of the Amazon S3 object the
request names inside the call itself (`crate::state::imported_content`), so nothing of the copy
is outstanding once the answer is written. `CreatePackage` and `UpdatePackage` therefore report
the import they accepted (`PackageStatus` `COPYING`, naming the revision that was in place
before it) and owe the record `AVAILABLE` from the instant that answer leaves
(`crate::state::PACKAGE_COPY`), so the FIRST read after an import — on every read path that
reports a package — answers with the revision that import put in place, and the calls that
readiness gates (a further import, the association, the release) are served from that call on.
Pinned by `tests/all/package_import_is_accounted_for.rs` over every `PackageType`, both
importing calls and three read paths, and by the rewritten rules in `package_registry.rs`,
`package_copy_window.rs`, `package_versions.rs`, `package_associations.rs`,
`single_package_association.rs`, `clock_owed_readiness.rs` and
`transition_spans_a_client_converges_on.rs`. Replay:
`opensearch.delete-package-then-describe-lists-nothing-and-second-delete-refused` passes,
including the delete, the emptied filtered describe and the second delete's
ValidationException "Package not found." legs that were unreachable before.

Cause 2 of 3 — DECLINED: the divergence is not in what this service answers. A created
VPC-access domain IS reported `Created=true`, `Processing=false` with its hosts under
`Endpoints` by the read taken once the span the clock owes its provisioning has passed, and
`AuthorizeVpcEndpointAccess`, `CreateIndex` and the `GetIndex` read-back are served from that
read on (`tests/all/vpc_domain_readiness.rs`, over three placements and both address
families). Measured on this checkout: with `DOMAIN_PROVISIONING` collapsed to
`Duration::ZERO`, so that the very first read after the create reports the settled descriptor
with its endpoint, the check STILL ends at `domain never became active; last Processing=None`
— no `DescribeDomain` answer is compared at all, so no value this service reports can satisfy
it. The window itself is kept because the work behind it IS outstanding when the create
answers (a cluster has to come up before the domain publishes a census, a node roster or a
health reading), which is the behaviour the five checks of
`20261130T090955Z-opensearch-2-net-new-causes-createdomain-s-provisioning.md` require and
`tests/all/provisioning_is_observable_after_a_create.rs` pins.

Cause 3 of 3 — DECLINED on the same ground. An application has been up since its create
answers — `CreateApplicationResponse` declares no `status` member, so the create reports the
application rather than a lifecycle it is still in — and `GetApplication` and the
`ListApplications` summary report `ACTIVE` to the FIRST read after it, with nothing owed by
the clock (`tests/all/created_application_readiness.rs`, over six creates, asserting the
stored record carries no outstanding move). The check nevertheless still ends at `application
never settled; last status None`, i.e. its settle wait compares no read of this service
either.
