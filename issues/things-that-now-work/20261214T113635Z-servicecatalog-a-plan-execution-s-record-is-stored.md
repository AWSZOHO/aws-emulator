Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: servicecatalog.execute-plan-again-rejected-after-plan-executed servicecatalog.execute-plan-already-executed-rejected
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog.execute-plan-again-rejected-after-plan-executed|run#47|AssertionError|assert (first["RecordId"], "PROVISION_PRODUCT") in before, (
Issue-Key: servicecatalog.execute-plan-already-executed-rejected|_wait#19|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 812bef31a422ef1ebb176ea2b309069f4502108f

# servicecatalog: a plan execution's record is stored as UPDATE_PROVISIONED_PRODUCT even when the plan provisioned the product, so DescribeRecord/ListRecordHistory contradict the record ExecuteProvisionedProductPlan answered

> _Note: this issue was identified against the code base at commit `812bef31a422ef1ebb176ea2b309069f4502108f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteProvisionedProductPlan

## Description
ONE net-new root cause in the emulated AWS Service Catalog service (sdkId servicecatalog), grounded in two failing behavioral checks of the provisioned-product-plan surface. It must be closed before this issue is submitted.

Cause 1 of 1: ExecuteProvisionedProductPlan answers a RecordDetail whose RecordType is PROVISION_PRODUCT for a plan that provisioned the product itself, but STORES that same record with RecordType UPDATE_PROVISIONED_PRODUCT, so every later read of the record — DescribeRecord and ListRecordHistory — reports a different type than the call that created it.
AWS: Smithy (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/...json): ExecuteProvisionedProductPlan takes PlanId + IdempotencyToken (@idempotencyToken) and returns RecordDetail; errors InvalidParametersException | InvalidStateException | ResourceNotFoundException (HTTP 400). RecordDetail.RecordType is documented with exactly PROVISION_PRODUCT, UPDATE_PROVISIONED_PRODUCT and TERMINATE_PROVISIONED_PRODUCT — i.e. one value per operation the record is the record OF. A record has ONE type: the type AWS answers for a record in the operation's response is the type every read of that record reports. The behavioural recording shows that executing a plan created by CreateProvisionedProductPlan for a provisioned-product NAME the account does not yet hold provisions that product, and the resulting record reads PROVISION_PRODUCT both in the ExecuteProvisionedProductPlan response AND in ListRecordHistory filtered on that provisioned product (SearchFilter Key=provisionedproduct). A plan executed against an ALREADY provisioned product yields UPDATE_PROVISIONED_PRODUCT in both places (that direction is the one the resolved wire issue 20261209T145314Z-servicecatalog-service-catalog-loses-association-and-lifecycle-state-artifact.md, Cause 6, covered; the fix generalised it to every plan execution and so broke the provisioning direction).
Emulator: the handler mints the stored record with record_type = RECORD_TYPE_UPDATE_PROVISIONED_PRODUCT unconditionally and then overwrites only the RESPONSE copy's record_type with PROVISION_PRODUCT when the provisioned product was plan-created (an `answered_record_type` kept apart from the stored type, and replayed for an idempotent repeat). So the response says PROVISION_PRODUCT while ListRecordHistory for the same provisioned product returns that one record as UPDATE_PROVISIONED_PRODUCT: the replay observed the history as [(<rec-id>, 'UPDATE_PROVISIONED_PRODUCT')] for the record the execution had just answered as PROVISION_PRODUCT. Check `execute-plan-again-rejected-after-plan-executed` fails on exactly that (its assertion that (first RecordId, 'PROVISION_PRODUCT') is in the product's record history). Check `execute-plan-already-executed-rejected` polls ListRecordHistory for up to 60 s for a PROVISION_PRODUCT record carrying the execution's RecordId — a record the emulator never stores with that type — and is killed at the 60 s budget without reaching its refusal assertions.
Why: RecordType is how a client classifies what happened to a provisioned product. A client that executes a plan, takes the RecordId from the response and then reconciles it against the product's record history finds no record of the type it was told it got: provisioning dashboards, drift detectors and audit views that select records by type lose the provisioning entirely, and any poll of the history keyed on the answered type never terminates. Two reads of ONE record disagreeing about its type is self-inconsistent whichever type is right.
Fix: the record written by the ExecuteProvisionedProductPlan handler (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/ops/execute_provisioned_product_plan.rs) and the record state it writes into — the record's STORED record_type must be the type of the operation the execution carried out (PROVISION_PRODUCT when the plan provisioned the product, i.e. the plan-created provisioned product; UPDATE_PROVISIONED_PRODUCT when the plan modified an already-provisioned product), and the response must report that same stored type rather than a second, response-only type. The split between the stored type and the answered type is the defect: one record, one type, reported identically by the execute response, DescribeRecord and ListRecordHistory. Preserve the existing UPDATE_PROVISIONED_PRODUCT behaviour for a plan over an already-provisioned product.
Traces: servicecatalog.execute-plan-again-rejected-after-plan-executed, servicecatalog.execute-plan-already-executed-rejected.

## Evidence
Behavioral suite replay against the emulator built from this checkout (26/35 passed; servicecatalog 18/20, 2 failed). Both servicecatalog failures are net-new: neither is marked ALREADY FILED nor OWNED by an open issue.

[mismatch] servicecatalog.execute-plan-again-rejected-after-plan-executed:
  check_servicecatalog_execute_plan_again_rejected_after_plan_executed.py, line 227:
    assert (first["RecordId"], "PROVISION_PRODUCT") in before
  AssertionError: the product's record history [('rec-nhz75i3mbltez', 'UPDATE_PROVISIONED_PRODUCT')] lacks the execution's own record
  The same check had already passed, two assertions earlier, on
    (first["RecordType"], first["ProvisionedProductId"]) == ("PROVISION_PRODUCT", pp_id)
  so the SAME record is answered PROVISION_PRODUCT by ExecuteProvisionedProductPlan and listed UPDATE_PROVISIONED_PRODUCT by ListRecordHistory. (The id 'rec-nhz75i3mbltez' is one run's value; the requirement is that the type of the record the execution answered equals the type the history reports for it.)

[mismatch] servicecatalog.execute-plan-already-executed-rejected:
  Error: Check timed out after 60.0s. The check's only unbounded-by-state wait is
    before = _wait(lambda: _provision_records(sc, pp), lambda ids: first["RecordId"] in ids, 60, "the execution's record in the history")
  where _provision_records keeps only ListRecordHistory rows with RecordType == "PROVISION_PRODUCT" — the type the emulator never stores for this record, so that wait cannot be satisfied and the check never reaches its ExecuteProvisionedProductPlan refusal assertions.

Source evidence (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/ops/execute_provisioned_product_plan.rs):
  line 266:  let record_type = crate::state::RECORD_TYPE_UPDATE_PROVISIONED_PRODUCT;
  lines 274-278: let answered_record_type = if provisioned.plan_created { RECORD_TYPE_PROVISION_PRODUCT } else { record_type };
  line 307:  record_type: record_type.to_string(),            // STORED type
  line 342:  record_detail.record_type = Some(answered_record_type.to_string());  // RESPONSE type
  lines 184-185: an idempotent repeat re-applies answered_record_type over the stored record's detail.

Model evidence (smithy_query query=doc shape=RecordDetail member=RecordType): "The record type." with the values PROVISION_PRODUCT, UPDATE_PROVISIONED_PRODUCT, TERMINATE_PROVISIONED_PRODUCT.

Related, not covering: the resolved wire issue 20261209T145314Z-servicecatalog-service-catalog-loses-association-and-lifecycle-state-artifact.md (Cause 6) required UPDATE_PROVISIONED_PRODUCT for a plan executed against an EXISTING provisioned product; that direction must keep working. No open servicecatalog issue covers the plan-execution record type.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it (servicecatalog is bootstrapped: service-com-amazonaws-servicecatalog-aws242servicecatalogservice is in get_bootstrap_status().bootstrapped).
2. Create an S3-hosted CloudFormation template, then CreateProduct (CLOUD_FORMATION_TEMPLATE with a provisioning artifact pointing at it), CreatePortfolio, AssociateProductWithPortfolio and AssociatePrincipalWithPortfolio for the calling role; poll ListLaunchPaths for the launch path id.
3. CreateProvisionedProductPlan with PlanType=CLOUDFORMATION, that ProductId/ProvisioningArtifactId/PathId and a ProvisionedProductName the account does not yet hold. Poll DescribeProvisionedProductPlan until Status is CREATE_SUCCESS.
4. Call ExecuteProvisionedProductPlan(PlanId, IdempotencyToken). Note RecordDetail.RecordId and RecordDetail.RecordType — the emulator answers PROVISION_PRODUCT.
5. Wait for the provisioned product to settle AVAILABLE and the plan to read EXECUTE_SUCCESS, then call ListRecordHistory with SearchFilter {Key: 'provisionedproduct', Value: <ProvisionProductId>} (and AccessLevelFilter {Key: 'Account', Value: 'self'}). Observe the one record returned carries RecordType 'UPDATE_PROVISIONED_PRODUCT' for the RecordId step 4 answered as 'PROVISION_PRODUCT'; DescribeRecord(Id=<that RecordId>) reports the same stored type. AWS reports PROVISION_PRODUCT in all three places for a plan that provisioned the product.
6. Regression guard: repeat with a plan created against an ALREADY provisioned product — the execute response, DescribeRecord and ListRecordHistory must all report UPDATE_PROVISIONED_PRODUCT.
7. Re-replay servicecatalog.execute-plan-again-rejected-after-plan-executed and servicecatalog.execute-plan-already-executed-rejected to confirm the fix; both must pass.
