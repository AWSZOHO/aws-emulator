Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-0F270C16"]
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
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-D2B25B86"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-D3E9A826"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-DA25DEBE"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-E5CDCBCE"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-ECD06837"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-F142A440"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-FA0DC70B"]
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[QuotaCode="L-FFBD9DE3"]
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: 6efd39baa480037c68b7d1c2431ebb65678f00f3

# ListAWSDefaultServiceQuotas omits 23 comprehendmedical rows from the seeded default-quota catalog

> _Note: this issue was identified against the code base at commit `6efd39baa480037c68b7d1c2431ebb65678f00f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
ListAWSDefaultServiceQuotas returns HTTP 200 with a well-formed ServiceQuotaListDefinition for ServiceCode 'comprehendmedical', but the list is INCOMPLETE: 23 of the service's default quotas are absent from the returned Quotas array altogether. Every row the emulator does return for this ServiceCode matches AWS field-for-field (there is not a single value_mismatch in the cluster), so this is not a mis-binding of row payload onto the wrong QuotaCode - it is a seeded catalog that simply does not contain these 23 QuotaCodes. ONE cause, on ONE ServiceCode.

=== Cause 1 of 1: ServiceCode 'comprehendmedical' (fixture service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical, step task#1) ===
AWS: recorded behavior only - the Smithy model constrains the shape of a ServiceQuota but does not enumerate which default quotas a ServiceCode has. For ServiceCode 'comprehendmedical' AWS returns, in addition to the rows the emulator already serves, 23 further ServiceQuota entries, each a complete row: QuotaCode, QuotaName, Description, Value, Unit, Adjustable, GlobalQuota (false), ServiceCode 'comprehendmedical', ServiceName 'Amazon Comprehend Medical', and QuotaArn built as arn:aws:servicequotas:<region>::comprehendmedical/<QuotaCode> (the region segment comes from the request's endpoint, the account segment is empty for a default quota). The 23 QuotaCodes are L-0F270C16, L-2FF7DD8B, L-362B6CD2, L-5C7158CA, L-65E555CE, L-697FACA2, L-6D2451A2, L-861CEBF7, L-898A29B5, L-9160F74C, L-92538F24, L-94FD3525, L-A599138D, L-A7A39B63, L-C66FE385, L-D2B25B86, L-D3E9A826, L-DA25DEBE, L-E5CDCBCE, L-ECD06837, L-F142A440, L-FA0DC70B and L-FFBD9DE3. They are a mix of two families: document/file/batch size limits (Adjustable false, Unit 'Kilobytes' or 'Gigabytes') and per-operation transactions-per-second limits (Adjustable true, Unit 'None'). Four of them, as recorded: L-C66FE385 QuotaName 'Maximum document size (UTF-8 characters) for InferSNOMEDCT', Description 'The maximum document size (UTF-8 characters) for InferSNOMEDCT.', Unit 'Kilobytes', Value 5.0, Adjustable false; L-362B6CD2 QuotaName 'Maximum individual file size for InferSNOMEDCT batch jobs', Description 'The maximum individual file size for InferSNOMEDCT batch jobs.', Unit 'Kilobytes', Value 5.0, Adjustable false; L-FA0DC70B QuotaName 'Maximum batch job size (sum total for all the files submitted in a batch job).', Description 'The maximum batch job size (sum total for all the files submitted in a batch job).', Unit 'Gigabytes', Value 1.0, Adjustable false; L-5C7158CA QuotaName 'Transactions per second (TPS) for the StopEntitiesDetectionV2Job operation', Description 'The maximum transactions per second (TPS) for the StopEntitiesDetectionV2Job operation.', Unit 'None', Value 5.0, Adjustable true. Status 200, no error code, no error message. Hypothesis: the per-operation TPS rows follow the fixed template 'Transactions per second (TPS) for the <OperationName> operation' / 'The maximum transactions per second (TPS) for the <OperationName> operation.', with <OperationName> the Comprehend Medical API the row covers; the size rows follow 'Maximum document size (UTF-8 characters) for <OperationName>' / 'Maximum individual file size for <OperationName> batch jobs'.
Emulator: returns 200 and a Quotas array that contains none of those 23 QuotaCodes. The replay reports each of the 23 as a whole-row 'missing (expected {...}, got None)' - there is no partially populated row and no mismatched member, so the rows are not shifted onto other codes, they are not emitted at all. The response envelope, status and NextToken handling are correct.
Why: a client reads a default quota by QuotaCode, which is the stable identifier this API exists to provide, and a client that enumerates ListAWSDefaultServiceQuotas for 'comprehendmedical' to discover what limits exist gets a catalog that is short by 23 entries. Code that pre-flights a document against 'Maximum document size (UTF-8 characters) for InferSNOMEDCT' before calling InferSNOMEDCT, that sizes a batch job against the 1 GB batch-job limit, or that looks up the TPS limit for StopEntitiesDetectionV2Job to pace its calls, finds no row for the code and either crashes on the absent entry or silently treats the limit as unbounded. Paginating clients also see a shorter total than AWS returns for the same ServiceCode.
Fix: the seeded default-quota catalog that backs ListAWSDefaultServiceQuotas - the per-ServiceCode quota table keyed by QuotaCode - for ServiceCode 'comprehendmedical'. The 23 missing QuotaCodes must be added as full rows carrying QuotaName, Description, Value, Unit, Adjustable, GlobalQuota, ServiceCode, ServiceName and QuotaArn. No change to the handler, serializer or status is needed: status, envelope and the rows already present all match.
Traces: fixture service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical, step task#1.

Note: the open issues named 'default-quota catalog group ...' (for example 20261212T085052Z-service-quotas-default-quota-catalog-group-aj-acm-acm-pca.md, which covers 'comprehend', and 20261215T074718Z-service-quotas-default-quota-catalog-group-d1-sns.md) describe catalog defects on OTHER ServiceCodes; none of them covers 'comprehendmedical', and the replay reports this cluster with an empty owned_by, so this ServiceCode goes unexercised unless this issue is closed on its own.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout: 249 fixtures replayed, 270 steps, 111 passed, 159 mismatched, 0 errored, 0 blocked, score 41.1%, bootstrap_signal false (emulator up: /__admin/health answered 200 and the data listener accepts). 85 divergence clusters, all of them service-quotas / ListAWSDefaultServiceQuotas, verdict=mismatch, expected_status 200 -> actual_status 200 (body-content divergence only). 84 of the 85 carry a non-empty owned_by naming an open issue; this one is the only cluster with owned_by empty and stub_path empty.

Cause 1 - fixture service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical, step task#1 (affected_count 1), verdict mismatch, expected_status 200, actual_status 200:
  $.Quotas[QuotaCode="L-C66FE385"]: missing - expected {'Adjustable': False, 'Description': 'The maximum document size (UTF-8 characters) for InferSNOMEDCT.', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::comprehendmedical/L-C66FE385', 'QuotaCode': 'L-C66FE385', 'QuotaName': 'Maximum document size (UTF-8 characters) for InferSNOMEDCT', 'ServiceCode': 'comprehendmedical', 'ServiceName': 'Amazon Comprehend Medical', 'Unit': 'Kilobytes', 'Value': 5.0}, got None
  $.Quotas[QuotaCode="L-FA0DC70B"]: missing - expected {'Adjustable': False, 'Description': 'The maximum batch job size (sum total for all the files submitted in a batch job).', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::comprehendmedical/L-FA0DC70B', 'QuotaCode': 'L-FA0DC70B', 'QuotaName': 'Maximum batch job size (sum total for all the files submitted in a batch job).', 'ServiceCode': 'comprehendmedical', 'ServiceName': 'Amazon Comprehend Medical', 'Unit': 'Gigabytes', 'Value': 1.0}, got None
  $.Quotas[QuotaCode="L-362B6CD2"]: missing - expected {'Adjustable': False, 'Description': 'The maximum individual file size for InferSNOMEDCT batch jobs.', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::comprehendmedical/L-362B6CD2', 'QuotaCode': 'L-362B6CD2', 'QuotaName': 'Maximum individual file size for InferSNOMEDCT batch jobs', 'ServiceCode': 'comprehendmedical', 'ServiceName': 'Amazon Comprehend Medical', 'Unit': 'Kilobytes', 'Value': 5.0}, got None
  $.Quotas[QuotaCode="L-5C7158CA"]: missing - expected {'Adjustable': True, 'Description': 'The maximum transactions per second (TPS) for the StopEntitiesDetectionV2Job operation.', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::comprehendmedical/L-5C7158CA', 'QuotaCode': 'L-5C7158CA', 'QuotaName': 'Transactions per second (TPS) for the StopEntitiesDetectionV2Job operation', 'ServiceCode': 'comprehendmedical', 'ServiceName': 'Amazon Comprehend Medical', 'Unit': 'None', 'Value': 5.0}, got None
  ... and the same whole-row 'missing' verdict for L-0F270C16, L-2FF7DD8B, L-65E555CE, L-697FACA2, L-6D2451A2, L-861CEBF7, L-898A29B5, L-9160F74C, L-92538F24, L-94FD3525, L-A599138D, L-A7A39B63, L-D2B25B86, L-D3E9A826, L-DA25DEBE, L-E5CDCBCE, L-ECD06837, L-F142A440 and L-FFBD9DE3 (23 QuotaCodes in all, per the cluster's divergence_key).

No member of this cluster is a value_mismatch: every divergence key is a whole-row absence, so the rows the emulator does serve for 'comprehendmedical' are correct and only these 23 are absent.

Model cited (services/service-com-amazonaws-servicequotas-servicequotasv20190624/smithy-model/com-amazonaws-servicequotas-servicequotasv20190624.json): ListAWSDefaultServiceQuotas input ServiceCode @required @length 1..63 @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$, NextToken, MaxResults @range 1..100; output {NextToken, Quotas: ServiceQuotaListDefinition}; errors AccessDeniedException(403), IllegalArgumentException(400), InvalidPaginationTokenException(400), NoSuchResourceException(404), ServiceException(500), TooManyRequestsException(429); paginated inputToken=NextToken outputToken=NextToken items=Quotas pageSize=MaxResults. The model does not enumerate which default quotas a ServiceCode carries, so the per-ServiceCode row set is recorded behavior only.

## Steps to Reproduce
1. Clone this repository and build/boot the emulator from this checkout; confirm /__admin/health answers 200 and the data listener accepts connections.
2. Replay the wire fixture corpus for trace set simparity-wire-aws-v1.
3. Inspect the step for fixture service-quotas-catalog-list-aws-default-service-quotas-comprehendmedical, step task#1 - i.e. call service-quotas ListAWSDefaultServiceQuotas with ServiceCode='comprehendmedical' and page through the result.
4. Observe HTTP 200 and a well-formed Quotas list whose entries all match AWS, but which contains no entry for QuotaCode L-C66FE385, L-FA0DC70B, L-362B6CD2, L-5C7158CA or the other 19 codes listed in the evidence; AWS returns all 23 as complete ServiceQuota rows.

## Resolution and residual gap

Four of the 23 codes are published now — every one whose quota this report's own evidence binds: which plane the code publishes, under which name, at which limit, in which unit and with which adjustability.

* `L-C66FE385` — the document the synchronous SNOMED CT linking operation accepts in one call, a hard limit of five of this service's Kilobytes, published under a name that states the operation BARE rather than as `the <Api> operation`.
* `L-362B6CD2` — the per-FILE ceiling of that family's batch jobs, five Kilobytes, a hard limit.
* `L-FA0DC70B` — the job-wide batch ceiling published for a batch job of any family, one Gigabyte, a hard limit, beside the ontology-linking family's own (`L-74A11988`).
* `L-5C7158CA` — the call rate of the operation that STOPS an entity-detection job, 5 per second, adjustable.

Two things the size class publishes are now the ROW's own rather than derived: the limit, because this service publishes the document plane at five Kilobytes for one operation whose input accepts ten thousand UTF-8 characters and at ten for another that accepts the same ten thousand; and the name, because the bounded operation is published either as `the <Api> operation` or bare. The sentence rule now also covers a name that OPENS with the bound it states and already closes with a full stop: such a name is read as a statement of that bound (`The maximum …`) and closes with that one stop, while a name that states its plane mid-name and is published as a sentence is still published unchanged.

RESIDUAL GAP, still owed: 19 QuotaCodes of this ServiceCode are published under no row — L-0F270C16, L-2FF7DD8B, L-65E555CE, L-697FACA2, L-6D2451A2, L-861CEBF7, L-898A29B5, L-9160F74C, L-92538F24, L-94FD3525, L-A599138D, L-A7A39B63, L-D2B25B86, L-D3E9A826, L-DA25DEBE, L-E5CDCBCE, L-ECD06837, L-F142A440 and L-FFBD9DE3. Neither this report nor any other source available in this checkout states which quota those codes publish: not the operation or plane each one bounds, not its limit, not its unit, and not whether this service publishes it as adjustable (this service publishes rows of one class both ways round, and publishes the same plane at different limits for different operations, so neither adjustability nor a figure can be carried across the class). A QuotaCode identifies ONE quota, so a guessed binding would serve one quota's name, value and sentence under another AWS-minted code — the fault the catalog's own rule exists to avoid. Each of these codes is published the moment its own facts can be sourced, exactly as the four above were.
