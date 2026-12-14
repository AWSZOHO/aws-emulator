Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-067D6AC2"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-0F270C16"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-2E4FECDB"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-2FF7DD8B"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-362B6CD2"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-5C7158CA"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-65E555CE"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-697FACA2"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-6D2451A2"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-861CEBF7"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-898A29B5"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-9160F74C"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-92538F24"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-94FD3525"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A02E8922"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A599138D"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A7A39B63"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A7AB2FD9"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-BC0855C2"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-C66FE385"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-CA412BC4"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-D2B25B86"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-D3E9A826"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-DA25DEBE"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-DCCE7022"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-E2695FEA"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-E5CDCBCE"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-ECD06837"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-F142A440"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-FA0DC70B"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-FFBD9DE3"]
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: 362d1f7d555c3cf53e74eb0f67c9898097b81f99

# service-quotas: the comprehendmedical default-quota catalog is empty, so ListAWSDefaultServiceQuotas omits every recorded row

> _Note: this issue was identified against the code base at commit `362d1f7d555c3cf53e74eb0f67c9898097b81f99`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
THIS BUNDLE CARRIES 1 CAUSE; it must be closed before submitting.

Cause 1 of 1: the seeded default-quota catalog has no rows at all for ServiceCode "comprehendmedical", so ListAWSDefaultServiceQuotas answers HTTP 200 with a well-formed ListAWSDefaultServiceQuotasResponse whose Quotas list omits every quota AWS returns for that service code. This is purely a catalog-content defect: the status, the error contract and the serialization are all correct, only the Quotas membership is wrong.

AWS: recorded behavior only -- the Smithy model (Smithy: ListAWSDefaultServiceQuotas(input ListAWSDefaultServiceQuotasRequest{ServiceCode required @length 1..63 @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$, NextToken @length 0..2048 @pattern ^[a-zA-Z0-9/+]*={0,2}$, MaxResults @range 1..100}) -> ListAWSDefaultServiceQuotasResponse{Quotas: ServiceQuotaListDefinition, NextToken}, paginated inputToken=NextToken outputToken=NextToken items=Quotas pageSize=MaxResults; errors AccessDeniedException 403, IllegalArgumentException 400, InvalidPaginationTokenException 400, NoSuchResourceException 404, ServiceException 500, TooManyRequestsException 429) defines the ServiceQuota shape (ServiceCode, ServiceName, QuotaArn, QuotaCode, QuotaName, Value, Unit, Adjustable, GlobalQuota, UsageMetric, Period, QuotaContext, Description) but does not enumerate quota rows or their text, so the row set is recorded behavior only. For ServiceCode "comprehendmedical" AWS returns one ServiceQuota per Amazon Comprehend Medical default quota, each with ServiceCode "comprehendmedical", ServiceName "Amazon Comprehend Medical" and GlobalQuota false. Two row families recur in the recording: per-operation throughput rows, QuotaName using the fixed template "Transactions per second (TPS) for the <ApiName> operation" and Description using the fixed template "The maximum transactions per second (TPS) for the <ApiName> operation.", Unit "None" -- e.g. L-A7AB2FD9 DetectEntities (Value 40.0, Adjustable false), L-DCCE7022 InferICD10CM (Value 40.0, Adjustable false), L-BC0855C2 ListRxNormInferenceJobs (Value 10.0, Adjustable true); and batch-job sizing rows -- e.g. L-A02E8922 QuotaName "Maximum individual file size for batch jobs", Description "The maximum individual file size for batch jobs.", Unit "Kilobytes", Value 40.0, Adjustable false. In every message above, the only variable part is <ApiName> (taken from the operation the row describes); the rest of each template is AWS's fixed text. QuotaArn always follows arn:aws:servicequotas:<region>::comprehendmedical/<QuotaCode>; the region and account in the recording are the recording environment, not a requirement -- the requirement is that the row exists under its QuotaCode with the modelled members populated the way AWS populates them.

Emulator: all 31 recorded rows are absent -- every one reports "missing (expected {...}, got None)" against a bare $.Quotas[QuotaCode="..."] key, i.e. the row is not in the list at all rather than present-with-wrong-fields. The codes are L-067D6AC2, L-0F270C16, L-2E4FECDB, L-2FF7DD8B, L-362B6CD2, L-5C7158CA, L-65E555CE, L-697FACA2, L-6D2451A2, L-861CEBF7, L-898A29B5, L-9160F74C, L-92538F24, L-94FD3525, L-A02E8922, L-A599138D, L-A7A39B63, L-A7AB2FD9, L-BC0855C2, L-C66FE385, L-CA412BC4, L-D2B25B86, L-D3E9A826, L-DA25DEBE, L-DCCE7022, L-E2695FEA, L-E5CDCBCE, L-ECD06837, L-F142A440, L-FA0DC70B, L-FFBD9DE3. No key reports a value_mismatch, so the comprehendmedical catalog entry is effectively empty.

Why: a client enumerating Comprehend Medical default quotas, or resolving one by QuotaCode before pacing DetectEntities/InferICD10CM/InferRxNorm calls or sizing a batch job's input files, gets an empty Quotas list and a 200 -- indistinguishable from "this service has no quotas". It then treats every TPS and file-size limit as nonexistent and either throttles itself arbitrarily or submits work AWS would reject, with no error to signal the gap. On AWS the same call returns the full row set with Value, Unit, Adjustable and Description to read.

Fix: the seeded default-quota catalog data behind the ListAWSDefaultServiceQuotas handler in the service-quotas crate -- add the comprehendmedical entry with its full row set (per-operation TPS rows plus the batch-job sizing rows), each carrying ServiceName "Amazon Comprehend Medical", its own Unit/Value/Adjustable and AWS's fixed Description/QuotaName templates.

Not covered by anything open: replay reports owned_by = [] and stub_path = "" for this cluster. Earlier service-quotas issues that named comprehendmedical -- 20261123T133335Z-service-quotas-listawsdefaultservicequotas-catalog-incomplete-for-airflow-serverless-aoss-awscloudmap.md, 20261205T034339Z-service-quotas-default-quota-catalog-group-r-comprehendmedical.md and 20261207T073922Z-service-quotas-default-quota-catalog-group-y-comprehendmedical-rows-omitted.md -- are all RESOLVED and therefore cover nothing; the open catalog-group issues (e.g. 20261212T085052Z-service-quotas-default-quota-catalog-group-aj-acm-acm-pca.md and 20261206T074357Z-service-quotas-default-quota-catalog-group-t-application-signals-cassandra.md) own other service codes' replay keys, not this one.

Traces: service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical#task#1.

## Evidence
Replay of simparity-wire-aws-v1: 249 fixtures replayed, 270 steps, 107 passed, 163 mismatched, score 39.6%, bootstrap_signal false, emulator_up true, divergence_count 89. This cluster: service "service-quotas", operation ListAWSDefaultServiceQuotas, verdict mismatch, expected_status 200, actual_status 200, affected_count 1, stub_path "", owned_by [].

fixture service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical, step task#1, divergence_key service=service-quotas|ListAWSDefaultServiceQuotas|status=200->200 over 31 bare $.Quotas[QuotaCode="..."] keys. Sample detail verbatim from the replay:
  $.Quotas[QuotaCode="L-A7AB2FD9"]: missing (expected {'Adjustable': False, 'Description': 'The maximum transactions per second (TPS) for the DetectEntities operation.', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::comprehendmedical/L-A7AB2FD9', 'QuotaCode': 'L-A7AB2FD9', 'QuotaName': 'Transactions per second (TPS) for the DetectEntities operation', 'ServiceCode': 'comprehendmedical', 'ServiceName': 'Amazon Comprehend Medical', 'Unit': 'None', 'Value': 40.0}, got None)
  $.Quotas[QuotaCode="L-DCCE7022"]: missing (expected QuotaName 'Transactions per second (TPS) for the InferICD10CM operation', Value 40.0, Adjustable False, got None)
  $.Quotas[QuotaCode="L-BC0855C2"]: missing (expected QuotaName 'Transactions per second (TPS) for the ListRxNormInferenceJobs operation', Value 10.0, Adjustable True, got None)
  $.Quotas[QuotaCode="L-A02E8922"]: missing (expected QuotaName 'Maximum individual file size for batch jobs', Unit 'Kilobytes', Value 40.0, Adjustable False, got None)
  $.Quotas[QuotaCode="L-CA412BC4"]: missing.
Full key list (all 31, all reported missing, none value_mismatch): L-067D6AC2, L-0F270C16, L-2E4FECDB, L-2FF7DD8B, L-362B6CD2, L-5C7158CA, L-65E555CE, L-697FACA2, L-6D2451A2, L-861CEBF7, L-898A29B5, L-9160F74C, L-92538F24, L-94FD3525, L-A02E8922, L-A599138D, L-A7A39B63, L-A7AB2FD9, L-BC0855C2, L-C66FE385, L-CA412BC4, L-D2B25B86, L-D3E9A826, L-DA25DEBE, L-DCCE7022, L-E2695FEA, L-E5CDCBCE, L-ECD06837, L-F142A440, L-FA0DC70B, L-FFBD9DE3.

Expected: HTTP 200 with Quotas containing all 31 rows. Actual: HTTP 200 with none of them. No status, error code or error message is involved -- the divergence is entirely in the response body's Quotas list.

Model citation: Smithy ListAWSDefaultServiceQuotas -> input {ServiceCode required @length 1..63 @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$, NextToken @length 0..2048, MaxResults @range 1..100}, output {Quotas: ServiceQuotaListDefinition, NextToken}, paginated items=Quotas, errors AccessDeniedException(403)/IllegalArgumentException(400)/InvalidPaginationTokenException(400)/NoSuchResourceException(404)/ServiceException(500)/TooManyRequestsException(429). The model does not enumerate quota rows, QuotaName/Description text or Values, so those are recorded behavior only.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: replay fixture service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical, step task#1 -- ListAWSDefaultServiceQuotas with ServiceCode="comprehendmedical" (equivalently: aws service-quotas list-aws-default-service-quotas --service-code comprehendmedical against the emulator's data listener).
4. The call answers HTTP 200 with a valid ListAWSDefaultServiceQuotasResponse, but Quotas contains none of the 31 recorded QuotaCodes; every one is reported "missing ... got None".
5. Compare against the recorded AWS response for the same fixture, which carries all 31 rows with ServiceName "Amazon Comprehend Medical" and their own QuotaName/Description/Unit/Value/Adjustable.

## Resolution and residual gap

The claim that the catalog entry is EMPTY does not hold against the current checkout: ten rows are already published under `comprehendmedical` with ServiceName "Amazon Comprehend Medical" (the codes this issue does not list). What this fix adds is a row for every code of the 31 whose quota this issue's own evidence binds — which quota the code publishes, at which limit, in which unit and with which adjustability:

* `L-A7AB2FD9` — the call rate of the first-generation synchronous entity-detection operation, 40 per second, a hard limit.
* `L-DCCE7022` — the call rate of the synchronous ICD-10-CM inference operation, 40 per second, a hard limit, beside the CHARACTER rate already published for the same operation under `L-2D8DD360`: one operation carries a row of each measure and neither borrows the other's figure or adjustability.
* `L-BC0855C2` — the call rate of an inference-job LISTING operation, 10 per second, adjustable.
* `L-A02E8922` — the per-FILE batch-job plane, 40 Kilobytes, a hard limit, beside the job-wide plane already published under `L-74A11988`.

The batch class's constructor now takes its plane's own unit and limit, and the sentence rule covers both wordings this service publishes: a name that is already a sentence is published unchanged under `Description`, a name that is not is read as a statement of the maximum ("The maximum individual file size for batch jobs.").

RESIDUAL GAP, still owed: the other 27 QuotaCodes of this ServiceCode — L-067D6AC2, L-0F270C16, L-2E4FECDB, L-2FF7DD8B, L-362B6CD2, L-5C7158CA, L-65E555CE, L-697FACA2, L-6D2451A2, L-861CEBF7, L-898A29B5, L-9160F74C, L-92538F24, L-94FD3525, L-A599138D, L-A7A39B63, L-C66FE385, L-CA412BC4, L-D2B25B86, L-D3E9A826, L-DA25DEBE, L-E2695FEA, L-E5CDCBCE, L-ECD06837, L-F142A440, L-FA0DC70B, L-FFBD9DE3 — are published under no row. Neither this report nor any other source available in this checkout states which quota those codes publish: not the operation or plane each one bounds, not its limit, not its unit, and not whether this service publishes it as adjustable (this service publishes rows of one class both ways round, so adjustability cannot be carried across the class). A QuotaCode identifies ONE quota, so a guessed binding would serve one quota's name, value and sentence under another AWS-minted code — the fault the catalog's own rule exists to avoid. Each of these codes is published the moment its own facts can be sourced, exactly as the four above were.
