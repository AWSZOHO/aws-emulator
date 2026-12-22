Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-dataexchange
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-dataexchange
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A15CB065"].Value
Issue-Related: 20261208T120000Z-service-quotas-default-quota-catalog-group-ab-residue-unsourced-codes.md
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: 39b910122afa2953d0f7d004d1fce4a35f8a6161

# service-quotas dataexchange default-quota catalog omits sixteen published rows and serves L-A15CB065 with the wrong Value

> _Note: this issue was identified against the code base at commit `39b910122afa2953d0f7d004d1fce4a35f8a6161`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
ONE cause, in the seeded default-quota catalog DATA for the `dataexchange` service code rather than in the protocol layer: the call answers HTTP 200 with a well-formed, correctly paginated envelope and no modelled error is involved, but the `Quotas` list is short sixteen published rows and one served row carries a limit AWS does not publish.

AWS: Smithy `com.amazonaws.servicequotas#ServiceQuotasV20190624`, ListAWSDefaultServiceQuotas — required input `ServiceCode` (@length 1..63, @pattern `^[a-zA-Z][a-zA-Z0-9-]{1,63}$`), optional `NextToken` (@length 0..2048) and `MaxResults` (@range 1..100); output `{Quotas: ServiceQuotaListDefinition, NextToken}`, `@paginated(items="Quotas")`; modelled errors AccessDeniedException(403), IllegalArgumentException(400), InvalidPaginationTokenException(400), NoSuchResourceException(404), TooManyRequestsException(429), ServiceException(500). The model does not fix catalog CONTENT, so per row the requirement is recorded behavior only: for `ServiceCode=dataexchange` AWS returns, over the paginated listing, one `ServiceQuota` row per `QuotaCode` that service publishes, each carrying that quota's own `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `QuotaArn` (`arn:aws:servicequotas:<region>::dataexchange/<QuotaCode>`), `Description` and, where the quota is metered or windowed, `UsageMetric` and `Period`. The recording shows these rows present, among them `L-37C425C6` ("Concurrent in progress jobs to export assets to Amazon S3", Value 10, Adjustable false, Unit None, Description "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) to export assets to Amazon S3."), `L-340ED0B2` ("Concurrent in progress jobs to delete data grants", Value 5, Adjustable false, Description "The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) to delete data grants."), `L-514CB613` ("Asset size in GB", Value 100, Unit Gigabytes, Adjustable false, Description "The maximum size in GB of a single asset.") and `L-4F23AFE3` ("Active and pending data grants", Value 25000, Adjustable false, Description "The maximum number of active and pending data grants from a single data owner."); and it shows `L-A15CB065` published with Value 20.

Emulator: the replayed response resolves NO row for sixteen codes the recording lists — `L-09B749AD`, `L-237CFF3D`, `L-2BA57A8A`, `L-340ED0B2`, `L-37C425C6`, `L-4F23AFE3`, `L-4F329808`, `L-50515269`, `L-514CB613`, `L-52E2E63A`, `L-60973A49`, `L-7053BE85`, `L-8EB7960E`, `L-9961D71E`, `L-9D7AE86C` and `L-A8722A7A` (each graded `missing (expected {...}, got None)`) — and serves `L-A15CB065` ("Revisions per AWS Lake Formation data permission data set") with `Value` 5.0 where the recording states 20.0 (`$.Quotas[QuotaCode="L-A15CB065"].Value: value_mismatch (expected 20.0, got 5.0)`). Status and envelope are correct (200 expected, 200 actual); only the catalog contents diverge.

Why: a client enumerating AWS Data Exchange's default quotas — a console limits view, a capacity planner, a quota-increase workflow, or `GetAWSDefaultServiceQuota` on one of these codes — sees a catalog missing sixteen of this service's published quotas, so a lookup by `QuotaCode` for any of them finds nothing instead of that quota's row, and the one row it does find for `L-A15CB065` reports a ceiling four times smaller than AWS publishes, which makes a limit check reject work AWS would accept.

Fix: the seeded default-quota catalog data for this service code, i.e. the `dataexchange_quotas()` row table — one row per published `QuotaCode`, each carrying the members AWS publishes under that code, and `L-A15CB065`'s `Value` corrected to the recorded figure (its row's doc comment already records that its limit was taken from a sibling's class figure rather than a source). The handler, pagination and serializer are correct and need no change.

Related open issue (does NOT cover this): `20261208T120000Z-service-quotas-default-quota-catalog-group-ab-residue-unsourced-codes.md` reports an earlier, different key set for this same fixture step (it names `L-92FCD39C`, `L-A1C96D1F` and `L-B13AFAD0`, which are now served, and treats `L-A15CB065` as merely unsourced rather than wrong on `Value`); the replay reports this cluster as unowned by it.

Traces: service-quotas-catalog-list-aws-default-service-quotas-dataexchange#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (steps_total 277, steps_passed 111, steps_mismatched 166). Divergence cluster `service=service-quotas|ListAWSDefaultServiceQuotas|status=200->200|keys=$.Quotas[QuotaCode="L-09B749AD"],...,$.Quotas[QuotaCode="L-A15CB065"].Value,$.Quotas[QuotaCode="L-A8722A7A"]`, fixture `service-quotas-catalog-list-aws-default-service-quotas-dataexchange`, step `task#1`, verdict mismatch, affected_count 1, stub_path empty, owned_by empty.

Expected (recorded AWS response, ServiceCode=dataexchange): HTTP 200 with a `Quotas` list that includes a row for each of `L-09B749AD`, `L-237CFF3D`, `L-2BA57A8A`, `L-340ED0B2`, `L-37C425C6`, `L-4F23AFE3`, `L-4F329808`, `L-50515269`, `L-514CB613`, `L-52E2E63A`, `L-60973A49`, `L-7053BE85`, `L-8EB7960E`, `L-9961D71E`, `L-9D7AE86C`, `L-A8722A7A`, and `L-A15CB065` with `Value` 20.0. Sample rows quoted verbatim by the replay: `{'Adjustable': False, 'Description': 'The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) to export assets to Amazon S3.', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::dataexchange/L-37C425C6', 'QuotaCode': 'L-37C425C6', 'QuotaName': 'Concurrent in progress jobs to export assets to Amazon S3', 'ServiceCode': 'dataexchange', 'ServiceName': 'AWS Data Exchange', 'Unit': 'None', 'Value': 10.0}`; likewise `L-340ED0B2` (Value 5.0), `L-514CB613` (Unit Gigabytes, Value 100.0) and `L-4F23AFE3` (Value 25000.0). (The region and account segments of `QuotaArn` are environment values, not requirements; the per-code members are.)

Actual (emulator): HTTP 200, those sixteen codes absent from `Quotas` entirely, and `$.Quotas[QuotaCode="L-A15CB065"].Value` = 5.0.

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. Call `ServiceQuotasV20190624.ListAWSDefaultServiceQuotas` with `{"ServiceCode": "dataexchange"}`, following `NextToken` until exhausted.
3. Index the returned `Quotas` by `QuotaCode` and diff each `ServiceQuota` member against the recorded AWS listing for that service code.
4. Observed: no row is returned for `L-09B749AD`, `L-237CFF3D`, `L-2BA57A8A`, `L-340ED0B2`, `L-37C425C6`, `L-4F23AFE3`, `L-4F329808`, `L-50515269`, `L-514CB613`, `L-52E2E63A`, `L-60973A49`, `L-7053BE85`, `L-8EB7960E`, `L-9961D71E`, `L-9D7AE86C` or `L-A8722A7A`, and `L-A15CB065` is returned with `Value` 5.0 instead of 20.0.
5. Re-replay fixture `service-quotas-catalog-list-aws-default-service-quotas-dataexchange` step `task#1` after seeding the missing rows in `services/service-com-amazonaws-servicequotas-servicequotasv20190624/src/state/quota_rows/dataexchange.rs` (row for `L-A15CB065` at lines 189-194) to confirm the fix.

## Resolution

RESOLVED IN PART, and the rest DECLINED for want of registry data — the same disposition as
`issues/things-that-now-work/20261208T120000Z-service-quotas-default-quota-catalog-group-ab-residue-unsourced-codes.md`.

Served now, each row carrying the quota published under its own code:

* `L-A15CB065` at the limit the recording states (20), and `L-37C425C6`, `L-340ED0B2`,
  `L-514CB613` and `L-4F23AFE3`, closed by the group-AB residue work that cited this report.
* `L-4F329808` ("Amazon API Gateway API assets per revision", 20, adjustable),
  `L-60973A49` ("Amazon S3 data access assets per revision", 5, adjustable),
  `L-50515269` ("Concurrent in progress jobs to import assets from a signed URL", 10, fixed)
  and `L-52E2E63A` ("Data sets per account", 3 000, adjustable) — the four codes of this
  report whose published quota, limit and adjustability a sibling report
  (`issues/things-that-do-not-work/20261220T231928Z-service-quotas-listawsdefaultservicequotas-catalog-omits-quota-rows-and-re-words.md`,
  cause 2) states from the recorded listing. Each sentence is the one the recorded listing
  states under that code, reproduced as this service words that quota's class with the row's
  own nouns in it.

The rule is pinned by
`services/service-com-amazonaws-servicequotas-servicequotasv20190624/tests/all/dataexchange_job_and_container_planes.rs`
(the rows, their ARNs, their one-code-per-quota identity, the single-record round trip and
the per-container and job-concurrency classes), beside
`tests/all/published_rows_dataexchange_through_dsql.rs` (the whole published set of this
service code) and `tests/all/catalog_identity.rs` (the codes this catalog may publish in
AWS's minted namespace).

DECLINED, and left to the default-quota-set gap until the recorded listing itself is
available: `L-09B749AD`, `L-237CFF3D`, `L-2BA57A8A`, `L-7053BE85`, `L-8EB7960E`,
`L-9961D71E`, `L-9D7AE86C` and `L-A8722A7A`. No Smithy model states which quota a service
publishes under a code, no source in this checkout names the quota, limit or adjustability
behind any of these eight, and AWS Data Exchange's `LimitName` enum leaves more candidate
planes than there are codes, so a row minted for one of them would resolve the code to a
quota AWS never published there.
