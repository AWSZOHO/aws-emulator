Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__opensearch.opensearch-destination-update-buffer-size-bounds
Issue-Key: firehose__opensearch.opensearch-destination-update-buffer-size-bounds|_domain_ready#19|AssertionError|raise AssertionError(f"domain still processing with {(ctx.time_left() or 900.0):.0f}s left: {status!r}")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: d1413f9d0686d70d0c4ae7461f0f7219bb4a1568

# firehose__opensearch: the OpenSearch domain a Firehose destination needs never finishes processing (DescribeDomain keeps Processing=true and publishes no Endpoint), so the AmazonopensearchserviceDestinationUpdate bufferingHints bounds are never exercised

> _Note: this issue was identified against the code base at commit `d1413f9d0686d70d0c4ae7461f0f7219bb4a1568`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
ONE net-new root cause on service `firehose__opensearch`, grounded in a failing behavioral check the suite report marked neither ALREADY FILED nor OWNED. The check does not fail on a refusal, so no fixed issue is reopened: the flow is cut in the domain-readiness wait, before any Firehose call is made.

Open issues that do NOT cover it (named only so it is not re-filed): 20261215T195838Z-opensearch-3-net-new-causes-a-created-package.md carries the replay keys of three OTHER opensearch checks (package, VPC-access domain, application) and is filed against service `opensearch`; 20261211T174125Z-opensearch-route53-domainstatus-endpoint-is-published-as-a.md is about the FORM of a published Endpoint, whereas here no Endpoint member is published at all and Processing never clears.

=== Cause 1 of 1: a just-created public-access domain is answered Processing=true with no Endpoint for the whole of a client's window ===
Failing check: firehose__opensearch.opensearch-destination-update-buffer-size-bounds.
AWS: Smithy: DescribeDomain answers DomainStatus carrying Created, Processing, Endpoint and ARN; the ARN has the documented form arn:<partition>:es:<region>:<account>:domain/<name>. The destination bounds the check exists to pin are modelled: AmazonopensearchserviceBufferingSizeInMBs has @range(min:1, max:100), and UpdateDestination refuses an out-of-range value with HTTP 400 ValidationException whose message is "1 validation error detected: Value at 'amazonopensearchserviceDestinationUpdate.bufferingHints.sizeInMBs' failed to satisfy constraint: Member must have value less than or equal to 100" (and the symmetric "...greater than or equal to 1") — the fixed text is everything but the member path and the bound, which come from the request and the model.
Emulator: DescribeDomain keeps answering DomainStatus with Processing=true and no Endpoint member for the whole wait — the check stops at `domain still processing with 60s left: {'DomainId': ..., 'Created': True, 'Deleted': False, 'Processing': True, ...}`. Created is already true and the ARN is correct, so only the settle is missing: the move out of processing (and the publication of Endpoint) is owed on a wall-clock span materialised by some later call, not by the reads a client makes.
Why: a client that follows AWS's create-then-wait-then-use sequence for an OpenSearch destination never proceeds — it cannot build the destination, so no Firehose stream with an AmazonopensearchserviceDestination can be created or updated against this emulator, and the modelled 1..100 sizeInMBs bounds and their ValidationException wording are left entirely unverified.
Fix: the opensearch CreateDomain handler's provisioning window and the domain settle pass behind the DescribeDomain projection (the owed Creating->settled move and the gate withholding Endpoint), so one read of a just-created domain resolves the state it already owes.
Traces: firehose__opensearch.opensearch-destination-update-buffer-size-bounds.

## Evidence
Failing check — firehose__opensearch.opensearch-destination-update-buffer-size-bounds (mismatch):
  Expected (AWS, recorded): after CreateDomain(EngineVersion=OpenSearch_2.11, t3.small.search x1, EBS gp3/10), DescribeDomain reports DomainStatus with an Endpoint and Processing no longer true, and its ARN of the form arn:<partition>:es:<region>:<account>:domain/<name>; the check then creates a Firehose stream with an AmazonopensearchserviceDestination and asserts UpdateDestination refuses bufferingHints.sizeInMBs above 100 and below 1 with ValidationException "1 validation error detected: Value at 'amazonopensearchserviceDestinationUpdate.bufferingHints.sizeInMBs' failed to satisfy constraint: Member must have value less than or equal to 100" / "... greater than or equal to 1".
  Actual (emulator): the domain is still processing and publishes no Endpoint when the window ends —
    AssertionError: domain still processing with 60s left: {'DomainId': '<account>/<domain>', 'DomainName': '<domain>', 'ARN': 'arn:aws:es:<region>:<account>:domain/<domain>', 'Created': True, 'Deleted': False, 'Processing': True, 'UpgradeProcessing': False, 'EngineVersion': 'OpenSearch_2.11', ...}
  (DomainId/DomainName/ARN values are this run's generated ones and are not part of the requirement; the requirement is that Processing clears and Endpoint is published. No Firehose call was reached, so nothing about the bufferingHints bounds was compared.)

## Steps to Reproduce
1. git clone the repo and run the behavioral suite (run_behavioral_suite) so the emulator is built and serving.
2. CreateDomain(DomainName=<name>, EngineVersion="OpenSearch_2.11", ClusterConfig={InstanceType: t3.small.search, InstanceCount: 1}, EBSOptions={EBSEnabled: true, VolumeType: gp3, VolumeSize: 10}, AccessPolicies allowing the Firehose delivery role).
3. Poll DescribeDomain(DomainName=<name>) and read DomainStatus. Observe Processing stays true and no Endpoint member is ever present, so the client can never build the OpenSearch destination.
4. Because of 3, the intended legs are never reached: CreateDeliveryStream with an AmazonopensearchserviceDestinationConfiguration, then UpdateDestination with bufferingHints.sizeInMBs = 101 and = 0, which AWS refuses with ValidationException naming the 'amazonopensearchserviceDestinationUpdate.bufferingHints.sizeInMBs' member and the 100 / 1 bounds.
5. Replay: firehose__opensearch.opensearch-destination-update-buffer-size-bounds.
