Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|SearchProducts|2xx->2xx|$.ProductViewSummaries[Name="sim2real-probe-scview-prod-5d0e5126"].HasDefaultPath
Issue-Related: 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: b91ebb76e958854cc8b97b51af5fb5bcc07bf04a

# servicecatalog: SearchProducts reports product-field aggregation values and a false-positive HasDefaultPath

> _Note: this issue was identified against the code base at commit `b91ebb76e958854cc8b97b51af5fb5bcc07bf04a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchProducts

## Description
One net-new wire divergence in the emulated AWS Service Catalog service (sdkId servicecatalog). SearchProducts answers 200 but with a ProductViewAggregations vocabulary built from the stored product's own fields, and with HasDefaultPath set true on a product that has no default launch path. This bundle has 1 cause.

Cause 1 of 1: SearchProducts projects the product's Owner attribute and the modeled ProductType enum member into ProductViewAggregations, and reports HasDefaultPath true where AWS reports false.
AWS: Smithy (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): SearchProducts -> SearchProductsOutput{ProductViewSummaries: list<ProductViewSummary>, ProductViewAggregations: map<String, list<ProductViewAggregationValue>>, NextPageToken}, error InvalidParametersException (400). ProductViewAggregationValue{Value: AttributeValue, ApproximateCount: integer default 0}. ProductViewSummary.Owner is a free-form ProductViewOwner string (doc: "The owner of the product. Contact the product administrator for the significance of this value."); ProductViewSummary.Type is the ProductType enum (CLOUD_FORMATION_TEMPLATE | MARKETPLACE | TERRAFORM_OPEN_SOURCE | TERRAFORM_CLOUD | EXTERNAL); ProductViewSummary.HasDefaultPath is a boolean with default false, documented "Indicates whether the product has a default path. If the product does not have a default path, call ListLaunchPaths to disambiguate between paths." The aggregation vocabulary itself is not in the model, so for the aggregation values this is recorded behavior only: for a product authored in Service Catalog, owned by the calling account and visible through a single portfolio, AWS returns ProductViewAggregations["Owner"] whose Value is the OWNING ACCOUNT ID (a 12-digit account number, not the product's Owner attribute) and ProductViewAggregations["ProductType"] whose Value is the literal product-source label 'ServiceCatalog' (not a ProductType enum member), and it returns HasDefaultPath false for a product that has no default path.
Emulator: the same SearchProducts request answers 200 with ProductViewAggregations.Owner[0].Value set to the Owner string supplied to CreateProduct, ProductViewAggregations.ProductType[0].Value set to the modeled enum member 'CLOUD_FORMATION_TEMPLATE', and the matching ProductViewSummaries entry carrying HasDefaultPath true. In the replayed run the mismatches were: $.ProductViewAggregations.Owner[0].Value expected '000000000000', got 'Example Owner'; $.ProductViewAggregations.ProductType[0].Value expected 'ServiceCatalog', got 'CLOUD_FORMATION_TEMPLATE'; $.ProductViewSummaries[Name="sim2real-probe-scview-prod-5d0e5126"].HasDefaultPath expected False, got True. The account id, the product name and the owner string are per-run values and are NOT part of the requirement; the requirement is that the 'Owner' aggregation carries the owning account's id, the 'ProductType' aggregation carries 'ServiceCatalog' for a Service-Catalog-authored (non-Marketplace) product, and HasDefaultPath is false for a product with no default launch path.
Why: a console or client that facets/filters on SearchProducts aggregations builds its filter lists from these values, so it offers facet values that no product in the account matches and every selection returns nothing. HasDefaultPath true tells the client it may provision without resolving a launch path, so it skips ListLaunchPaths and calls ProvisionProduct with no PathId, which AWS refuses for a product that has no default path.
Fix: the SearchProducts handler/serializer in the Service Catalog service — the ProductViewAggregations builder must emit the owning account id under 'Owner' and the product-source label under 'ProductType' instead of echoing stored product fields, and the shared ProductViewSummary projection must compute HasDefaultPath from whether the product actually has a default launch path (default false) rather than hard-coding true. Related open issues that do NOT cover this cluster: 20261212T110751Z-servicecatalog-2-net-new-causes-searchproducts-aggregation-values.md describes the same fault but replay reports owned_by EMPTY for this cluster (its recorded Issue-Key pins a previous run's generated product name inside the HasDefaultPath JSON path, so it does not carry this cluster's replay key); 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md carries the same HasDefaultPath true-for-false on DescribeProduct/DescribeProductView of this fixture but not on SearchProducts.
Traces: servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true; /__admin/health answered 200 and the :43811 data listener accepts; 435 steps: 367 passed, 60 mismatched, 8 blocked, 0 errored, score 84.4%; 29 divergence clusters). This cluster is the ONLY one of the 29 with EMPTY stub_path AND EMPTY owned_by, i.e. net-new; all 28 others are owned by open issues or filed by a stub.

Cause 1 — servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12, SearchProducts, verdict mismatch, expected 200 / actual 200, affected_count 1:
  $.ProductViewAggregations.Owner[0].Value: value_mismatch (expected '000000000000', got 'Example Owner')
  $.ProductViewAggregations.ProductType[0].Value: value_mismatch (expected 'ServiceCatalog', got 'CLOUD_FORMATION_TEMPLATE')
  $.ProductViewSummaries[Name="sim2real-probe-scview-prod-5d0e5126"].HasDefaultPath: value_mismatch (expected False, got True)
  divergence_key: service=servicecatalog|SearchProducts|status=200->200|keys=$.ProductViewAggregations.Owner[0].Value,$.ProductViewAggregations.ProductType[0].Value,$.ProductViewSummaries[Name="sim2real-probe-scview-prod-5d0e5126"].HasDefaultPath

The same HasDefaultPath true-for-false appears at task#9/task#11 (DescribeProduct) and task#10 (DescribeProductView) of this fixture, both reported owned_by 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md and therefore not re-filed here.

Model evidence (smithy_query on services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): SearchProducts output = ProductViewSummaries (list) + ProductViewAggregations (map -> list<ProductViewAggregationValue{Value: AttributeValue, ApproximateCount: integer default 0}>) + NextPageToken; ProductViewSummary.Owner = ProductViewOwner string (length 0..8191), .Type = ProductType enum [CLOUD_FORMATION_TEMPLATE, MARKETPLACE, TERRAFORM_OPEN_SOURCE, TERRAFORM_CLOUD, EXTERNAL], .HasDefaultPath = boolean default false with the ListLaunchPaths disambiguation doc.

Bootstrap gate: servicecatalog is bootstrapped (service-com-amazonaws-servicecatalog-aws242servicecatalogservice is in get_bootstrap_status().bootstrapped; pending is empty).

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout (servicecatalog is bootstrapped).
2. Replay fixture servicecatalog-product-view-describe-and-search-for-launch-path-holder up to step task#12: create a portfolio and a CloudFormation-template product whose Owner attribute is a distinct non-account-id string, associate the product with the portfolio, then call SearchProducts filtered to that product.
3. Observe in the 200 response: ProductViewAggregations["Owner"][0].Value is the product's Owner attribute instead of the owning account id; ProductViewAggregations["ProductType"][0].Value is 'CLOUD_FORMATION_TEMPLATE' instead of 'ServiceCatalog'; the returned ProductViewSummary for the product has HasDefaultPath true where AWS returns false.
4. Full sweep: replay_wire_corpus() reproduces the cluster. Re-replay servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12 to confirm the fix.
