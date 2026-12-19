Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-dataexchange
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-dataexchange
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-52FCAA8A"].Description
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-694A226E"].Description
Issue-Related: 20261208T120000Z-service-quotas-default-quota-catalog-group-ab-residue-unsourced-codes.md
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: 2f1f28c54ac08c0a96d1bbb4f6ad7c8b2534051d

# ListAWSDefaultServiceQuotas dataexchange catalog omits 20 quota rows and re-words two Descriptions

> _Note: this issue was identified against the code base at commit `2f1f28c54ac08c0a96d1bbb4f6ad7c8b2534051d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
ONE cause, in the seeded default-quota catalog data rather than in the protocol layer: the call answers HTTP 200 with a well-formed, correctly paginated envelope and no modelled error is involved, but the `dataexchange` catalog the emulator serves is incomplete and two of the rows it does serve carry the wrong sentence.

Cause 1 of 1: ListAWSDefaultServiceQuotas(ServiceCode="dataexchange") omits 20 of the quota rows AWS publishes for that service code, and serves a re-worded or absent `Description` on two of the rows it does publish.

AWS: Smithy `com.amazonaws.servicequotas#ServiceQuotasV20190624`, ListAWSDefaultServiceQuotas — required input `ServiceCode` (@length 1..63, @pattern `^[a-zA-Z][a-zA-Z0-9-]{1,63}$`), optional `NextToken` (@length 0..2048) and `MaxResults` (@range 1..100); output `{Quotas: ServiceQuotaListDefinition, NextToken}`, `@paginated(items="Quotas")`; errors AccessDeniedException(403), IllegalArgumentException(400), InvalidPaginationTokenException(400), NoSuchResourceException(404), ServiceException(500), TooManyRequestsException(429). Smithy shape `ServiceQuota` members: `ServiceCode`, `ServiceName`, `QuotaArn`, `QuotaCode` (@length 1..128), `QuotaName`, `Value` (double, @range 0..10000000000), `Unit`, `Adjustable` (@default false), `GlobalQuota` (@default false), `UsageMetric`, `Period`, `QuotaContext`, `Description` (@length 0..350). The model does not fix catalog CONTENT, so per row the requirement is recorded behavior only: for a given `ServiceCode`, AWS returns one `ServiceQuota` per `QuotaCode` that service publishes, each carrying the members AWS populates for it, and the row served under a code is that code's quota — never a neighbouring plane's name, limit or sentence. The replay's recorded response for `dataexchange` states, among the omitted rows: `L-92FCD39C` = QuotaName "Assets per revision", Value 10000.0, Adjustable true, GlobalQuota false, Unit "None", Description "The maximum number of assets that a single revision can contain.", QuotaArn `arn:aws:servicequotas:<region>::dataexchange/L-92FCD39C`; `L-B13AFAD0` = "Asset per export job from Amazon S3", Value 100.0, Adjustable false, Description "The maximum number of assets you can export to Amazon S3 in a single job."; `L-A1C96D1F` = "Concurrent in progress jobs to import assets from Amazon API Gateway", Value 10.0, Adjustable false, Description "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) to import assets from Amazon API Gateway."; `L-A15CB065` = Adjustable true, a revisions-per-container row whose sentence the recording opens "The maximum number of revisions that a single AWS...". For the two rows already served, the recording states `L-694A226E`.Description = "The maximum number of assets you can import from Amazon S3 in a single job." and `L-52FCAA8A`.Description = "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) to export assets to a signed URL." (note the AWS wording "(i.e. jobs with IN_PROGRESS state)"). In every one of these the fixed text is the published sentence and the only variable parts are the plane's own nouns, limit and adjustability, which come from the catalog entry for that `QuotaCode` — the ARN's region segment is the request's region and is the only per-environment value.

Emulator: replay of `service-quotas-catalog-list-aws-default-service-quotas-dataexchange#task#1` answers HTTP 200 (expected 200, actual 200) but 20 `QuotaCode`s resolve to no element of `$.Quotas` at all — `L-09B749AD`, `L-237CFF3D`, `L-2BA57A8A`, `L-340ED0B2`, `L-37C425C6`, `L-4F23AFE3`, `L-4F329808`, `L-50515269`, `L-514CB613`, `L-52E2E63A`, `L-60973A49`, `L-7053BE85`, `L-8EB7960E`, `L-92FCD39C`, `L-9961D71E`, `L-9D7AE86C`, `L-A15CB065`, `L-A1C96D1F`, `L-A8722A7A`, `L-B13AFAD0` (each reported `missing ... got None`). In addition `$.Quotas[QuotaCode="L-694A226E"].Description` is absent entirely (`got None`) because that row is seeded with no sentence, and `$.Quotas[QuotaCode="L-52FCAA8A"].Description` is served as "The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) to export assets to a signed URL." — a class-shaped paraphrase with "(i.e jobs IN_PROGRESS)" where AWS publishes "(i.e. jobs with IN_PROGRESS state)".

Why: a client that enumerates `dataexchange` default quotas sees 13 rows where AWS publishes 33, so a console, a quota-audit tool or a capacity planner silently treats every omitted plane (assets per revision, assets per import/export job, the per-job-kind concurrency planes, the revision/product planes) as non-existent and skips it; a lookup of one of those codes via `GetAWSDefaultServiceQuota`/a filter over `Quotas` finds nothing and the caller concludes the quota is unlimited or the code invalid. For the two served rows, any client that surfaces or diffs `Description` renders text AWS does not publish, and a row with a missing `Description` reads as an undocumented quota.

Fix: the seeded default-quota catalog data for this service code — `services/service-com-amazonaws-servicequotas-servicequotasv20190624/src/state/quota_rows/dataexchange.rs` (`dataexchange_quotas()`), one `QuotaRow` per published `QuotaCode`, each carrying the `QuotaName`, `Value`, `Adjustable`, `Unit` and `Description` AWS publishes under that code, plus `.describe(...)` on `L-694A226E` and a corrected `.describe(...)` on `L-52FCAA8A`. No serializer or handler change is implied: the envelope, pagination and status are already correct.

Related open issue, which does NOT cover this: `20261208T120000Z-service-quotas-default-quota-catalog-group-ab-residue-unsourced-codes.md` names these same `dataexchange` codes but states the recorded values were withheld and therefore leaves them unwritten; this replay DOES state the recorded `QuotaName`/`Value`/`Adjustable`/`Description` for `L-92FCD39C`, `L-B13AFAD0`, `L-A1C96D1F`, `L-A15CB065` and for both diverging `Description`s, and it reports this cluster with no owning issue, so the step is filed here with its own replay key.

Traces: service-quotas-catalog-list-aws-default-service-quotas-dataexchange#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, 249 fixtures replayed).

Fixture `service-quotas-catalog-list-aws-default-service-quotas-dataexchange`, step `task#1`, operation ListAWSDefaultServiceQuotas, verdict `mismatch`, expected_status 200, actual_status 200, owned_by [] (no open issue carries this replay key), stub_path "".

Diverging paths reported by the replay:
- `$.Quotas[QuotaCode="L-694A226E"].Description`: missing — expected 'The maximum number of assets you can import from Amazon S3 in a single job.', got None.
- `$.Quotas[QuotaCode="L-52FCAA8A"].Description`: value_mismatch — expected 'The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) to export assets to a signed URL.', got 'The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) to export assets to a signed URL.'
- `$.Quotas[QuotaCode="L-92FCD39C"]`: missing — expected {'Adjustable': True, 'Description': 'The maximum number of assets that a single revision can contain.', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::dataexchange/L-92FCD39C', 'QuotaCode': 'L-92FCD39C', 'QuotaName': 'Assets per revision', 'ServiceCode': 'dataexchange', 'ServiceName': 'AWS Data Exchange', 'Unit': 'None', 'Value': 10000.0}, got None.
- `$.Quotas[QuotaCode="L-B13AFAD0"]`: missing — expected {'Adjustable': False, 'Description': 'The maximum number of assets you can export to Amazon S3 in a single job.', 'QuotaName': 'Asset per export job from Amazon S3', 'Unit': 'None', 'Value': 100.0, ...}, got None.
- `$.Quotas[QuotaCode="L-A1C96D1F"]`: missing — expected {'Adjustable': False, 'Description': 'The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) to import assets from Amazon API Gateway.', 'QuotaName': 'Concurrent in progress jobs to import assets from Amazon API Gateway', 'Unit': 'None', 'Value': 10.0, ...}, got None.
- `$.Quotas[QuotaCode="L-A15CB065"]`: missing — expected {'Adjustable': True, 'Description': 'The maximum number of revisions that a single AWS...'}, got None.
- Also missing with no element returned: `L-09B749AD`, `L-237CFF3D`, `L-2BA57A8A`, `L-340ED0B2`, `L-37C425C6`, `L-4F23AFE3`, `L-4F329808`, `L-50515269`, `L-514CB613`, `L-52E2E63A`, `L-60973A49`, `L-7053BE85`, `L-8EB7960E`, `L-9961D71E`, `L-9D7AE86C`, `L-A8722A7A`.

Emulator side, for reference: `services/service-com-amazonaws-servicequotas-servicequotasv20190624/src/state/quota_rows/dataexchange.rs` lines 26-151 seed only 13 rows (L-F1756D86, L-70B0F91E, L-916D9CEE, L-426BE746, L-307F71B5, L-375806A0, L-D05CF9CD, L-D470FF0C, L-1FA7039C, L-7878C4C3, L-52FCAA8A, L-694A226E and the group-AB additions); line 134-140 is the paraphrased `L-52FCAA8A` sentence and line 147-149 is the `L-694A226E` row with no `.describe(...)`.

Model grounding used: smithy_query operation=ListAWSDefaultServiceQuotas and shape=ServiceQuota on services/service-com-amazonaws-servicequotas-servicequotasv20190624/smithy-model/com-amazonaws-servicequotas-servicequotasv20190624.json.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout (the /__admin/health endpoint answers 200 and the data listener accepts).
2. Call `ServiceQuotasV20190624.ListAWSDefaultServiceQuotas` with `{"ServiceCode": "dataexchange"}`, following `NextToken` until it is absent, and concatenate every page's `Quotas`.
3. Index the result by `QuotaCode`.
4. Observed: only 13 codes are present; the 20 codes listed in the evidence resolve to no element, `L-694A226E` has no `Description`, and `L-52FCAA8A`'s `Description` reads "(i.e jobs IN_PROGRESS)" instead of AWS's "(i.e. jobs with IN_PROGRESS state)".
5. Expected: one `ServiceQuota` per published `QuotaCode` for `dataexchange`, each with the `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `QuotaArn` and `Description` AWS publishes under that code.
6. Re-replay fixture `service-quotas-catalog-list-aws-default-service-quotas-dataexchange` step `task#1` to confirm a fix.
