Issue-Source: trace-sweep-divergence
Issue-Trace: workspaces-instances-catalog-list-instance-types
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workspaces-instances-catalog-list-instance-types
Issue-Shape-Id: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Key: workspaces-instances|ListInstanceTypes|2xx->2xx|$.InstanceTypes[*]
Issue-Finder-Service: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Trace-Services: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Commit: 9b382a98d1ad25fda4884f03002ede45904c06c2

# workspaces-instances ListInstanceTypes answers 200 with no instance types at all

> _Note: this issue was identified against the code base at commit `9b382a98d1ad25fda4884f03002ede45904c06c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstanceTypes

## Description
One cause.

Cause 1 of 1: an unfiltered ListInstanceTypes is answered HTTP 200, but the response carries NONE of the WorkSpace Instance type catalog — every single entry the service publishes is absent from $.InstanceTypes. Fixture workspaces-instances-catalog-list-instance-types, step task#1.

AWS: Smithy (services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/smithy-model/com-amazonaws-workspacesinstances-eucmifrontendapiservice.json) — ListInstanceTypes is @readonly, documented "Retrieves a list of instance types supported by Amazon WorkSpaces Instances, enabling precise workspace infrastructure configuration"; output member InstanceTypes -> list InstanceTypes of InstanceTypeInfo is @required, and is @paginated (items=InstanceTypes, pageSize=MaxResults, inputToken/outputToken=NextToken) with MaxResults @range 1..600. InstanceTypeInfo carries InstanceType (@length 1..64, @pattern ^([a-z0-9-]+)\.([a-z0-9]+)$, "Unique identifier for the WorkSpace Instance type") and SupportedInstanceConfigurations, documented as "all valid combinations of tenancy, platform type, and billing mode supported for the specific WorkSpace Instance type … the complete set of configuration options available for this instance type", each entry a SupportedInstanceConfiguration { BillingMode, PlatformType, Tenancy }. The membership of the catalog itself is recorded behavior only (the model enumerates no instance type): the recording for a request with no InstanceConfigurationFilter answers 200 with the whole supported catalog on one page — hundreds of InstanceTypeInfo rows ordered by instance-type name, the first being an entry for the compute-optimised 'c5' family carrying the full cross product of its platform types (Linux/UNIX, Windows, Windows BYOL, Red Hat Enterprise Linux, Red Hat BYOL Linux, Ubuntu Pro Linux, SUSE Linux), its tenancies (SHARED, DEDICATED) and its billing modes (HOURLY, MONTHLY) — and no NextToken, because the catalog fits inside the modelled maximum page. The requirement is therefore: an unfiltered call reports every instance type the service supports, each with the complete set of configuration combinations it supports; the particular names and the exact row count of one recording are catalog data, not per-run values, and a count of zero is not a legal answer to it.

Emulator: replay of task#1 reports status 200 expected and 200 served, and EVERY expected catalog row diverging as `$.InstanceTypes[<i>]: missing (expected {...}, got None)` for i = 0 through 596 — i.e. 597 expected entries and not one of them present, with no extra entry reported anywhere in the body. The served $.InstanceTypes is an empty list: the operation reports an empty instance-type catalog rather than the catalog it documents, and reports it with a success status so a client cannot tell the difference from "this service supports nothing". The representative leaf the replay names is `$.InstanceTypes[0]: missing (expected {'InstanceType': 'c5.12xlarge', 'SupportedInstanceConfigurations': [{'BillingMode': 'MONTHLY', 'PlatformType': 'Red Hat Enterprise Linux', 'Tenancy': 'DEDICATED'}, …]}, got None)`.

Why: ListInstanceTypes is the discovery call a client makes BEFORE it can create anything — it picks an InstanceType, a PlatformType, a Tenancy and a BillingMode out of this catalog and feeds them to CreateWorkspaceInstance. An empty 200 makes every one of those clients conclude the service supports no instance type in the Region: a console or wizard renders an empty picker, an SDK paginator yields zero pages of items, and automation that selects the cheapest/largest supported type has nothing to select and either aborts or falls back to a hard-coded type that this emulator's create path then has to validate against the same (empty) catalog. Because the status is 200 and the required member is present-but-empty, no retry, no error branch and no validation ever fires — the failure is silent.

Fix: the instance-type catalog this operation projects and the handler that projects it — the catalog data in the service's state module (crate::state::instance_type_catalog and the family/size expansion behind it) and the ListInstanceTypes handler that pages it. Hypothesis (neither the model nor the recording states the internal cause): the expansion that turns the declared instance families into catalogued <family>.<size> rows yields no rows at runtime, so the handler pages an empty collection and the filter/pagination logic below it — which the replay exercises correctly in every other respect (status, shape, absent NextToken) — has nothing to report. The same catalog backs the create path's instance-type resolution, so whatever makes it empty here also makes every catalog lookup fail.

Traces: workspaces-instances-catalog-list-instance-types#task#1 (ListInstanceTypes, expected 200 / got 200, all 597 expected $.InstanceTypes entries missing).

Not covered by any open issue. The one open workspaces-instances issue, 20261208T162017Z-workspaces-instances-getworkspaceinstance-reports-a-managed-ec2-instance.md, is GetWorkspaceInstance's managed-instance id — a different operation and cause. Five RESOLVED issues name this operation (20261022T031023Z-workspaces-instances-listinstancetypes-stub.md, 20261029T232536Z-…-serves-a-synthesized-instance-type-catalog-whose.md, 20261116T033416Z-…-serves-none-of-the-workspace.md, 20261130T004817Z-…-reports-an-empty-instance-type-catalog.md, and the pagination/maintainability ones); they are closed, so none of them covers this replay, and the divergence is still present at the current commit.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, /__admin/health 200, data listener accepts): 9 fixtures, 32 steps, 30 passed, 2 mismatched, score 93.8%. 0 blocked, 0 errored, bootstrap_signal=false.

Cluster (net-new, stub_path empty, owned_by empty):
  divergence_key: service=workspaces-instances|ListInstanceTypes|status=200->200|keys=$.InstanceTypes[0] … $.InstanceTypes[596]
  fixture_id: workspaces-instances-catalog-list-instance-types
  step_key:   task#1
  verdict:    mismatch
  expected_status: 200   actual_status: 200
  affected: [workspaces-instances-catalog-list-instance-types#task#1] (1)
  detail (first leaf): "$.InstanceTypes[0]: missing (expected {'InstanceType': 'c5.12xlarge', 'SupportedInstanceConfigurations': [{'BillingMode': 'MONTHLY', 'PlatformType': 'Red Hat Enterprise Linux', 'Tenancy': 'DEDICATED'}, {'BillingMode': 'HOURLY', 'PlatformType': 'Windows BYOL', 'Tenancy': 'SHARED'}, …]}, got None)"
  The cluster's key names $.InstanceTypes[0] through $.InstanceTypes[596] — all 597 expected rows — and names no 'extra' path, so the served list is empty rather than differently populated.

Expected: 200 with $.InstanceTypes carrying the service's whole supported instance-type catalog on one page (597 InstanceTypeInfo rows in instance-type-name order in the recording, each with its complete SupportedInstanceConfigurations cross product of PlatformType x Tenancy x BillingMode), and no NextToken.
Actual:   200 with $.InstanceTypes empty — no instance type reported at all.

Model evidence (smithy_query, model_path services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/smithy-model/com-amazonaws-workspacesinstances-eucmifrontendapiservice.json):
  ListInstanceTypes: @readonly; input { MaxResults (ListInstanceTypesMaxResults, range 1..600), NextToken (len 1..2048, sensitive), InstanceConfigurationFilter }; output { InstanceTypes (required), NextToken }; errors AccessDeniedException 403, InternalServerException 500, ThrottlingException 429, ValidationException 400; paginated items=InstanceTypes.
  shape InstanceTypes: list of InstanceTypeInfo.
  shape InstanceTypeInfo: { InstanceType (len 1..64, pattern ^([a-z0-9-]+)\.([a-z0-9]+)$), SupportedInstanceConfigurations }.
  shape SupportedInstanceConfiguration: { BillingMode, PlatformType, Tenancy } — "a single valid configuration combination that an instance type supports".

Code path (citations only): services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/src/ops/list_instance_types.rs:184-223 resolves the cursor, the page size and the filter and pages crate::state::instance_type_catalog() through crate::state::paginate; services/.../src/state.rs:917-934 expands INSTANCE_TYPE_FAMILIES (src/state.rs:522-907) over published_sizes (src/state.rs:494-500, reading PUBLISHED_INSTANCE_TYPES at src/state.rs:471-472) into the catalog rows, src/state.rs:424-448 builds each row's SupportedInstanceConfigurations and InstanceTypeInfo, and src/state.rs:2414-2428 is the page bound.

## Steps to Reproduce
1. git clone the project and boot the emulator built from the checkout (/__admin/health answers 200).
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Replay fixture workspaces-instances-catalog-list-instance-types and stop at step task#1: a ListInstanceTypes call with no InstanceConfigurationFilter and no NextToken.
4. Read $.InstanceTypes in the 200 response and count its entries; compare against the recorded catalog (597 InstanceTypeInfo rows, first row the 'c5' compute-optimised entry carrying the full PlatformType x Tenancy x BillingMode cross product).
5. Observed: $.InstanceTypes is empty — every recorded row is reported 'missing … got None'. Expected: the whole supported instance-type catalog on one page, each row with its complete set of supported configuration combinations, and no NextToken.
