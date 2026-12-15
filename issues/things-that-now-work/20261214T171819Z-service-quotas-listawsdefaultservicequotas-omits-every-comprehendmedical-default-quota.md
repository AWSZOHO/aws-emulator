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
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A599138D"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-A7A39B63"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-C66FE385"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-CA412BC4"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-D2B25B86"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-D3E9A826"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-DA25DEBE"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-E2695FEA"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-E5CDCBCE"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-ECD06837"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-F142A440"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-FA0DC70B"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-FFBD9DE3"]
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: 0250dbcb623b526d4f4cd1e4f3984673e3a15477

# service-quotas ListAWSDefaultServiceQuotas omits every comprehendmedical default quota row

> _Note: this issue was identified against the code base at commit `0250dbcb623b526d4f4cd1e4f3984673e3a15477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
Cause 1 of 1: the emulator's seeded default-quota catalog has no rows at all for ServiceCode "comprehendmedical", so ListAWSDefaultServiceQuotas(ServiceCode="comprehendmedical") answers 200 with a Quotas list that is missing all 27 of the quotas AWS publishes for Amazon Comprehend Medical. Fixture service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical, step task#1.

AWS: ListAWSDefaultServiceQuotas returns the AWS default (as-shipped) quota values for the requested ServiceCode. Smithy (com.amazonaws.servicequotas#ServiceQuotasV20190624): ListAWSDefaultServiceQuotas input ServiceCode @required, @length 1..63, @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$; output {Quotas: ServiceQuotaListDefinition, NextToken}; errors AccessDeniedException 403, IllegalArgumentException 400, InvalidPaginationTokenException 400, NoSuchResourceException 404, ServiceException 500, TooManyRequestsException 429; paginated items=Quotas, pageSize=MaxResults. The per-service quota rows themselves are not in the model, so for their content this is recorded behavior only: the recording shows a 200 whose Quotas list carries one ServiceQuota per published Comprehend Medical quota, each with QuotaCode, QuotaName, Description, ServiceCode="comprehendmedical", ServiceName="Amazon Comprehend Medical", Adjustable, GlobalQuota, Unit, Value and (where the quota is a request rate) Period and UsageMetric. The QuotaArn is the template arn:aws:servicequotas:<region>::<serviceCode>/<quotaCode> — the region and account segments come from the caller's endpoint/credentials, not from any one recording.

Emulator: status matches (200 expected, 200 actual) but every one of the 27 recorded rows is reported `missing ... got None` for this ServiceCode. The absent QuotaCodes are L-067D6AC2, L-0F270C16, L-2E4FECDB, L-2FF7DD8B, L-362B6CD2, L-5C7158CA, L-65E555CE, L-697FACA2, L-6D2451A2, L-861CEBF7, L-898A29B5, L-9160F74C, L-92538F24, L-94FD3525, L-A599138D, L-A7A39B63, L-C66FE385, L-CA412BC4, L-D2B25B86, L-D3E9A826, L-DA25DEBE, L-E2695FEA, L-E5CDCBCE, L-ECD06837, L-F142A440, L-FA0DC70B and L-FFBD9DE3. No row for comprehendmedical is produced at all; the response is an empty/short Quotas list rather than an error.

Why: a client that enumerates a service's default quotas to size work, pick an adjustable quota to request an increase on, or assert a per-operation TPS ceiling sees Comprehend Medical as a service with no quotas. Because the call succeeds with 200, the gap is indistinguishable from "this service genuinely publishes no quotas" — code branches on the empty list instead of retrying or failing, and a subsequent GetAWSDefaultServiceQuota/RequestServiceQuotaIncrease for any of the codes above cannot be constructed.

Fix: the service-quotas default-quota catalog (the seed data the ListAWSDefaultServiceQuotas handler reads) needs a comprehendmedical entry carrying all 27 rows with their recorded QuotaName/Description/Adjustable/GlobalQuota/Unit/Value, plus Period and UsageMetric on the TPS rows; the handler itself returns the right shape for the service codes that are seeded, so this is a catalog-population gap rather than a serializer bug.

Related but NOT covering this: the open default-quota catalog group issues cover other service codes — notably 20261212T085052Z-service-quotas-default-quota-catalog-group-aj-acm-acm-pca.md covers `comprehend` but not `comprehendmedical`, and the replay reports this cluster with no owning issue.

Traces: service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical#task#1.

## Evidence
Replay cluster (simparity-wire-aws-v1), fixture service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical, step task#1, verdict mismatch, expected_status 200, actual_status 200, owned_by [] (net-new), stub_path "".

Expected vs actual, examples from the cluster detail (all 27 codes behave identically):
- $.Quotas[QuotaCode="L-CA412BC4"]: expected {'Adjustable': True, 'Description': 'The maximum transactions per second (TPS) for the StartEntitiesDetectionV2Job operation.', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::comprehendmedical/L-CA412BC4', 'QuotaCode': 'L-CA412BC4', 'QuotaName': 'Transactions per second (TPS) for the StartEntitiesDetectionV2Job operation', 'ServiceCode': 'comprehendmedical', 'ServiceName': 'Amazon Comprehend Medical', 'Unit': 'None', 'Value': 5.0} — got None (row absent).
- $.Quotas[QuotaCode="L-2E4FECDB"]: expected the DescribeEntitiesDetectionV2Job TPS row, Adjustable True, Value 10.0 — got None.
- $.Quotas[QuotaCode="L-067D6AC2"]: expected 'Maximum document size (UTF-8 characters) for the DetectPHI operation', Adjustable False, Unit 'Kilobytes', Value 20.0 — got None.
- $.Quotas[QuotaCode="L-E2695FEA"]: expected 'Minimum size of batch jobs (all files)', Adjustable False, Unit 'Bytes', Value 1.0 — got None.

Divergence key: service=service-quotas|ListAWSDefaultServiceQuotas|status=200->200|keys=$.Quotas[QuotaCode="L-067D6AC2"],$.Quotas[QuotaCode="L-0F270C16"],$.Quotas[QuotaCode="L-2E4FECDB"],$.Quotas[QuotaCode="L-2FF7DD8B"],$.Quotas[QuotaCode="L-362B6CD2"],$.Quotas[QuotaCode="L-5C7158CA"],$.Quotas[QuotaCode="L-65E555CE"],$.Quotas[QuotaCode="L-697FACA2"],$.Quotas[QuotaCode="L-6D2451A2"],$.Quotas[QuotaCode="L-861CEBF7"],$.Quotas[QuotaCode="L-898A29B5"],$.Quotas[QuotaCode="L-9160F74C"],$.Quotas[QuotaCode="L-92538F24"],$.Quotas[QuotaCode="L-94FD3525"],$.Quotas[QuotaCode="L-A599138D"],$.Quotas[QuotaCode="L-A7A39B63"],$.Quotas[QuotaCode="L-C66FE385"],$.Quotas[QuotaCode="L-CA412BC4"],$.Quotas[QuotaCode="L-D2B25B86"],$.Quotas[QuotaCode="L-D3E9A826"],$.Quotas[QuotaCode="L-DA25DEBE"],$.Quotas[QuotaCode="L-E2695FEA"],$.Quotas[QuotaCode="L-E5CDCBCE"],$.Quotas[QuotaCode="L-ECD06837"],$.Quotas[QuotaCode="L-F142A440"],$.Quotas[QuotaCode="L-FA0DC70B"],$.Quotas[QuotaCode="L-FFBD9DE3"]

Note: region/account segments of QuotaArn and any request id are per-environment values, not requirements; the requirement is that each listed QuotaCode is present with the stated QuotaName, Description, Adjustable, GlobalQuota, Unit and Value.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
2. Replay fixture service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical, step task#1 — i.e. call service-quotas ListAWSDefaultServiceQuotas with {"ServiceCode": "comprehendmedical"} against the emulator's data listener.
3. Observe HTTP 200 with a Quotas list that contains none of the 27 comprehendmedical QuotaCodes (L-067D6AC2 ... L-FFBD9DE3); the recorded AWS response returns all 27 ServiceQuota rows with ServiceCode "comprehendmedical" and ServiceName "Amazon Comprehend Medical".
4. Compare any single code, e.g. GetAWSDefaultServiceQuota(ServiceCode="comprehendmedical", QuotaCode="L-CA412BC4"), which cannot resolve because the row is not seeded.

## Resolution and residual gap

The claim that this ServiceCode has "no rows at all" does not hold against the current checkout: fourteen rows were already published under `comprehendmedical` with ServiceName "Amazon Comprehend Medical". What this fix adds is a row for every code of the 27 whose quota this report's own evidence binds — which plane the code publishes, at which limit, in which unit and with which adjustability:

* `L-067D6AC2` — the document the synchronous PHI-detection operation accepts in one call, a hard limit of the twenty thousand UTF-8 characters that operation's own input bound publishes, reported in the Kilobytes this service publishes the plane in (the same plane `L-534E8C6D` publishes for the entity-detection operation).
* `L-2E4FECDB` — the call rate of the operation that DESCRIBES an entity-detection job, 10 per second, adjustable.
* `L-CA412BC4` — the call rate of the operation that STARTS an entity-detection job, 5 per second, adjustable.
* `L-E2695FEA` — the batch-job plane published as a FLOOR: the smallest input one job's files may carry between them, 1 Byte, a hard limit.

The batch class's sentence rule now covers a plane published either way round: a name that already names its bound — a ceiling (`Maximum …`) or a floor (`Minimum …`) — states that word once, so a floor is never described as a maximum, while a name this service publishes as a sentence is still published unchanged and every other measure is still read as a ceiling.

RESIDUAL GAP, still owed: 23 QuotaCodes of this ServiceCode are published under no row — L-0F270C16, L-2FF7DD8B, L-362B6CD2, L-5C7158CA, L-65E555CE, L-697FACA2, L-6D2451A2, L-861CEBF7, L-898A29B5, L-9160F74C, L-92538F24, L-94FD3525, L-A599138D, L-A7A39B63, L-C66FE385, L-D2B25B86, L-D3E9A826, L-DA25DEBE, L-E5CDCBCE, L-ECD06837, L-F142A440, L-FA0DC70B and L-FFBD9DE3. Neither this report nor any other source available in this checkout states which quota those codes publish: not the operation or plane each one bounds, not its limit, not its unit, and not whether this service publishes it as adjustable (this service publishes rows of one class both ways round, so adjustability cannot be carried across the class). A QuotaCode identifies ONE quota, so a guessed binding would serve one quota's name, value and sentence under another AWS-minted code — the fault the catalog's own rule exists to avoid. Each of these codes is published the moment its own facts can be sourced, exactly as the four above were.
