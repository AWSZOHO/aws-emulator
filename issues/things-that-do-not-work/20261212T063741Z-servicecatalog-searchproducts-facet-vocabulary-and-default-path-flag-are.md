Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|SearchProducts|2xx->2xx|$.ProductViewSummaries[Name="sim2real-probe-scview-prod-8de056cb"].HasDefaultPath
Issue-Related: 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 497dc9388e9f4687620ba91a279daa337ec54755

# SearchProducts facet vocabulary and default-path flag are emulator-internal values

> _Note: this issue was identified against the code base at commit `497dc9388e9f4687620ba91a279daa337ec54755`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchProducts

## Description
ONE net-new wire divergence in the emulated AWS Service Catalog service (service token `servicecatalog`). SearchProducts answers 200 with a well-formed body, but the three values the response is actually consulted for are emulator-internal values instead of the ones AWS computes: the Owner product-view aggregation facet value, the ProductType aggregation facet value, and the HasDefaultPath flag on the returned ProductViewSummary. One cause, to be closed before this issue is submitted.

Related-but-not-covering open issues (named as required; the replay reports this cluster with an EMPTY owned_by, so none of them carries its replay key): 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md, 20261209T184125Z-servicecatalog-searchproducts-returns-wrong-productviewaggregations-vocabulary-and-hasdefaultpath.md, 20261210T001336Z-servicecatalog-searchproducts-returns-non-aws-product-view-aggregation-values.md, 20261210T082122Z-servicecatalog-searchproducts-aggregation-values-and-summary-hasdefaultpath-diverge-from.md and 20261211T192434Z-servicecatalog-searchproducts-owner-and-producttype-facets-plus-hasdefaultpath-carry.md all describe this same SearchProducts response. Each of those issues pins its Issue-Key to a per-run GENERATED product name inside the JSON path ($.ProductViewSummaries[Name="sim2real-probe-scview-prod-<random>"].HasDefaultPath), and this run's generated name is different again (sim2real-probe-scview-prod-8de056cb), so the ownership match on the divergence key never fires and this cluster keeps returning as net-new. A fixer should treat the generated product name as a per-environment value and not part of the key: fixing the behavior described below closes this issue and all five of those.

Cause 1 of 1: SearchProducts reports non-AWS product-view aggregation facet values and a constant HasDefaultPath.
AWS: Smithy (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json) — SearchProducts input {AcceptLanguage @length 0..100, Filters: ProductViewFilters (map), PageSize: PageSizeMax100 @range 0..100 default 0, SortBy: ProductViewSortBy, SortOrder, PageToken @length 0..2024}; output {ProductViewSummaries: list<ProductViewSummary>, ProductViewAggregations: map<ProductViewAggregationType, list<ProductViewAggregationValue>>, NextPageToken}; single modeled error InvalidParametersException (client, httpError 400). ProductViewAggregationValue = {Value: AttributeValue, ApproximateCount: integer default 0}, documented as 'A single product view aggregation value/count pair'. ProductViewSummary.HasDefaultPath = boolean, default false, documented 'Indicates whether the product has a default path. If the product does not have a default path, call ListLaunchPaths to disambiguate between paths.' The model constrains neither facet VALUE, so for the two facets this is recorded behavior only: the recording shows AWS emitting the owning AWS account id (a 12-digit account number) as the Owner facet's Value, and the fixed service-level token 'ServiceCatalog' as the ProductType facet's Value — not the artifact's template-type token. In the same response, for a product that is reachable only through an explicit portfolio launch path, AWS reports HasDefaultPath false, i.e. the flag is COMPUTED from whether the product actually has a default launch path. This is a 200-vs-200 value divergence: no HTTP status, error code or error message is involved on either side.
Emulator: the Owner facet Value is the product's free-text Owner display string (this recording: 'Example Owner'), the ProductType facet Value is the provisioning artifact's template type ('CLOUD_FORMATION_TEMPLATE'), and the ProductViewSummaries entry for that product reports HasDefaultPath true. Status 200, as expected.
Why: the aggregations are search facets a client renders and then feeds straight back as Filters on a follow-up SearchProducts call; facet values the service will not accept as filter values make faceted search unusable, and an Owner facet keyed on a display string rather than the owning account id makes cross-account grouping wrong. HasDefaultPath is a branch instruction: told true, a client skips ListLaunchPaths and calls ProvisionProduct with no PathId, which real AWS refuses for a product with no default path — so the emulator steers callers into a request AWS rejects.
Fix: the aggregation construction in the SearchProducts handler (aggregate the Owner facet by the owning account id and the ProductType facet by the catalog's service-level product-type token) plus the shared HasDefaultPath computation in the ProductViewSummary projection that handler reuses, which must derive the flag from the product's launch-path state instead of emitting a constant true.
Traces: servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true ("/__admin/health answered 200 and the :40455 data listener accepts"), bootstrap_signal false, 435 steps total — 365 passed, 62 mismatched, 8 blocked, 0 errored, score_pct 83.9, 28 divergence clusters. This cluster is verdict=mismatch, expected_status 200 / actual_status 200, stub_path EMPTY and owned_by EMPTY (net-new); all 27 other clusters in this sweep were already owned by an open issue or filed as stubs.

Cause 1 — fixture servicecatalog-product-view-describe-and-search-for-launch-path-holder, step task#12, operation SearchProducts, divergence_key servicecatalog|SearchProducts|status=200->200|keys=$.ProductViewAggregations.Owner[0].Value,$.ProductViewAggregations.ProductType[0].Value,$.ProductViewSummaries[Name="sim2real-probe-scview-prod-8de056cb"].HasDefaultPath (affected_count 1):
  $.ProductViewAggregations.Owner[0].Value: value_mismatch (expected '000000000000', got 'Example Owner')
  $.ProductViewAggregations.ProductType[0].Value: value_mismatch (expected 'ServiceCatalog', got 'CLOUD_FORMATION_TEMPLATE')
  $.ProductViewSummaries[Name="sim2real-probe-scview-prod-8de056cb"].HasDefaultPath: value_mismatch (expected False, got True)

Per-run values vs requirements: '000000000000' is this environment's account id and 'sim2real-probe-scview-prod-8de056cb' is a generated product name — neither is a requirement. The requirements are that the Owner facet Value is the owning account id of the calling account, that the ProductType facet Value is the fixed token 'ServiceCatalog', and that HasDefaultPath is false for a product that has no default launch path.

Model evidence (smithy_query query=operation operation=SearchProducts and query=shape shape=ProductViewSummary,ProductViewAggregationValue,ProductViewAggregations,ProductViewAggregationType against services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): SearchProductsOutput = ProductViewSummaries + ProductViewAggregations (map<ProductViewAggregationType, list<ProductViewAggregationValues>>) + NextPageToken; ProductViewAggregationValue = Value (AttributeValue) + ApproximateCount (integer, default 0); ProductViewSummary.HasDefaultPath = boolean, default false, documented against ListLaunchPaths; ProductViewSummary.Owner is free text ('Contact the product administrator for the significance of this value') and ProductViewSummary.Type is the ProductType enum — neither is the aggregation facet vocabulary, hence 'recorded behavior only' for the two facet values.

Bootstrap gate: servicecatalog is bootstrapped (get_bootstrap_status lists service-com-amazonaws-servicecatalog-aws242servicecatalogservice under bootstrapped and pending is empty), so this fidelity finding is filed rather than deferred.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout (servicecatalog is bootstrapped).
2. Replay fixture servicecatalog-product-view-describe-and-search-for-launch-path-holder up to step task#12: create a product with a CloudFormation provisioning artifact, attach it to a portfolio so the product is reachable only through an explicit launch path, then call SearchProducts with a filter selecting that product.
3. Inspect the 200 response:
   - ProductViewAggregations.Owner[0].Value is the product's free-text Owner display string instead of the 12-digit owning account id.
   - ProductViewAggregations.ProductType[0].Value is 'CLOUD_FORMATION_TEMPLATE' instead of the fixed token 'ServiceCatalog'.
   - The ProductViewSummaries entry for that product reports HasDefaultPath true where AWS reports false (the product has no default launch path).
4. Full sweep: replay_wire_corpus() reproduces this cluster. Re-replay servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12 to confirm the fix.
