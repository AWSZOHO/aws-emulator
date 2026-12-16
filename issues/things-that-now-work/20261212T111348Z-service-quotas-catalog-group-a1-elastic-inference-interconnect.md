Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-catalog-list-aws-default-service-quotas-elastic-inference
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-catalog-list-aws-default-service-quotas-elastic-inference service-quotas-catalog-list-aws-default-service-quotas-emr-serverless service-quotas-catalog-list-aws-default-service-quotas-inspector2 service-quotas-catalog-list-aws-default-service-quotas-license-manager-linux-subscriptions service-quotas-catalog-list-aws-default-service-quotas-opensearch service-quotas-catalog-list-aws-default-service-quotas-pcs service-quotas-catalog-list-aws-default-service-quotas-private-networks service-quotas-catalog-list-aws-default-service-quotas-resource-groups service-quotas-catalog-list-aws-default-service-quotas-thinclient service-quotas-catalog-list-aws-default-service-quotas-timestream-influxdb service-quotas-catalog-list-aws-default-service-quotas-interconnect service-quotas-catalog-list-aws-default-service-quotas-kinesisanalytics service-quotas-catalog-list-aws-default-service-quotas-launchwizard service-quotas-catalog-list-aws-default-service-quotas-license-manager-user-subscriptions service-quotas-catalog-list-aws-default-service-quotas-marketplaceagreement service-quotas-catalog-list-aws-default-service-quotas-migrationhubstrategy service-quotas-catalog-list-aws-default-service-quotas-qapps service-quotas-catalog-list-aws-default-service-quotas-refactor-spaces service-quotas-catalog-list-aws-default-service-quotas-route53profiles service-quotas-catalog-list-aws-default-service-quotas-scn service-quotas-catalog-list-aws-default-service-quotas-tnb service-quotas-catalog-list-aws-default-service-quotas-wam service-quotas-catalog-list-aws-default-service-quotas-ivschat service-quotas-catalog-list-aws-default-service-quotas-memorydb service-quotas-catalog-list-aws-default-service-quotas-kafkaconnect service-quotas-catalog-list-aws-default-service-quotas-migrationhuborchestrator service-quotas-catalog-list-aws-default-service-quotas-networkmonitor service-quotas-catalog-list-aws-default-service-quotas-securityagent service-quotas-catalog-list-aws-default-service-quotas-serverlessrepo service-quotas-catalog-list-aws-default-service-quotas-ssm-sap service-quotas-catalog-list-aws-default-service-quotas-support service-quotas-catalog-list-aws-default-service-quotas-translate service-quotas-catalog-list-aws-default-service-quotas-kendra service-quotas-catalog-list-aws-default-service-quotas-kendra-ranking service-quotas-catalog-list-aws-default-service-quotas-m2 service-quotas-catalog-list-aws-default-service-quotas-networkinsights service-quotas-catalog-list-aws-default-service-quotas-lakeformation service-quotas-catalog-list-aws-default-service-quotas-mediaconnect service-quotas-catalog-list-aws-default-service-quotas-proton service-quotas-catalog-list-aws-default-service-quotas-securityhub service-quotas-catalog-list-aws-default-service-quotas-lex service-quotas-catalog-list-aws-default-service-quotas-neptune service-quotas-catalog-list-aws-default-service-quotas-rtbfabric service-quotas-catalog-list-aws-default-service-quotas-social-messaging service-quotas-catalog-list-aws-default-service-quotas-supportauthz
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas|ListAWSDefaultServiceQuotas|2xx->2xx|$.Quotas[*]
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: b9adc4026776a7467c1feadd04f26fc35d461acd

# service-quotas catalog group A1 (elastic-inference, interconnect, ivschat, kafkaconnect, kendra, kendra-ranking, lakeformation, lex): ListAWSDefaultServiceQuotas serves an empty Quotas list

> _Note: this issue was identified against the code base at commit `b9adc4026776a7467c1feadd04f26fc35d461acd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
8 net-new causes, one per ServiceCode group whose default-quota catalog entry is entirely absent from the emulator's seeded catalog. Every cause answers 200 with Quotas serialized as an empty list, so the divergence is reported as `$.Quotas[0]: missing ... got None` for every index AWS returns.

Shared model citation for all eight causes -- Smithy: ListAWSDefaultServiceQuotas(input ListAWSDefaultServiceQuotasRequest{ServiceCode required @length 1..63 @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$, NextToken @length 0..2048, MaxResults @range 1..100}) -> ListAWSDefaultServiceQuotasResponse{Quotas: ServiceQuotaListDefinition, NextToken}, paginated items=Quotas; errors AccessDeniedException 403, IllegalArgumentException 400, InvalidPaginationTokenException 400, NoSuchResourceException 404, ServiceException 500, TooManyRequestsException 429. ServiceQuota carries ServiceCode, ServiceName, QuotaArn, QuotaCode, QuotaName, Value (@range 0..10000000000), Unit, Adjustable (default false), GlobalQuota (default false), UsageMetric (MetricInfo: MetricNamespace, MetricName, MetricDimensions, MetricStatisticRecommendation @pattern ^(Sum|Maximum)$), Period (QuotaPeriod: PeriodValue, PeriodUnit), QuotaContext and Description (@length 0..350). The model does NOT enumerate quota rows or their text, so each row set below is recorded behavior only. QuotaArn always follows arn:aws:servicequotas:<region>::<ServiceCode>/<QuotaCode>; the region and account in the recordings belong to the recording environment and are not a requirement -- the requirement is that the row exists under its QuotaCode with the modelled members populated as AWS populates them.

Related open issues (20261212T085052Z-service-quotas-default-quota-catalog-group-aj-acm-acm-pca.md, 20261206T074357Z-service-quotas-default-quota-catalog-group-t-application-signals-cassandra.md) describe the same class of fault for OTHER ServiceCodes. Replay reports owned_by = [] and stub_path = "" for every cluster below, so none of those issues re-replays these fixtures.

Cause 1 of 8: elastic-inference catalog entry absent (cluster also covers emr-serverless, inspector2, license-manager-linux-subscriptions, opensearch, pcs, private-networks, resource-groups, thinclient, timestream-influxdb -- 10 fixtures share this divergence).
AWS: recorded behavior only -- for ServiceCode "elastic-inference" AWS returns the Amazon Elastic Inference default quota rows (ServiceName "Amazon Elastic Inference", Unit "None", GlobalQuota false), e.g. L-495D9A1B QuotaName "Number of Elastic Inference accelerators", Description "The maximum number of Elastic Inference accelerators that you can request in this Region.", Adjustable true, Value 5.0. The nine other ServiceCodes in this cluster likewise each return their own non-empty row set.
Emulator: Quotas is empty -- `$.Quotas[0]: missing (expected {...L-495D9A1B...}, got None)`; status is 200 both sides.
Why: a client enumerating a service's default quotas, or resolving one by QuotaCode, concludes the service has no quotas at all instead of reading the accelerator/row limits AWS publishes; on AWS the same call returns the full row set.
Fix: the seeded default-quota catalog data behind the ListAWSDefaultServiceQuotas handler -- add entries for elastic-inference and for the nine other ServiceCodes in this cluster, each with its full row set.
Traces: service-quotas-catalog-list-aws-default-service-quotas-elastic-inference#task#1 (cluster of 10).

Cause 2 of 8: interconnect catalog entry absent (cluster also covers kinesisanalytics, launchwizard, license-manager-user-subscriptions, marketplaceagreement, migrationhubstrategy, qapps, refactor-spaces, route53profiles, scn, tnb, wam -- 12 fixtures).
AWS: recorded behavior only -- for ServiceCode "interconnect" (ServiceName "AWS Interconnect", Unit "None", GlobalQuota false, Adjustable true) AWS returns four rows: L-14D2B214 "Last Mile Connections Per Provider" Value 2.0, L-29F85628 "Interconnect Outstanding Requested Connections" Value 4.0, L-7B96960D "Multicloud Connections Per Provider" Value 2.0, L-00139C4D "Interconnect Maximum Created Connections" Value 10.0, with the fixed Description template "The maximum number of <connection class> AWS Interconnect connections allowed per <scope>."
Emulator: Quotas is empty -- `$.Quotas[0]` through `$.Quotas[3]` all report missing/got None.
Why: a client provisioning interconnect capacity cannot read the per-provider or per-account connection limits and sees a service with zero quotas.
Fix: the seeded default-quota catalog data behind the ListAWSDefaultServiceQuotas handler -- add the interconnect entry and the eleven other ServiceCodes in this cluster.
Traces: service-quotas-catalog-list-aws-default-service-quotas-interconnect#task#1 (cluster of 12).

Cause 3 of 8: ivschat catalog entry absent (cluster also covers memorydb -- 2 fixtures).
AWS: recorded behavior only -- for ServiceCode "ivschat" (ServiceName "Amazon Interactive Video Service Chat", GlobalQuota false) AWS returns eight rows, among them L-0CF8D910 "Rate of DisconnectUser requests" Value 100.0 with Period {PeriodUnit SECOND, PeriodValue 1}, L-85B84D18 "Rooms" Value 50000.0 Adjustable true, L-12580D29 "Message review handler timeout period" Unit "Milliseconds" Value 200.0 Adjustable false, L-F87B0F22 "Logging Configurations" Value 10.0.
Emulator: Quotas is empty -- `$.Quotas[0]`..`$.Quotas[7]` all missing.
Why: a chat client cannot discover room, logging-configuration or request-rate limits, and the Unit "Milliseconds" timeout row is unavailable, so timeout handling is sized blind.
Fix: the seeded default-quota catalog data behind the ListAWSDefaultServiceQuotas handler -- add the ivschat and memorydb entries with their full row sets.
Traces: service-quotas-catalog-list-aws-default-service-quotas-ivschat#task#1 (cluster of 2).

Cause 4 of 8: kafkaconnect catalog entry absent (cluster also covers migrationhuborchestrator, networkmonitor, securityagent, serverlessrepo, ssm-sap, support, translate -- 8 fixtures).
AWS: recorded behavior only -- for ServiceCode "kafkaconnect" (ServiceName "Managed Streaming for Kafka Connect", Unit "None", GlobalQuota false, Adjustable true) AWS returns L-F71212B3 "Maximum custom plugins" Value 100.0, L-5BED8C47 "Maximum worker configurations" Value 100.0, L-C78B0952 "Maximum connect workers" Value 60.0 with the fixed Description "The maximum number of connect workers per Region. If a connector has auto-scaling turned on, the maximum number of workers configured counts towards quota usage instead of the number of connect workers in use at a given time."
Emulator: Quotas is empty -- `$.Quotas[0]`..`$.Quotas[2]` missing.
Why: a client sizing an MSK Connect deployment reads no plugin/worker limits at all.
Fix: the seeded default-quota catalog data behind the ListAWSDefaultServiceQuotas handler -- add the kafkaconnect entry and the seven other ServiceCodes in this cluster.
Traces: service-quotas-catalog-list-aws-default-service-quotas-kafkaconnect#task#1 (cluster of 8).

Cause 5 of 8: kendra catalog entry absent.
AWS: recorded behavior only -- for ServiceCode "kendra" (ServiceName "Amazon Kendra", GlobalQuota false, Adjustable true) AWS returns 28 rows, among them L-7107C1BC "Characters in query text" Value 1000.0, L-4E1777B8 "Query suggestions returned in API" Value 10.0, L-C0EA1398 "Thesaurus file size" Unit "Megabytes" Value 5.0, L-740FA277 "Spell correction query suggestions" Value 1.0, L-31DA7514 "Query suggestions max additional response attributes in API".
Emulator: Quotas is empty -- all 28 indices `$.Quotas[0]`..`$.Quotas[27]` report missing/got None.
Why: a client validating query text length or suggestion counts before calling Kendra finds no limits and either skips validation or treats the service as unprovisioned.
Fix: the seeded default-quota catalog data behind the ListAWSDefaultServiceQuotas handler -- add the kendra entry with its full 28-row set, including the Unit "Megabytes" rows.
Traces: service-quotas-catalog-list-aws-default-service-quotas-kendra#task#1.

Cause 6 of 8: kendra-ranking catalog entry absent (cluster also covers m2, networkinsights -- 3 fixtures).
AWS: recorded behavior only -- for ServiceCode "kendra-ranking" (ServiceName "Amazon Kendra Intelligent Ranking", Unit "None", GlobalQuota false) AWS returns six rows: L-C0B580BB "Maximum tokens per document body" Value 200.0 Adjustable false, L-B329A296 "Maximum tokens per document title" Value 100.0 Adjustable false, L-287E18CF "Maximum documents per group per Rescore request" Value 3.0 Adjustable false, L-B6E8F579 "Rescore capacity units per account" Value 50.0 Adjustable true, L-B4084F86 and one further row.
Emulator: Quotas is empty -- `$.Quotas[0]`..`$.Quotas[5]` missing.
Why: a client batching Rescore requests cannot read the per-group document cap or the token caps, so it sends requests AWS would reject.
Fix: the seeded default-quota catalog data behind the ListAWSDefaultServiceQuotas handler -- add the kendra-ranking, m2 and networkinsights entries.
Traces: service-quotas-catalog-list-aws-default-service-quotas-kendra-ranking#task#1 (cluster of 3).

Cause 7 of 8: lakeformation catalog entry absent (cluster also covers mediaconnect, proton, securityhub -- 4 fixtures).
AWS: recorded behavior only -- for ServiceCode "lakeformation" (ServiceName "AWS Lake Formation", Unit "None", GlobalQuota false, Adjustable true) AWS returns seven rows: L-3D55E97C "Length of a path that can be registered" Value 700.0, L-B0A837CA "Number of registered paths" Value 10000.0, L-3E3798DF "Number of data lake administrators" Value 30.0, L-F165AF61 "Number of lf tag per account" Value 1000.0, L-47097528 "Number of tag values per lf tag", plus two further rows.
Emulator: Quotas is empty -- `$.Quotas[0]`..`$.Quotas[6]` missing.
Why: a governance client cannot read registered-path, administrator or LF-tag limits, so it cannot pre-validate a Lake Formation registration.
Fix: the seeded default-quota catalog data behind the ListAWSDefaultServiceQuotas handler -- add the lakeformation, mediaconnect, proton and securityhub entries.
Traces: service-quotas-catalog-list-aws-default-service-quotas-lakeformation#task#1 (cluster of 4).

Cause 8 of 8: lex catalog entry absent (cluster also covers neptune, rtbfabric, social-messaging, supportauthz -- 5 fixtures).
AWS: recorded behavior only -- for ServiceCode "lex" (ServiceName "Amazon Lex", Unit "None", GlobalQuota false) AWS returns 13 rows, among them L-824BBA1D "Custom slot type values and synonyms per bot locale (V2)" Value 50000.0 Adjustable false, L-9030FC28 "Slots per bot locale (V2)" Value 2000.0 Adjustable false, L-36FA8BD2 "Bots per account (V2)" Value 100.0 Adjustable true, L-4F321B43 "Characters per sample utterance (V2)" Value 500.0 Adjustable false.
Emulator: Quotas is empty -- `$.Quotas[0]`..`$.Quotas[12]` missing.
Why: a bot-authoring client cannot read slot, utterance or per-account bot limits, so it cannot tell an over-large bot definition from a valid one before import.
Fix: the seeded default-quota catalog data behind the ListAWSDefaultServiceQuotas handler -- add the lex, neptune, rtbfabric, social-messaging and supportauthz entries.
Traces: service-quotas-catalog-list-aws-default-service-quotas-lex#task#1 (cluster of 5).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 249 fixtures replayed, 270 steps, 106 passed, 164 mismatched, 0 errored, 0 blocked, score 39.3%, divergence_count 90.

All eight clusters: service "service-quotas", operation ListAWSDefaultServiceQuotas, verdict mismatch, expected_status 200, actual_status 200, stub_path "", owned_by [] -- the divergence is entirely in the response body's Quotas list, which the emulator serializes empty.

Cause 1 -- fixture service-quotas-catalog-list-aws-default-service-quotas-elastic-inference, step task#1, affected_count 10, divergence_key service=service-quotas|ListAWSDefaultServiceQuotas|status=200->200|keys=$.Quotas[0]. Detail: "$.Quotas[0]: missing (expected {'Adjustable': True, 'Description': 'The maximum number of Elastic Inference accelerators that you can request in this Region.', 'GlobalQuota': False, 'QuotaArn': 'arn:aws:servicequotas:us-west-2::elastic-inference/L-495D9A1B', 'QuotaCode': 'L-495D9A1B', 'QuotaName': 'Number of Elastic Inference accelerators', 'ServiceCode': 'elastic-inference', 'ServiceName': 'Amazon Elastic Inference', 'Unit': 'None', 'Value': 5.0}, got None)". Other cluster members: emr-serverless, inspector2, license-manager-linux-subscriptions, opensearch, pcs, private-networks, resource-groups, thinclient, timestream-influxdb.

Cause 2 -- fixture ...-interconnect, step task#1, affected_count 12, keys=$.Quotas[0],$.Quotas[1],$.Quotas[2],$.Quotas[3]; every index missing/got None (L-14D2B214 2.0, L-29F85628 4.0, L-7B96960D 2.0, L-00139C4D 10.0).

Cause 3 -- fixture ...-ivschat, step task#1, affected_count 2, keys=$.Quotas[0]..$.Quotas[7]; all missing (L-0CF8D910 100.0, L-85B84D18 50000.0, L-12580D29 200.0 Milliseconds, L-F87B0F22 10.0).

Cause 4 -- fixture ...-kafkaconnect, step task#1, affected_count 8, keys=$.Quotas[0],$.Quotas[1],$.Quotas[2]; all missing (L-F71212B3 100.0, L-5BED8C47 100.0, L-C78B0952 60.0).

Cause 5 -- fixture ...-kendra, step task#1, affected_count 1, keys=$.Quotas[0]..$.Quotas[27]; all 28 missing (L-7107C1BC 1000.0, L-4E1777B8 10.0, L-C0EA1398 5.0 Megabytes, L-740FA277 1.0, L-31DA7514 ...).

Cause 6 -- fixture ...-kendra-ranking, step task#1, affected_count 3, keys=$.Quotas[0]..$.Quotas[5]; all missing (L-C0B580BB 200.0, L-B329A296 100.0, L-287E18CF 3.0, L-B6E8F579 50.0, L-B4084F86 ...).

Cause 7 -- fixture ...-lakeformation, step task#1, affected_count 4, keys=$.Quotas[0]..$.Quotas[6]; all missing (L-3D55E97C 700.0, L-B0A837CA 10000.0, L-3E3798DF 30.0, L-F165AF61 1000.0, L-47097528 ...).

Cause 8 -- fixture ...-lex, step task#1, affected_count 5, keys=$.Quotas[0]..$.Quotas[12]; all missing (L-824BBA1D 50000.0, L-9030FC28 2000.0, L-36FA8BD2 100.0, L-4F321B43 500.0).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus, or issue the single call directly for any cause, e.g.:
   aws --endpoint-url <emulator> service-quotas list-aws-default-service-quotas --service-code elastic-inference
   (and likewise interconnect, ivschat, kafkaconnect, kendra, kendra-ranking, lakeformation, lex).
3. Observe HTTP 200 with Quotas serialized as an empty list.
4. Expected: the recorded non-empty ServiceQuota row set for that ServiceCode, each row carrying ServiceCode, ServiceName, QuotaArn, QuotaCode, QuotaName, Value, Unit, Adjustable, GlobalQuota and, where AWS emits them, Description, Period and UsageMetric.
5. Re-replay fixtures service-quotas-catalog-list-aws-default-service-quotas-{elastic-inference,interconnect,ivschat,kafkaconnect,kendra,kendra-ranking,lakeformation,lex} step task#1 to confirm the fix; the first, second, third, fourth, sixth, seventh and eighth each represent a multi-fixture cluster whose other ServiceCodes must be seeded too.
