Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.registry-blob-upload-of-a-20-mib-chunk-lands-a-blob-of-that-length
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.registry-blob-upload-of-a-20-mib-chunk-lands-a-blob-of-that-length|run#24|AssertionError|assert got == want, (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 411cf403bd2c74fc6cc4d949ea971e4ddba20510

# ecr: a 20 MiB chunked PATCH to a registry blob upload session is refused with a bare HTTP 413, so no full-size blob can be pushed through the registry data plane

> _Note: this issue was identified against the code base at commit `411cf403bd2c74fc6cc4d949ea971e4ddba20510`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PatchBlobUpload

## Description
Cause 1 of 1: the Docker Registry v2 / OCI distribution data plane refuses a chunked blob PATCH whose body is 20 MiB with an un-modeled, empty-bodied HTTP 413 instead of accepting the chunk.
Failing check: ecr.registry-blob-upload-of-a-20-mib-chunk-lands-a-blob-of-that-length.

AWS: recorded behavior only — the registry data plane is not part of the ECR Smithy model (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921 models only the JSON control/data API), it is the OCI distribution / Docker Registry v2 protocol ECR serves at the proxyEndpoint GetAuthorizationToken publishes (https://docs.aws.amazon.com/AmazonECR/latest/userguide/registry_auth.html). The recording shows: POST /v2/<repo>/blobs/uploads/ answers 202 with a Location naming the open session /v2/<repo>/blobs/uploads/<lowercase-uuid> and an OCI-Chunk-Min-Length no greater than the chunk being sent; a subsequent PATCH of that session carrying Content-Range 0-20971519 and 20971520 bytes of body answers HTTP 201 with Range: 0-20971519 (the inclusive byte range now held by the session), Docker-Upload-UUID equal to the session's uuid, and a Location naming that same session path; PUT <session>?digest=sha256:<hex> then answers 201 with Docker-Content-Digest echoing that digest, HEAD /v2/<repo>/blobs/<digest> answers 200 with Content-Length 20971520, and BatchCheckLayerAvailability reports that digest AVAILABLE with layerSize 20971520. The 20 MiB chunk size is not an edge case: it is exactly the maximum ECR's own UploadLayerPart.layerPartBlob accepts (@length max 20971520), so it is a size the registry must ingest. The fixed text of the diverging artifact is the status and headers themselves (201 / Range / Docker-Upload-UUID / Location); the variable parts — repository name, session uuid, byte range end, and sha256 digest — all come from the request and the emulator's own state.

Emulator: the PATCH is answered with HTTP 413 and an EMPTY body: no Range header, no Docker-Upload-UUID, no Location, no error document at all. Replay assertion: `PATCH of 20971520 bytes answered (status, Range, Docker-Upload-UUID) (413, None, None), expected (201, '0-20971519', '<session-uuid>'): b''`. The session opened fine (202 with a well-formed Location and OCI-Chunk-Min-Length at or below 20 MiB), so the emulator advertises a minimum chunk length it then refuses to accept, and the refusal tracks request-body size rather than the request's contents — it is produced before the registry handler's own logic, exactly as in the already-filed JSON-API counterpart 20261209T141110Z-ecr-uploadlayerpart-refuses-a-layerpartblob-at-the-modeled.md (that issue covers UploadLayerPart on the JSON API and does NOT carry this registry-protocol check's replay key, so it does not cover this path).

Why: a client using the registry protocol — i.e. every `docker push`, `nerdctl push`, `buildah push`, containerd or BuildKit push, which chunk at or near the registry's advertised minimum/maximum chunk length — cannot upload any layer of real size. The push dies on the first chunk, and because the 413 carries no registry error document (the protocol requires a JSON `{"errors":[{"code":...}]}` body for a refusal such as BLOB_UPLOAD_INVALID or SIZE_INVALID), clients cannot classify the failure, fall back to monolithic upload, or retry with a smaller chunk; they surface an opaque transport error. Everything downstream of a pushed blob (PUT ?digest= finalisation, HEAD of the blob, BatchCheckLayerAvailability, manifest PUT referencing the layer) is unreachable.

Fix: the shared HTTP request-body ingest limit sitting in front of the handlers (the component that answers 413 with an empty body) must admit a registry blob chunk of at least 20971520 bytes; the registry blob-upload PATCH handler in the ecr crate must then append the chunk to the session's state and answer 201 with Range, Docker-Upload-UUID and Location as above, and any size refusal it does make must be a registry-protocol error document, never a bare 413. It must also not advertise an OCI-Chunk-Min-Length it cannot ingest.

Traces: ecr.registry-blob-upload-of-a-20-mib-chunk-lands-a-blob-of-that-length.

## Evidence
Expected (AWS): PATCH <session> with Content-Type: application/octet-stream, Content-Range: 0-20971519 and 20971520 bytes of body -> HTTP 201, Range: 0-20971519, Docker-Upload-UUID: <the uuid in the session Location>, Location: the same /v2/<repo>/blobs/uploads/<uuid> path; then PUT <session>?digest=sha256:<hex of those bytes> -> 201 with Docker-Content-Digest: <that digest>; HEAD /v2/<repo>/blobs/<digest> -> 200 with Content-Length: 20971520; BatchCheckLayerAvailability -> [(<digest>, AVAILABLE, 20971520)].

Actual (emulator): HTTP 413 with an empty body and none of Range / Docker-Upload-UUID / Location. Replay output: `AssertionError: PATCH of 20971520 bytes answered (status, Range, Docker-Upload-UUID) (413, None, None), expected (201, '0-20971519', '5d1b69fc-d126-0a26-b3c7-1818548ea399'): b''` (the uuid shown is that run's session id — a value from state, not part of the requirement). The preceding POST /v2/<repo>/blobs/uploads/ answered 202 with a valid Location and an OCI-Chunk-Min-Length <= 20971520, so the session was opened and only the chunk ingest was refused.

## Steps to Reproduce
1. ecr.create_repository(repositoryName=<unique>).
2. auth = ecr.get_authorization_token(); registry = auth['authorizationData'][0]['proxyEndpoint']; token = ...['authorizationToken'].
3. chunk = 20 * 1024 * 1024 deterministic random bytes; digest = 'sha256:' + sha256(chunk).hexdigest().
4. POST {registry}/v2/<repo>/blobs/uploads/ with Authorization: Basic <token> -> 202; read Location and OCI-Chunk-Min-Length.
5. PATCH the session URL with Authorization: Basic <token>, Content-Type: application/octet-stream, Content-Range: 0-20971519 and the 20971520-byte body.
   -> emulator answers HTTP 413 with an empty body; AWS answers 201 with Range: 0-20971519 and Docker-Upload-UUID: <session uuid>.
6. (unreachable) PUT {session}?digest=<digest> -> expect 201 with Docker-Content-Digest; HEAD {registry}/v2/<repo>/blobs/<digest> -> expect 200 with Content-Length 20971520; ecr.batch_check_layer_availability(repositoryName=<repo>, layerDigests=[digest]) -> expect AVAILABLE with layerSize 20971520.
Re-replay: ecr.registry-blob-upload-of-a-20-mib-chunk-lands-a-blob-of-that-length.
