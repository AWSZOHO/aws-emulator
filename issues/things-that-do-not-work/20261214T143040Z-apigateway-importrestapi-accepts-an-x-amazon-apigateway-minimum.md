Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.import-minimum-compression-size-past-ten-mib-rejected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.import-minimum-compression-size-past-ten-mib-rejected|run#10|AssertionError|assert leaked is None, f"the over-limit import was accepted: threshold {leaked!r}, warnings {message!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 568d8b0ef672b3ee7f9e113d68e1740e76c4db72

# apigateway ImportRestApi accepts an x-amazon-apigateway-minimum-compression-size past 10485760: the API is created with the threshold unset and a warning, instead of BadRequestException

> _Note: this issue was identified against the code base at commit `568d8b0ef672b3ee7f9e113d68e1740e76c4db72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportRestApi

## Description
Cause 1 of 1: ImportRestApi does not validate the value of the OpenAPI extension `x-amazon-apigateway-minimum-compression-size`. An import document whose extension value is above the inclusive maximum is accepted: a REST API is created (HTTP 201) with the compression threshold silently left unset, and the out-of-range value is reported only as a non-fatal warning.

Failing check: apigateway.import-minimum-compression-size-past-ten-mib-rejected

AWS: the compression threshold is a bounded value. Smithy (services/service-com-amazonaws-apigateway-backplanecontrolservice): RestApi.minimumCompressionSize targets NullableInteger and is documented as "A nullable integer that is used to enable compression (with non-negative between 0 and 10485760 (10M) bytes, inclusive) or disable compression (with a null value) on an API"; ImportRestApi models BadRequestException (HTTP 400). A document carrying the boundary value 10485760 imports and reads back that exact threshold on GetRestApi; a document carrying any value above it (the recording uses the boundary + 1) is REFUSED with HTTP 400, error code `BadRequestException`, message `Invalid minimum compression size, must be between 0 and 10485760`, and no REST API is created — GetRestApis lists nothing carrying the refused document's `info.title`. In that message the fixed text is the whole sentence "Invalid minimum compression size, must be between 0 and 10485760"; the bound 10485760 is the service's documented maximum, not a value taken from the request (the rejected value itself is not echoed).

Emulator: the import succeeds. The response is a created API whose `minimumCompressionSize` is absent (the check reads it back as 'unset'), and whose `warnings` list is ["Unsupported value '10485761' for 'x-amazon-apigateway-minimum-compression-size'. Ignoring."] — an emulator-authored warning string with no counterpart in AWS, where the same document is a hard refusal. No BadRequestException is raised at all, so the assertion that nothing was created never gets as far as checking the error code.

Why: a client that imports a definition with a mis-stated compression threshold is told the import worked. Against AWS the deploy pipeline stops at a 400 and the operator corrects the document; against the emulator an API is created with compression silently disabled, so payloads that production would gzip are served uncompressed, and the API id/title leak into the account as a resource the client believes was never created. Any test that asserts the refusal (negative-class CI gates on `failOnWarnings`-style import hygiene) passes vacuously, and cleanup that keys off "no API was created" leaks the imported API.

Fix: the ImportRestApi handler's OpenAPI-extension ingestion in the apigateway service crate — the step that reads `x-amazon-apigateway-minimum-compression-size` must range-check the parsed value (0..=10485760 inclusive) and, when it is outside that range, abort the whole import with BadRequestException/HTTP 400 carrying AWS's message, committing no REST API, instead of downgrading it to a warning and dropping the member. The boundary value 10485760 must keep importing and must read back from GetRestApi.

Traces: apigateway.import-minimum-compression-size-past-ten-mib-rejected.

Related but distinct from the already-open 20261209T133528Z-apigateway-control-plane-10-causes-clientcertificateid-refuses-every.md (control-plane refusal fidelity) and 20261204T001618Z-apigateway-create-import-2xx-bodies-mint-a-new.md (identifier minting in create/import 2xx bodies); neither covers the minimum-compression-size extension bound, and the replay report does not mark this check as owned by either.

## Evidence
Check apigateway.import-minimum-compression-size-past-ten-mib-rejected, verdict [mismatch].

Expected (AWS): ImportRestApi of a Swagger 2.0 document carrying `"x-amazon-apigateway-minimum-compression-size": 10485761` is refused with HTTP 400, Error.Code = `BadRequestException`, Error.Message = `Invalid minimum compression size, must be between 0 and 10485760`, and GetRestApis shows no API named with that document's title. The same document at exactly 10485760 imports, and GetRestApi returns minimumCompressionSize = 10485760.

Actual (emulator): the over-limit import returned success. Replay assertion:
  assert leaked is None, f"the over-limit import was accepted: threshold {leaked!r}, warnings {message!r}"
  AssertionError: the over-limit import was accepted: threshold 'unset', warnings ["Unsupported value '10485761' for 'x-amazon-apigateway-minimum-compression-size'. Ignoring."]

So: no error code, no 400; a REST API was created; `minimumCompressionSize` was omitted from the response; and an emulator-authored warning ("Unsupported value '<value>' for 'x-amazon-apigateway-minimum-compression-size'. Ignoring.") stands in place of the refusal. The boundary case (10485760) passed, so only the upper-bound rejection is missing.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Build a Swagger 2.0 document with a unique info.title, one mock-integration GET /ping, and the top-level extension "x-amazon-apigateway-minimum-compression-size": 10485760.
3. apigateway ImportRestApi with that body and parameters={"endpointConfigurationTypes": "REGIONAL"} -> succeeds; GetRestApi on the new id returns minimumCompressionSize = 10485760 (this part already matches AWS).
4. Build the same document with a different unique info.title and the extension value 10485761 (one byte past the documented maximum).
5. ImportRestApi with that body. Expected: ClientError with HTTP 400, code BadRequestException, message "Invalid minimum compression size, must be between 0 and 10485760". Observed: HTTP 201 with a new API id, no minimumCompressionSize member, and warnings ["Unsupported value '10485761' for 'x-amazon-apigateway-minimum-compression-size'. Ignoring."].
6. GetRestApis (paged) and filter by the second document's title. Expected: no items. Observed: the accepted API is listed.
