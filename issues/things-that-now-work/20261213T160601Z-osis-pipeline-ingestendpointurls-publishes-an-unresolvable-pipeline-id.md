Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: osis.ingest-endpoint-unsigned-post-rejected osis.native-protocol-http-ingest-round-trip
Issue-Shape-Id: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Key: osis.ingest-endpoint-unsigned-post-rejected|run#12|PublishedUrlRejected|url = ctx.endpoint_url(urls[0]) + _SOURCE_PATH
Issue-Key: osis.native-protocol-http-ingest-round-trip|run#12|PublishedUrlRejected|ingest_url = f"{ctx.endpoint_url(ingest_urls[0])}/ingest"
Issue-Finder-Service: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Trace-Services: com.amazonaws.osis#AmazonOpenSearchIngestionService
Issue-Commit: eefd083d6af0c3e220ac1f7933b5dac2f5582de1

# osis: Pipeline$IngestEndpointUrls publishes an unresolvable <pipeline>-<id>.<region>.osis.localhost host, so no client can reach the pipeline's HTTP ingest endpoint

> _Note: this issue was identified against the code base at commit `eefd083d6af0c3e220ac1f7933b5dac2f5582de1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipeline

## Description
Cause 1 of 1: the ingestion endpoint an OpenSearch Ingestion pipeline publishes names a host that nothing can resolve or dial, so the pipeline's whole data plane is unreachable to any client that reads the modelled member and sends records to it.

AWS: Smithy: CreatePipeline/GetPipeline output `Pipeline$IngestEndpointUrls` (target `IngestEndpointUrlsList`, member `String`) is documented as "The ingestion endpoints for the pipeline, which you can send data to." The member is not a label — it is an ingestion endpoint a client composes its request target from (it appends the Data Prepper `http` source's own path, writes the value as the request `Host`, pins the endpoint's certificate to that name, and resolves it to route there). So on AWS every entry is an address that resolves and accepts a SigV4-signed POST of the pipeline's records; an unsigned POST to it is refused by the ingest endpoint itself, and a signed one flows through the pipeline to the configured sink. The model states no scheme/host/zone for the entry beyond it being a `String`; recorded behavior only for the concrete form.

Emulator: the create mints the entry as `<pipeline-name>-<arn-digest>.<region>.osis.<zone>` on the port the request reached the emulator on, with `<zone>` taken from `announced_zone_of_authority` — in practice the single-label loopback zone, producing values of the form `<pipeline>-<10 hex>.<region>.osis.localhost:<port>`. That name is not one of the emulator's own hosts and resolves nowhere: only the bare label `localhost` is resolvable, not a multi-label name ending in `.localhost`. Replay rejects it as soon as a check tries to use the published member as a request target:

  `simparity.published.PublishedUrlRejected: endpoint_url was given https://<pipeline>-<id>.us-west-2.osis.localhost:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`

In that message the fixed text is the rejection wording; the variable parts are the pipeline name, the generated id label, the Region and the port, which differ per run and are not part of the requirement. The emulator does serve a reachable PATH-style addressing for the same plane (`https://<emulator endpoint>/_aws/osis/<pipeline-name>`, `published_endpoint` / `addressed_pipeline`), but publishes it in no modelled member, so a client is only ever handed the unreachable host-style name.

Why: a client that does exactly what the API documents — read `IngestEndpointUrls`, append its source path, POST its records — gets a DNS resolution failure instead of an ingest endpoint. Both halves of the pipeline data-plane contract are lost: the authentication behaviour (an unsigned POST must be refused by the endpoint) can never be observed, and an ACTIVE pipeline can never actually receive data and deliver it to its S3 sink. Any workload, SDK sample or CloudFormation consumer that wires a producer to a pipeline from this output silently has no data path at all, while the control plane reports the pipeline ACTIVE.

Fix: the ingestion-endpoint resolution in the osis state layer that mints the published member, and the pipeline's ingest-plane listener that must answer at whatever it publishes. The published entry has to be an address the emulator is actually reached on (the emulator's own host/port, or a per-resource listener host the emulator itself announces and resolves), so that the value handed to a client is dialable as it stands; the stored record and every later reporter (`GetPipeline`, `ListPipelines`) must then answer the same address, and the plane must resolve a request addressed to it back to that pipeline.

Traces: osis.ingest-endpoint-unsigned-post-rejected and osis.native-protocol-http-ingest-round-trip both fail at the first use of the published endpoint, before any ingest assertion is reached.

## Evidence
Expected (AWS): `Pipeline$IngestEndpointUrls` carries an ingestion endpoint that resolves and is dialable; a SigV4-signed JSON POST to `https://<entry><source path>` is accepted and flows to the pipeline's sink, and an unsigned POST to the same target is refused by the endpoint.

Actual (emulator): the member carries `<pipeline-name>-<arn-digest>.<region>.osis.localhost:<port>` — e.g. `sim2real-osis-ebeaef7de13c-3f4700717f.us-west-2.osis.localhost:39757` and `sim2real-ing-682b5f5e094a-ade7821498.us-west-2.osis.localhost:44403` in this run. Using it as a request target fails in the harness before any HTTP request is made:

  File "context.py", line 708, in endpoint_route
    return self._published_target(url, "endpoint_url"), {}
  File "context.py", line 724, in _published_target
    raise PublishedUrlRejected(...)
  simparity.published.PublishedUrlRejected: endpoint_url was given https://sim2real-osis-ebeaef7de13c-3f4700717f.us-west-2.osis.localhost:39757 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:39757/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

Source: the host form is minted by `ingest_endpoint_host` / `ingest_endpoint` in services/service-com-amazonaws-osis-amazonopensearchingestionservice/src/state/ingest_endpoint.rs (lines 92-113 and 185-196) and stored by the create handler in services/service-com-amazonaws-osis-amazonopensearchingestionservice/src/ops/create_pipeline.rs (lines 337-345). The reachable path-style addressing exists at ingest_endpoint.rs lines 144-149 but is published in no modelled member.

## Steps to Reproduce
1. CreatePipeline with a valid Data Prepper configuration whose source is `http` and whose sink is an S3 bucket the pipeline role can write (MinUnits=1, MaxUnits=1).
2. Poll GetPipeline until Status is ACTIVE and read `Pipeline.IngestEndpointUrls[0]`.
3. Observe the entry is `<pipeline-name>-<10 hex>.<region>.osis.localhost:<port>` — a multi-label `.localhost` name that is not an address the emulator is reached on and does not resolve.
4. POST a JSON document to `https://<that entry>/<source path>` (signed with SigV4, and again unsigned). The target cannot be resolved/dialed at all, so neither the accepted-and-delivered path nor the unsigned-rejection path can be exercised.
5. Replay osis.ingest-endpoint-unsigned-post-rejected and osis.native-protocol-http-ingest-round-trip; both abort on the published endpoint with PublishedUrlRejected.
