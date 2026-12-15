Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-provisioned-product-plan-execute
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-provisioned-product-plan-execute
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|DescribeRecord|2xx->2xx|$.RecordDetail.RecordType
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 35cb5231bf37e9c527a3a6abebc1bb7417fcfd2b

# servicecatalog: DescribeRecord reports a plan execution as PROVISION_PRODUCT where AWS records UPDATE_PROVISIONED_PRODUCT

> _Note: this issue was identified against the code base at commit `35cb5231bf37e9c527a3a6abebc1bb7417fcfd2b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRecord

## Description
ONE net-new root cause in the emulated AWS Service Catalog service (sdkId servicecatalog), on the provisioned-product-plan execution surface.

Cause 1 of 1: the record a plan execution creates is stored — and therefore read back by DescribeRecord — with RecordType PROVISION_PRODUCT for a recorded flow in which AWS reports UPDATE_PROVISIONED_PRODUCT, because the emulator decides the type solely from an internal `plan_created` flag on the provisioned product.
AWS: Smithy (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): DescribeRecord takes a required Id (len 1..100, pattern ^[a-zA-Z0-9_\-]*$) and answers 200 with RecordDetail + RecordOutputs; its only modeled error is ResourceNotFoundException (client, HTTP 400). RecordDetail.RecordType ("The record type") takes exactly PROVISION_PRODUCT, UPDATE_PROVISIONED_PRODUCT or TERMINATE_PROVISIONED_PRODUCT — one value per operation the record is the record OF — and CreateProvisionedProductPlan is documented as a plan of resources "to be created (when provisioning a new product) or modified (when updating a provisioned product)". Recorded behavior: in this fixture's plan-execute flow AWS answers DescribeRecord for the execution's record with RecordType 'UPDATE_PROVISIONED_PRODUCT' (HTTP 200; every other field of the record matched).
Emulator: DescribeRecord answers 200 with RecordDetail.RecordType 'PROVISION_PRODUCT' for that same record. ExecuteProvisionedProductPlan chooses the stored type from `provisioned.plan_created` alone — services/.../src/ops/execute_provisioned_product_plan.rs lines 263-267 pick RECORD_TYPE_PROVISION_PRODUCT when that flag is set and RECORD_TYPE_UPDATE_PROVISIONED_PRODUCT otherwise, and line 296 writes it onto the stored Record — so whichever way that single flag is computed, one of the two directions reports the wrong type, and on this recorded flow it reports PROVISION_PRODUCT where AWS reports UPDATE_PROVISIONED_PRODUCT. Hypothesis: `plan_created` is set for any plan whose provisioned product the plan itself registered, including the case AWS classifies as an update, so the condition is not the one AWS discriminates on.
Why: RecordType is how a client classifies what happened to a provisioned product. A caller that executes a plan, takes the RecordId and then reads it back with DescribeRecord (or filters ListRecordHistory by type) is told a provisioning happened where AWS reports a modification: provisioning dashboards, drift reconcilers and audit views that select or branch on the record type mis-attribute the change, and a poll waiting for the AWS type never terminates. The value is a closed enum, so there is no way for a client to defend against it.
Fix: the record type the ExecuteProvisionedProductPlan handler decides and stores (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/ops/execute_provisioned_product_plan.rs) and the record state it writes into — the stored type must match the operation the execution actually carried out as AWS classifies it, and DescribeRecord must report that stored type unchanged. The `provisioned.plan_created` flag is not a sufficient discriminator; replace it with the condition AWS uses (whether the plan modified an already-provisioned product versus provisioned a new one), keeping ONE type per record so the execute response, DescribeRecord and ListRecordHistory never disagree.
Traces: servicecatalog-provisioned-product-plan-execute#task#12 (DescribeRecord).

Related, not covering: the open issue 20261214T113635Z-servicecatalog-a-plan-execution-s-record-is-stored.md is a BEHAVIORAL issue about the opposite direction — a response-only type PROVISION_PRODUCT over a stored UPDATE_PROVISIONED_PRODUCT — and carries no replay key for this wire step (this cluster reports owned_by []). Closing this cause must satisfy BOTH: one stored type per record, chosen by the right condition, so neither direction regresses.

## Evidence
Wire corpus replay of simparity-wire-aws-v1 against the emulator built from this checkout (435 steps, 383 passed, score 88%, emulator_up true). This cluster is net-new: stub_path "", owned_by [].

[mismatch] servicecatalog-provisioned-product-plan-execute#task#12 — DescribeRecord, status 200 expected and 200 received:
  $.RecordDetail.RecordType: value_mismatch (expected 'UPDATE_PROVISIONED_PRODUCT', got 'PROVISION_PRODUCT')
  divergence_key: service=servicecatalog|DescribeRecord|status=200->200|keys=$.RecordDetail.RecordType
  No other member of RecordDetail or RecordOutputs diverged on this step, so the record is correct apart from its type.

Model evidence (smithy_query query=operation): DescribeRecord input Id (required, len 1..100, pattern ^[a-zA-Z0-9_\-]*$), AcceptLanguage, PageToken, PageSize (range 0..20); output RecordDetail + RecordOutputs + NextPageToken; sole error ResourceNotFoundException (client, HTTP 400). RecordDetail.RecordType enumerates PROVISION_PRODUCT, UPDATE_PROVISIONED_PRODUCT, TERMINATE_PROVISIONED_PRODUCT.

Source evidence (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/ops/execute_provisioned_product_plan.rs):
  lines 263-267: let record_type = if provisioned.plan_created { RECORD_TYPE_PROVISION_PRODUCT } else { RECORD_TYPE_UPDATE_PROVISIONED_PRODUCT };
  line 296:      record_type: record_type.to_string(),   // stored on the Record, read back by DescribeRecord
  line 342:      provisioned.plan_created = false;      // cleared only after the first execution

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout (servicecatalog is bootstrapped: service-com-amazonaws-servicecatalog-aws242servicecatalogservice is in get_bootstrap_status().bootstrapped).
2. Stand up the launch surface: upload a CloudFormation template to S3, CreateProduct (CLOUD_FORMATION_TEMPLATE with a provisioning artifact pointing at it), CreatePortfolio, AssociateProductWithPortfolio, AssociatePrincipalWithPortfolio for the calling principal, then poll ListLaunchPaths for the path id.
3. Drive the plan-execute flow the fixture servicecatalog-provisioned-product-plan-execute records: CreateProvisionedProductPlan (PlanType=CLOUDFORMATION, that ProductId/ProvisioningArtifactId/PathId), poll DescribeProvisionedProductPlan until Status=CREATE_SUCCESS, then ExecuteProvisionedProductPlan(PlanId, IdempotencyToken) and note RecordDetail.RecordId.
4. Call DescribeRecord(Id=<that RecordId>) and read RecordDetail.RecordType. AWS reports 'UPDATE_PROVISIONED_PRODUCT' for this flow; the emulator reports 'PROVISION_PRODUCT'.
5. Confirm the two reads agree: ListRecordHistory filtered on the provisioned product must report the same RecordType as DescribeRecord and as the ExecuteProvisionedProductPlan response — one record, one type.
6. Regression guard: the opposite direction must keep working too (see 20261214T113635Z-servicecatalog-a-plan-execution-s-record-is-stored.md), so the type must come from the condition AWS discriminates on and not from a blanket choice in either direction.
7. Re-replay the wire fixture step servicecatalog-provisioned-product-plan-execute#task#12 to confirm the fix; it must pass.
