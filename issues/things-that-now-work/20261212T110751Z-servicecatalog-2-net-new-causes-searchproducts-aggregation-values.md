Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-product-view-describe-and-search-for-launch-path-holder servicecatalog-portfolio-share-and-organizations-access
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|SearchProducts|2xx->2xx|$.ProductViewSummaries[Name="sim2real-probe-scview-prod-7e34cc9c"].HasDefaultPath
Issue-Key: servicecatalog|DescribePortfolioShares|2xx->2xx|$.PortfolioShareDetails[*]
Issue-Related: 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: b9adc4026776a7467c1feadd04f26fc35d461acd

# servicecatalog: 2 net-new causes — SearchProducts aggregation values and HasDefaultPath diverge, and DescribePortfolioShares lists a share AWS does not

> _Note: this issue was identified against the code base at commit `b9adc4026776a7467c1feadd04f26fc35d461acd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchProducts

## Description
Two net-new wire divergences in the emulated AWS Service Catalog service (sdkId servicecatalog). Both are read paths that answer 200 with body content the recorded AWS response does not have: SearchProducts reports the wrong aggregation vocabulary and the wrong HasDefaultPath, and DescribePortfolioShares reports a portfolio share that AWS does not list for the query. This bundle has 2 causes; both must be closed.

Cause 1 of 2: SearchProducts projects the product's own Owner string and the modeled ProductType enum into ProductViewAggregations, and reports HasDefaultPath true for a product that has no default path.
AWS: Smithy: SearchProducts -> SearchProductsOutput{ProductViewSummaries: list<ProductViewSummary>, ProductViewAggregations: map<String, list<ProductViewAggregationValue>>, NextPageToken}; ProductViewAggregationValue{Value: AttributeValue, ApproximateCount: integer}; ProductViewSummary.Owner is a free-form ProductViewOwner string, ProductViewSummary.Type is the ProductType enum (CLOUD_FORMATION_TEMPLATE | MARKETPLACE | TERRAFORM_OPEN_SOURCE | TERRAFORM_CLOUD | EXTERNAL), and ProductViewSummary.HasDefaultPath is a boolean with default false, documented "Indicates whether the product has a default path. If the product does not have a default path, call ListLaunchPaths to disambiguate between paths." The aggregation vocabulary is not in the model, so for the aggregation values this is recorded behavior only: for a product owned by the calling account and visible through a single portfolio, AWS returns ProductViewAggregations["Owner"] whose value is the OWNING ACCOUNT ID (a 12-digit account number, not the product's Owner attribute) and ProductViewAggregations["ProductType"] whose value is the literal 'ServiceCatalog' (the product-source label, not the ProductType enum member), and it returns HasDefaultPath false for that product.
Emulator: the same SearchProducts request answers 200 with ProductViewAggregations.Owner[0].Value set to the product's Owner attribute as supplied to CreateProduct (recorded run: 'Example Owner' where AWS returned the account id '000000000000'), ProductViewAggregations.ProductType[0].Value set to the modeled enum member 'CLOUD_FORMATION_TEMPLATE' where AWS returned 'ServiceCatalog', and ProductViewSummaries[<the probe product>].HasDefaultPath true where AWS returned false. The account id, the product name and the owner string are per-run values; the requirement is that the Owner aggregation carries the owning account's id, the ProductType aggregation carries 'ServiceCatalog' for a Service-Catalog-authored (non-Marketplace) product, and HasDefaultPath is false for a product with no default path.
Why: a console or client that filters/facets on SearchProducts aggregations builds its filter lists from these values, so it offers the wrong facet keys and no selection in them matches any product. HasDefaultPath true tells the client it may provision without resolving a path, so it skips ListLaunchPaths and then calls ProvisionProduct with no PathId — which AWS refuses for a product that has no default path.
Fix: the SearchProducts handler/serializer in the Service Catalog service — the ProductViewAggregations builder must emit the owning account id under 'Owner' and the product-source label under 'ProductType' rather than echoing stored product fields, and the shared ProductViewSummary projection must compute HasDefaultPath from whether the product actually has a default launch path (default false) rather than hard-coding true. The open issue 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md carries the same HasDefaultPath fault on DescribeProduct/DescribeProductView but does NOT carry this cluster's replay key (replay reports owned_by empty for SearchProducts), so this cause is filed here; the aggregation-value fault is in neither.
Traces: servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12.

Cause 2 of 2: DescribePortfolioShares returns a PortfolioShareDetail entry for a query whose recorded AWS response has an empty PortfolioShareDetails list.
AWS: Smithy: DescribePortfolioShares input {PortfolioId required, Type required (DescribePortfolioShareType enum: ACCOUNT | ORGANIZATION | ORGANIZATIONAL_UNIT | ORGANIZATION_MEMBER_ACCOUNT), PageToken, PageSize<=100}, output {PortfolioShareDetails: list<PortfolioShareDetail>, NextPageToken}, errors InvalidParametersException / ResourceNotFoundException. PortfolioShareDetail carries PrincipalId, Type, Accepted, ShareTagOptions, SharePrincipals. The filtering rule for which shares a given Type reports is not in the model, so this is recorded behavior only: for the portfolio and share-type queried at this step, AWS returned PortfolioShareDetails with NO entries.
Emulator: the same request answers 200 carrying one PortfolioShareDetail — {PrincipalId: <the 12-digit recipient account>, Type: 'ACCOUNT', Accepted: false, ShareTagOptions: false, SharePrincipals: false} (recorded run PrincipalId '123456789012'). The entry's values are per-run; the requirement is that no share detail is reported where AWS reports none. Hypothesis: the handler ignores the required Type input and returns every stored share for the portfolio regardless of share type, so an ACCOUNT share answers an organization-scoped query; an alternative hypothesis is that a preceding share deletion/rejection in the fixture is not applied to the stored share set.
Why: a client enumerating shares of a given type sees a share that does not exist in that scope. Code that keys off DescribePortfolioShares (to decide whether to create a share, to report who a portfolio is shared with, or to clean up shares before deleting a portfolio) acts on a phantom recipient — it skips the CreatePortfolioShare it needed, or attempts DeletePortfolioShare against a principal that holds no share of that type.
Fix: the DescribePortfolioShares handler and the portfolio-share state in the Service Catalog service — the stored shares must be filtered by the request's Type (and by current share existence) before projection into PortfolioShareDetails, which must be empty when no share of that type exists.
Traces: servicecatalog-portfolio-share-and-organizations-access#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, /__admin/health 200 and the :42075 data listener accepts; 435 steps: 367 passed, 60 mismatched, 8 blocked, 0 errored, score 84.4%, 29 divergence clusters). Both clusters are verdict=mismatch, service=servicecatalog, expected 200 / actual 200, with EMPTY stub_path and EMPTY owned_by, i.e. net-new. servicecatalog is bootstrapped (service-com-amazonaws-servicecatalog-aws242servicecatalogservice is in get_bootstrap_status().bootstrapped).

Cause 1 — servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12, SearchProducts, expected 200 / actual 200:
  $.ProductViewAggregations.Owner[0].Value: value_mismatch (expected '000000000000', got 'Example Owner')
  $.ProductViewAggregations.ProductType[0].Value: value_mismatch (expected 'ServiceCatalog', got 'CLOUD_FORMATION_TEMPLATE')
  $.ProductViewSummaries[Name="sim2real-probe-scview-prod-7e34cc9c"].HasDefaultPath: value_mismatch (expected False, got True)
  (divergence_key service=servicecatalog|SearchProducts|status=200->200|keys=$.ProductViewAggregations.Owner[0].Value,$.ProductViewAggregations.ProductType[0].Value,$.ProductViewSummaries[...].HasDefaultPath; affected_count 1)
  Related, already filed: the same HasDefaultPath true-for-false appears on DescribeProduct (task#9, task#11) and DescribeProductView (task#10) of the same fixture, owned by 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md.

Cause 2 — servicecatalog-portfolio-share-and-organizations-access#task#5, DescribePortfolioShares, expected 200 / actual 200:
  $.PortfolioShareDetails[0]: extra (expected None, got {'PrincipalId': '123456789012', 'Type': 'ACCOUNT', 'Accepted': False, 'ShareTagOptions': False, 'SharePrincipals': False})
  (divergence_key service=servicecatalog|DescribePortfolioShares|status=200->200|keys=$.PortfolioShareDetails[0]; affected_count 1)

Model evidence (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json, via smithy_query): SearchProducts output ProductViewSummaries + ProductViewAggregations (map to list<ProductViewAggregationValue>{Value, ApproximateCount}); ProductViewSummary.Owner = ProductViewOwner string, .Type = ProductType enum [CLOUD_FORMATION_TEMPLATE, MARKETPLACE, TERRAFORM_OPEN_SOURCE, TERRAFORM_CLOUD, EXTERNAL], .HasDefaultPath = boolean default false, doc "Indicates whether the product has a default path. If the product does not have a default path, call ListLaunchPaths to disambiguate between paths."; DescribePortfolioShares input Type required (enum ACCOUNT|ORGANIZATION|ORGANIZATIONAL_UNIT|ORGANIZATION_MEMBER_ACCOUNT), output PortfolioShareDetails list<PortfolioShareDetail{PrincipalId, Type, Accepted, ShareTagOptions, SharePrincipals}>.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it (servicecatalog is bootstrapped).
2. Cause 1: replay fixture servicecatalog-product-view-describe-and-search-for-launch-path-holder to step task#12 — create a portfolio and a CloudFormation-template product with a distinct Owner string, associate the product with the portfolio, then call SearchProducts filtered to that product. Observe ProductViewAggregations["Owner"][0].Value is the product's Owner attribute instead of the owning account id, ProductViewAggregations["ProductType"][0].Value is 'CLOUD_FORMATION_TEMPLATE' instead of 'ServiceCatalog', and the returned ProductViewSummary has HasDefaultPath true where AWS returns false.
3. Cause 2: replay fixture servicecatalog-portfolio-share-and-organizations-access to step task#5 — create a portfolio, share it per the fixture, then call DescribePortfolioShares for that PortfolioId and the step's Type. Observe one PortfolioShareDetail (Type ACCOUNT, the recipient account as PrincipalId, all three booleans false) where AWS returns PortfolioShareDetails empty.
4. Full sweep: replay_wire_corpus() reproduces both clusters; re-replay servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12 AND servicecatalog-portfolio-share-and-organizations-access#task#5 to confirm the fix — both causes must pass.
