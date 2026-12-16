Issue-Source: trace-sweep-divergence
Issue-Trace: apiportal-custom-product-lifecycle
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apiportal-custom-product-lifecycle apiportal-product-api-page-update-refusals apiportal-product-managed-api-association-and-discovery-defaults apiportal-product-request-list-and-length-limits apiportal-product-request-member-bounds apiportal-rule-based-product-filter-count apiportal-product-page-lifecycle-and-display-order apiportal-product-section-api-page-arn-length apiportal-product-tagging-lifecycle
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal|GetProduct|2xx->2xx|$.displayOrder.contents
Issue-Key: apiportal|GetProduct|2xx->2xx|$.displayOrder.productPageArns
Issue-Key: apiportal|GetProduct|2xx->2xx|$.displayOrder.overviewPageArn
Issue-Key: apiportal|UpdateProduct|2xx->2xx|$.displayOrder.productPageArns
Issue-Key: apiportal|GetProduct|2xx->2xx|$.tags.stage
Issue-Key: apiportal|UpdateProduct|2xx->2xx|$.displayOrder.contents[*].productApiPageArns[*]
Issue-Key: apiportal|GetProduct|2xx->2xx|$.displayOrder.contents[*].productApiPageArns[*]
Issue-Key: apiportal|GetProduct|2xx->2xx|$.displayOrder.productPageArns[*]
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# apiportal GetProduct and UpdateProduct responses omit empty displayOrder lists, omit tags and retain unresolvable page ARNs

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProduct

## Description
The product read/write responses are serialized wrong in three ways and the stored displayOrder diverges in a fourth: empty lists are dropped instead of serialized, the tags map is dropped, deleted pages stay referenced, and page ARNs AWS never stores are echoed back. All of these steps answer HTTP 200 on both sides - the defect is entirely in the response body and the state behind it. 4 causes, 9 divergence clusters.

Cause 1 of 4: empty members of `displayOrder` are omitted from the body instead of serialized as empty lists.
  AWS: Smithy: GetProduct output member `displayOrder` is @required and targets DisplayOrder{overviewPageArn: ProductPageArn, productPageArns: ProductPageArnList @length 0..40, contents: Contents @length 0..100}. Both list members accept a minimum length of 0, and the recorded responses always carry them: a product with no pages answers `"displayOrder": {"contents": [], "productPageArns": []}`, and once an overview page is set the structure carries `overviewPageArn` plus `productPageArns: [<that ARN>]`. The empty list is a present member whose value is `[]`, not an absent member.
  Emulator: serializes `displayOrder` with those members missing entirely (replay reports `$.displayOrder.contents: missing (expected [], got None)`, `$.displayOrder.productPageArns: missing (expected [], got None)`, and `$.displayOrder.overviewPageArn: missing` on the step that set one).
  Why: a client reading `product['displayOrder']['productPageArns']` gets a KeyError / nil-map instead of an empty list, so every caller must special-case the emulator; code that iterates the navigation order crashes on a brand-new product. A missing `overviewPageArn` after it was explicitly set also makes the write look like it was dropped.
  Fix: the GetProduct/UpdateProduct response serializer (and whatever builds DisplayOrder from state) - emit present-but-empty lists rather than skipping empty collections, and emit overviewPageArn once stored.
  Traces: apiportal-custom-product-lifecycle#task#2 (GetProduct, representative; the cluster also covers apiportal-product-api-page-update-refusals#task#2, apiportal-product-managed-api-association-and-discovery-defaults#task#4, apiportal-product-request-list-and-length-limits#task#2, apiportal-product-request-member-bounds#task#2 and #task#3, apiportal-rule-based-product-filter-count#task#2), apiportal-product-page-lifecycle-and-display-order#task#7 (GetProduct, also missing overviewPageArn and productPageArns:[<page arn>]), apiportal-product-section-api-page-arn-length#task#2 (UpdateProduct), apiportal-product-section-api-page-arn-length#task#3 (GetProduct), apiportal-product-tagging-lifecycle#task#6 (GetProduct).

Cause 2 of 4: GetProduct does not report the product's tags.
  AWS: Smithy: GetProduct output carries `tags` -> Tags (map, @length min 1 max 50). Recorded behavior: after TagResource adds a tag, GetProduct's body carries that tag under `tags` (`tags.<key>` == the value supplied by the TagResource request); the key and value are the caller's, the member is AWS's.
  Emulator: the `tags` member is absent from the GetProduct response even though the preceding TagResource was accepted (`$.tags.stage: missing (expected 'beta', got None)`).
  Why: the tags written through TagResource are invisible to the read path, so a client cannot confirm its own tagging, and tag-driven inventory/cost tooling sees every product as untagged.
  Fix: the GetProduct handler/serializer - project the resource's tag state into the response's `tags` map (note ListTagsForResource is a separate, already-filed scaffold stub: 20261216T191929Z-apiportal-listtagsforresource-stub.md; this cause is GetProduct's own member and is not covered by it).
  Traces: apiportal-product-tagging-lifecycle#task#6.

Cause 3 of 4: page ARNs that do not resolve to a real ProductApiPage are stored and echoed back.
  AWS: Smithy: DisplayOrder.contents entries carry productApiPageArns -> ProductApiPageArnList (@length 0..1000) of ProductApiPageArn (pattern-constrained ARNs). Recorded behavior: when UpdateProduct supplies section ARNs that do not resolve to existing product API pages (bulk synthetic ARNs, or one that violates the ARN form), the 200 response's `displayOrder.contents[0]` comes back with NO productApiPageArns member at all - AWS does not persist unresolvable references.
  Emulator: stores every supplied ARN verbatim and echoes the whole list back from both UpdateProduct and the following GetProduct (replay reports hundreds of `$.displayOrder.contents[0].productApiPageArns[n]: extra (expected None, got 'arn:aws:apiportal:...:products/p000000001/apipages/ap00000000nn')`, and the malformed `arn:awsxxxx...` ARN echoed verbatim).
  Why: the client is handed a navigation structure full of references that cannot be dereferenced, and any consumer that fans out over productApiPageArns issues requests for pages that do not exist. It also masks the write-time refusal filed as the malformed-ARN cause in the apiportal refusal-paths issue.
  Fix: the UpdateProduct handler's displayOrder.contents persistence - resolve each productApiPageArns entry against stored product API pages and drop/refuse unresolvable ones instead of storing the request verbatim.
  Traces: apiportal-product-request-list-and-length-limits#task#14 (UpdateProduct), apiportal-product-request-list-and-length-limits#task#15 (GetProduct), apiportal-product-section-api-page-arn-length#task#7 (GetProduct, malformed ARN echoed and productPageArns omitted - also a Cause 1 member).

Cause 4 of 4: a deleted ProductPage stays referenced in displayOrder.productPageArns.
  AWS: Smithy: DeleteProductPage removes the page resource; DisplayOrder.productPageArns lists ProductPageArn values. Recorded behavior: after the referenced product page is deleted, GetProduct's displayOrder no longer lists its ARN (the expected body has no entry at productPageArns[0]).
  Emulator: still returns the deleted page's ARN (`$.displayOrder.productPageArns[0]: extra (expected None, got 'arn:aws:apiportal:<region>:<account>:products/<productId>/productpages/<pageId>')`) alongside the Cause 1 omission of `contents`.
  Why: the product advertises navigation entries for a page that 404s, so clients render dead links and reconciliation loops never converge.
  Fix: the DeleteProductPage handler's state update - remove the page's ARN from the owning product's displayOrder (productPageArns and overviewPageArn) when the page is deleted.
  Traces: apiportal-product-page-lifecycle-and-display-order#task#11.

No open issue covers any of these: the only non-stub apiportal issue (20261216T191929Z-apiportal-5-net-new-causes-product-validation-and.md) is about refusal messages and does not mention displayOrder serialization, tags projection or page-ARN state.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; 185 steps, 43 passed, score 23.2%). All nine clusters below are status 200 -> 200: the divergence is the body.

Cause 1:
  apiportal-custom-product-lifecycle#task#2 (GetProduct): $.displayOrder.contents: missing (expected [], got None); $.displayOrder.productPageArns: missing (expected [], got None). Cluster size 7 (see trace list in the description).
  apiportal-product-page-lifecycle-and-display-order#task#7 (GetProduct): $.displayOrder.contents missing (expected []); $.displayOrder.overviewPageArn missing (expected the ARN of the page just set); $.displayOrder.productPageArns missing (expected [<that ARN>]).
  apiportal-product-section-api-page-arn-length#task#2 (UpdateProduct) and #task#3 (GetProduct): $.displayOrder.productPageArns: missing (expected [], got None).
  apiportal-product-tagging-lifecycle#task#6 (GetProduct): $.displayOrder.contents and $.displayOrder.productPageArns both missing (expected []).
  Model: GetProduct output displayOrder is @required -> DisplayOrder; productPageArns @length min 0 max 40; contents @length min 0 max 100.

Cause 2:
  apiportal-product-tagging-lifecycle#task#6 (GetProduct): $.tags.stage: missing (expected 'beta', got None) - 'stage'/'beta' are the key and value the fixture's TagResource supplied; the requirement is that the member is present and carries the caller's tags.
  Model: GetProduct output member tags -> Tags (map, @length 1..50).

Cause 3:
  apiportal-product-request-list-and-length-limits#task#14 (UpdateProduct) and #task#15 (GetProduct): hundreds of diffs of the form $.displayOrder.contents[0].productApiPageArns[n]: extra (expected None, got 'arn:aws:apiportal:us-west-2:000000000000:products/p000000001/apipages/ap00000000nn').
  apiportal-product-section-api-page-arn-length#task#7 (GetProduct): $.displayOrder.contents[0].productApiPageArns[0]: extra (expected None, got 'arn:awsxxxxxxxx...xxx:apiportal:x:000000000000:products/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/apipages/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbb') - an ARN that violates ProductApiPageArn's pattern - plus $.displayOrder.productPageArns missing.

Cause 4:
  apiportal-product-page-lifecycle-and-display-order#task#11 (GetProduct): $.displayOrder.productPageArns[0]: extra (expected None, got 'arn:aws:apiportal:us-west-2:000000000000:products/p000000001/productpages/cccccccccccccccccccc') after the page was deleted; $.displayOrder.contents also missing (expected []).

## Steps to Reproduce
Against the emulator's apiportal endpoint:

Cause 1: CreateProduct(displayName=<any>), then GET /products/{productId} -> the body's displayOrder has no `contents` and no `productPageArns` keys (AWS returns both as []). Then CreateProductPage + UpdateProduct(displayOrder={overviewPageArn:<page arn>, productPageArns:[<page arn>]}) and GET again -> overviewPageArn/productPageArns still absent.

Cause 2: CreateProduct, POST /tags/{productArn} with tags={'stage':'beta'} (204), then GET /products/{productId} -> no `tags` member in the response.

Cause 3: CreateProduct, then UpdateProduct(displayOrder={contents:[{<section>, productApiPageArns:[<many ARNs for api pages that were never created>]}]}) -> the 200 response (and the following GetProduct) echoes every ARN; AWS returns contents[0] with no productApiPageArns.

Cause 4: CreateProduct, CreateProductPage, UpdateProduct(displayOrder={productPageArns:[<page arn>]}), DeleteProductPage(<that page>), then GET /products/{productId} -> the deleted page's ARN is still listed.

Or replay the fixtures named in Issue-Trace / trace_ids.
