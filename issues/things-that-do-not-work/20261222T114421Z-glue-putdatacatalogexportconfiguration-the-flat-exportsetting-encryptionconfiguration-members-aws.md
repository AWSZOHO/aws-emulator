Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.put-data-catalog-export-configuration-conflict-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.put-data-catalog-export-configuration-conflict-rejected|run#8|ParamValidationError|glue.put_data_catalog_export_configuration(
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 6a3e49800c6ad5fc1bdc5a6bf0d8c0426dc7a4a3

# glue PutDataCatalogExportConfiguration: the flat ExportSetting / EncryptionConfiguration members AWS accepts are absent from the published input shape, so the operation cannot be driven and its ConflictException refusal is unreachable

> _Note: this issue was identified against the code base at commit `6a3e49800c6ad5fc1bdc5a6bf0d8c0426dc7a4a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutDataCatalogExportConfiguration

## Description
Cause 1 of 1: `PutDataCatalogExportConfigurationInput` as the emulator publishes it does not declare the flat `ExportSetting` and `EncryptionConfiguration` members that real Glue accepts, so a client generated from the emulator's own service model refuses the request at parameter validation and the call never reaches the service at all. Every behavior that write owns — the enable/disable setting, the table-bucket encryption conflict refusal, and the read-back through GetDataCatalogExportConfiguration — is therefore unreachable.

AWS: recorded behavior only for the flat spelling. The recording drives `PutDataCatalogExportConfiguration(ExportSetting="ENABLED", EncryptionConfiguration={"SseAlgorithm": "AES256"})` and AWS accepts it; a following call that names the SAME `ExportSetting="ENABLED"` with an incompatible `EncryptionConfiguration={"SseAlgorithm":"aws:kms","KmsKeyArn":<key arn>}` is refused with the operation's modeled `ConflictException` (HTTP 400), whose message is the JSON error body `{"Message":"The existing table bucket <bucket> uses a different encryption configuration than the request."}` — the fixed text is `{"Message":"The existing table bucket ` … ` uses a different encryption configuration than the request."}` and the only variable part is the export table bucket's name, taken from service state (the account-singleton catalog export bucket). The rejected switch must leave the stored encryption at its prior `SseAlgorithm`, and `PutDataCatalogExportConfiguration(ExportSetting="DISABLED")` followed by a re-enable with the unchanged encryption must succeed and read back `ExportSetting == "ENABLED"`. Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): PutDataCatalogExportConfiguration input members are only ClientToken, S3TablesConfiguration, Assets, Lineage, DataQuality; the setting is reachable only as AssetsExport$S3TablesExport (and the Lineage/DataQuality siblings) and the encryption only as S3TablesConfiguration$EncryptionConfiguration; errors include ConflictException (client, HTTP 400). Output is likewise only S3TablesConfiguration/Assets/Lineage/DataQuality, with no ExportSetting/EncryptionConfiguration.

Emulator: the request is rejected before it is sent. botocore raises `ParamValidationError: Parameter validation failed: Unknown parameter in input: "ExportSetting", must be one of: ClientToken, S3TablesConfiguration, Assets, Lineage, DataQuality` and the same for `"EncryptionConfiguration"` — the member list is exactly the on-disk model's input members, so the client model the emulator publishes is what rejects it. The emulator's own handler already implements the flat spelling server-side: its module doc states "The service binds the same directive under TWO member names, and this write reads both … the flat `ExportSetting` and `EncryptionConfiguration` it sends, and the nested `Assets$S3TablesExport` and `S3TablesConfiguration$EncryptionConfiguration` the on-disk model declares", and `handle` reads `input.export_setting` and `crate::state::requested_export_encryption(&input)`. That overlay exists only on the Rust input type, not on the input shape/schema any generated client sees, so the whole flat path is dead code reachable by no client and the ConflictException branch is never exercised.

Why: a client that drives catalog export the way AWS accepts — the flat `ExportSetting` / `EncryptionConfiguration` directive — cannot call the operation at all against the emulator. It does not get a service refusal it can classify (no HTTP status, no error code); it gets a client-side ParamValidationError from the emulator's published model, so the SDK never issues the request. Enabling, disabling and the encryption-conflict refusal are all untestable, and code that handles `ConflictException` for an incompatible encryption switch is never reached.

Fix: the operation's input model/schema surface — `PutDataCatalogExportConfigurationInput` must admit the `ExportSetting` and `EncryptionConfiguration` members the handler already reads, through the same overlay mechanism that added them to `crate::ops::types::PutDataCatalogExportConfigurationInput`, so they are declared on the shape the service publishes and the generated client will serialize them. Once admitted, the handler's existing table-bucket-encryption comparison must produce the ConflictException whose message is the JSON error body above, and the refused write must leave the stored encryption unchanged.

Traces: glue.put-data-catalog-export-configuration-conflict-rejected (reported [error] in the behavioral suite).

## Evidence
Failing check: glue.put-data-catalog-export-configuration-conflict-rejected — verdict [error].

Expected (recorded AWS behavior):
  1. put_data_catalog_export_configuration(ExportSetting="ENABLED", EncryptionConfiguration={"SseAlgorithm": "AES256"}) -> 200.
  2. put_data_catalog_export_configuration(ExportSetting="ENABLED", EncryptionConfiguration={"SseAlgorithm": "aws:kms", "KmsKeyArn": <kms key arn>}) -> HTTP 400, Error.Code == "ConflictException", Error.Message == '{"Message":"The existing table bucket <export table bucket name> uses a different encryption configuration than the request."}' (fixed text as quoted; the bucket name is the only value taken from state).
  3. get_data_catalog_export_configuration() -> EncryptionConfiguration.SseAlgorithm still "AES256" (the rejected switch had no effect).
  4. put_data_catalog_export_configuration(ExportSetting="DISABLED") then ExportSetting="ENABLED" with SseAlgorithm "AES256" -> 200, and get_data_catalog_export_configuration()["ExportSetting"] == "ENABLED".

Actual (emulator):
  botocore.exceptions.ParamValidationError: Parameter validation failed:
  Unknown parameter in input: "ExportSetting", must be one of: ClientToken, S3TablesConfiguration, Assets, Lineage, DataQuality
  Unknown parameter in input: "EncryptionConfiguration", must be one of: ClientToken, S3TablesConfiguration, Assets, Lineage, DataQuality
  (raised in botocore validate.py serialize_to_request, i.e. before any request is sent — step 1 never leaves the client.)

Corroborating checkout evidence:
  - services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json: PutDataCatalogExportConfigurationInput members = {ClientToken, S3TablesConfiguration, Assets, Lineage, DataQuality}; no ExportSetting, no EncryptionConfiguration.
  - services/service-com-amazonaws-glue-awsglue/src/ops/put_data_catalog_export_configuration.rs lines 11-14 (module doc: "the flat `ExportSetting` and `EncryptionConfiguration` it sends"), line 159-176 (`names_an_export_setting` reads `input.export_setting`), line 242 (`crate::state::requested_export_encryption(&input)`), lines 297-320 (the ConflictException branch keyed on the requested encryption) — the server-side path for the flat members exists but no client can populate them.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a botocore/boto3 Glue client (built from the emulator's published Glue model) at it.
2. Call glue.put_data_catalog_export_configuration(ExportSetting="ENABLED", EncryptionConfiguration={"SseAlgorithm": "AES256"}).
   -> Observe botocore.exceptions.ParamValidationError naming ExportSetting and EncryptionConfiguration as unknown input parameters; no HTTP request is issued.
3. Expected instead: the call is accepted (200); then call it again with ExportSetting="ENABLED" and EncryptionConfiguration={"SseAlgorithm": "aws:kms", "KmsKeyArn": <arn of a KMS key created with kms.create_key>} and observe HTTP 400 ConflictException with the message '{"Message":"The existing table bucket <export table bucket name> uses a different encryption configuration than the request."}'; then glue.get_data_catalog_export_configuration() still reports SseAlgorithm "AES256"; then DISABLED followed by ENABLED with SseAlgorithm "AES256" succeeds and reads back ExportSetting "ENABLED".
4. Replay check glue.put-data-catalog-export-configuration-conflict-rejected to confirm.
