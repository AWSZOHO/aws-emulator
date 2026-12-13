Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.delete-attachment-removes-only-named-form-from-asset glue.put-attachment-overwrites-named-form-on-own-asset glue.put-attachment-unknown-form-type-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.delete-attachment-removes-only-named-form-from-asset|run#8|ParamValidationError|glue.put_asset(
Issue-Key: glue.put-attachment-overwrites-named-form-on-own-asset|run#9|ParamValidationError|glue.put_asset(
Issue-Key: glue.put-attachment-unknown-form-type-rejected|run#9|ParamValidationError|glue.put_asset(
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 1acca4acf534a7f8cebd35eac43e9b00ab09baee

# REOPENS: PutAsset still rejects the modelled request members AssetTypeIdentifier / AssetFormInput.FormTypeIdentifier before the request is sent, so the whole attachment surface stays unreachable

> _Note: this issue was identified against the code base at commit `1acca4acf534a7f8cebd35eac43e9b00ab09baee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutAsset

## Description
REOPENS 20261210T135744Z-glue-metadata-form-asset-surface-putasset-s-modelled.md: its fix left the call refused. That issue is marked fixed, but the same three Glue attachment checks fail again with the byte-identical refusal of the same PutAsset call, so no asset can be created and nothing downstream of an asset is exercised.

Cause 1 of 1: the Glue API surface this project publishes for clients still names PutAsset's asset-type member by its TARGET SHAPE name and marks it required, and names the form-input member by its target shape name, so a call written with the member names the service's own model defines is refused before it reaches the emulator. Failing checks: glue.delete-attachment-removes-only-named-form-from-asset, glue.put-attachment-overwrites-named-form-on-own-asset, glue.put-attachment-unknown-form-type-rejected.

AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json) models com.amazonaws.glue#PutAssetRequest with members AssetTypeIdentifier (target AssetTypeId, @length 1..256, doc "The identifier of the asset type for the asset. This field is required.", NOT marked @required in the model), Identifier (@required, AssetId, @length 1..1087, pattern ^[a-zA-Z0-9\-\:\/\.\_\*]+$), Name (@required), Description, Forms (@required, map AssetFormInputMap) and ClientToken (@idempotencyToken); the map value shape AssetFormInput has members FormTypeIdentifier (target FormTypeId) and Content. PutAttachment takes AssetIdentifier, AttachmentName, Content, FormTypeIdentifier, ClientToken and answers AssetId/AttachmentName/FormTypeId; DeleteAttachment takes AssetIdentifier + AttachmentName and answers AssetId/AttachmentName; GetAsset answers Forms and Attachments (both AssetFormMap). A client that spells these members as the model defines them is therefore a conforming client and the call must be accepted (HTTP 200 for the put). Recorded behavior only, for the two refusals the blocked checks assert once a put can be issued: a second DeleteAttachment of an already-removed attachment name is refused EntityNotFoundException whose message is the fixed text "{}" (an empty JSON object, no variable part); PutAttachment naming a form type this account has not registered is refused InvalidInputException with "Unknown form type: Type Form#glue_<account>#<formName> is not registered" — fixed text "Unknown form type: Type Form#glue_", then "#", then " is not registered", with the caller's account id and the request's FormTypeIdentifier as the only variable parts.

Emulator: all three checks die client-side, with no HTTP request reaching the emulator, in input validation against the Glue model this project publishes for clients: "botocore.exceptions.ParamValidationError: Parameter validation failed: Missing required parameter in input: \"AssetTypeId\"; Unknown parameter in input: \"AssetTypeIdentifier\", must be one of: AssetTypeId, Identifier, Name, Description, Forms, ClientToken; Unknown parameter in Forms.<formKey>: \"FormTypeIdentifier\", must be one of: FormTypeId, Content". The published member set is exactly the Smithy member set except that the optional member AssetTypeIdentifier is published as a REQUIRED member named AssetTypeId, and AssetFormInput.FormTypeIdentifier is published as FormTypeId — two members exposed under their target-shape name instead of their member name. The fix recorded for the earlier issue landed only in the handler: services/service-com-amazonaws-glue-awsglue/src/ops/put_asset.rs (module doc lines 18-23 and the read at lines 213-226) now reads the asset type and each form's form type "under EITHER of the two member names this request is published under" via crate::state::requested_asset_type_identifier / requested_form_type_identifier. That change is unreachable for the modelled spelling: validation rejects the request before it is serialized, so the handler never sees it and the refusal is unchanged.

Why: a client written against the Glue API as the service models it — any SDK or the CLI, which name these members AssetTypeIdentifier and Forms.<name>.FormTypeIdentifier — cannot create an asset at all; the call is refused inside the client and an older/renamed member is demanded instead. Everything that hangs off an asset (PutAttachment, DeleteAttachment, GetAsset's Forms/Attachments projection, glossary-term association) is consequently unreachable and unverifiable.

Fix: the Glue client-facing API surface for PutAsset — the published request-shape definition and the client model generated from this service's Smithy model — must name PutAssetRequest.AssetTypeIdentifier and AssetFormInput.FormTypeIdentifier as the model names them and must not mark AssetTypeIdentifier required; accepting both spellings in the operation handler does not fix it, because the rejection happens before the request is sent. The handler's existing dual-name read may stay, but the published member names are what must change. Related, still open: 20261209T190429Z-glue-catalog-asset-operations-refuse-an-amazon-referencelink.md records that PutAsset also answers 400 for the built-in amazon::ReferenceLink asset type these checks use; it does not cover the request-member divergence reported here, and all three checks are blocked before any handler runs.

Traces: glue.delete-attachment-removes-only-named-form-from-asset, glue.put-attachment-overwrites-named-form-on-own-asset, glue.put-attachment-unknown-form-type-rejected (each calls PutAsset first and never gets past it).

## Evidence
All three failing checks report the identical client-side validation report, with no request reaching the emulator:

  botocore.exceptions.ParamValidationError: Parameter validation failed:
  Missing required parameter in input: "AssetTypeId"
  Unknown parameter in input: "AssetTypeIdentifier", must be one of: AssetTypeId, Identifier, Name, Description, Forms, ClientToken
  Unknown parameter in Forms.amazon::ReferenceLink: "FormTypeIdentifier", must be one of: FormTypeId, Content

Expected (Smithy PutAssetRequest): members AssetTypeIdentifier (optional, target AssetTypeId), Identifier (required), Name (required), Description, Forms (required, AssetFormInputMap), ClientToken; AssetFormInput members FormTypeIdentifier, Content — a put spelling them this way is accepted (200) and reports Id/Name/AssetTypeId/CreatedAt/Forms.
Actual (published client surface): members AssetTypeId (required), Identifier, Name, Description, Forms, ClientToken; form-input members FormTypeId, Content — the conforming spelling is refused in the client.

Still unverified downstream requirements the same three checks carry: PutAttachment -> 200 with AssetId/AttachmentName/FormTypeId and GetAsset showing the attachment's Content under its name; a second put under the same AttachmentName replacing (not adding) that form and leaving the asset's own form untouched; DeleteAttachment -> 200 echoing AssetId/AttachmentName with the other attachment left in place, a repeat delete refused EntityNotFoundException with message "{}", and the freed name reusable by a new put; PutAttachment with an unregistered form type refused InvalidInputException "Unknown form type: Type Form#glue_<account>#<formName> is not registered" while attaching nothing.

Prior issue claiming this fixed: 20261210T135744Z-glue-metadata-form-asset-surface-putasset-s-modelled.md (status fixed). Fix as landed: services/service-com-amazonaws-glue-awsglue/src/ops/put_asset.rs lines 18-23 (module doc) and 213-226 (the dual-name read), which the client-side refusal prevents from ever running.

## Steps to Reproduce
1. Build and boot the emulator and run the behavioral suite (simparity-behavioral-aws-v1).
2. Replay the glue checks glue.delete-attachment-removes-only-named-form-from-asset, glue.put-attachment-overwrites-named-form-on-own-asset and glue.put-attachment-unknown-form-type-rejected.
3. Each check calls PutFormType, then glue.put_asset(AssetTypeIdentifier="amazon::ReferenceLink", Identifier=<id>, Name=<id>, Forms={"amazon::ReferenceLink": {"FormTypeIdentifier": "amazon::ReferenceLink", "Content": "{\"uri\": ...}"}}, ClientToken=<uuid>) — the member names PutAssetRequest / AssetFormInput define in the Glue Smithy model.
4. The call fails with botocore ParamValidationError naming AssetTypeIdentifier and Forms.<key>.FormTypeIdentifier as unknown parameters and AssetTypeId as a missing required parameter; no HTTP request is sent, so the PutAttachment / DeleteAttachment / GetAsset attachment behavior listed in Evidence is never exercised.
