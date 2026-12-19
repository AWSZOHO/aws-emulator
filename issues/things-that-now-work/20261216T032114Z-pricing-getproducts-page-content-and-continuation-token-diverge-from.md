Issue-Source: trace-sweep-divergence
Issue-Trace: pricing-ecc-traj-ec2-vocabulary-in-price-filters
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pricing-ecc-traj-ec2-vocabulary-in-price-filters pricing-ecc-traj-get-products-request-mistakes pricing-ecc-traj-upstream-lookup-page-token-and-os-split
Issue-Shape-Id: com.amazonaws.pricing#AWSPriceListService
Issue-Key: pricing|GetProducts|2xx->2xx|$.NextToken
Issue-Key: pricing|GetProducts|2xx->2xx|$.PriceList[*]
Issue-Finder-Service: com.amazonaws.pricing#AWSPriceListService
Issue-Trace-Services: com.amazonaws.pricing#AWSPriceListService
Issue-Commit: a852bd924cde77777c2c505a7f64fe1f4dd21b56

# GetProducts page content and continuation token diverge from the recorded catalog walk

> _Note: this issue was identified against the code base at commit `a852bd924cde77777c2c505a7f64fe1f4dd21b56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProducts

## Description
GetProducts answers HTTP 200 with the right envelope, but the PAGE it answers with is not the page the corpus recorded: the first offer document of the page is a different product-offer document, and in the first cause the continuation token answered with that page differs too. Two distinct divergence clusters, both pricing/GetProducts, both net-new (no open issue in issues/things-that-do-not-work/ mentions GetProducts or the pricing service's catalog; the open pricing-plan-manager and bcm-pricing-calculator issues are different services).

Cause 1 of 2 — fixture pricing-ecc-traj-ec2-vocabulary-in-price-filters, step task#4 (same cluster also at pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1 and pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4).
  AWS: GetProducts returns 200 with FormatVersion, PriceList and NextToken. Smithy (services/service-com-amazonaws-pricing-awspricelistservice/smithy-model/com-amazonaws-pricing-awspricelistservice.json): GetProducts output PriceList -> PriceListJsonItems, each element being an aws_v1 product-offer document carried as application/json TEXT; GetProducts is @paginated with inputToken=NextToken, outputToken=NextToken, items=PriceList, pageSize=MaxResults (range 1..100). The model says nothing about which product a page begins at, what the document text is, or how a token is spelled, so for those: recorded behavior only. The recording shows a bounded page whose PriceList[0] is the 'Compute Instance' offer document for the smallest t3 size priced in the queried Region under the queried operating system (in this recording t3.nano / us-east-1 / Linux / Shared tenancy / capacitystatus 'Used', sku K7ERD2Q28HHU97DT — those are this recording's values filling the shape, not the requirement), and whose NextToken is present because the selection still holds products behind the page.
  Emulator: answers 200, but the element at $.PriceList[0] is a different offer-document TEXT from the recorded one, and $.NextToken is a different value from the recorded continuation token for that same boundary. Replay verdict 'mismatch', expected_status 200 / actual_status 200, divergence_key 'service=pricing|GetProducts|status=200->200|keys=$.NextToken,$.PriceList[0]'; the only diverging element index is 0, so the page is a one-element page whose single item and whose token are both wrong.
  Why: a client paging GetProducts reads the selection in the order the service publishes it and continues it with the token the page carried. Starting the page at a different product changes which product a price lookup resolves, and a token that does not name the recorded boundary makes the subsequent page of the same walk land somewhere else (or, where the emulator answers no token at all because its own selection ended, truncates the walk and silently hides the rest of the matched products). Either way a price lookup returns a rate for a product the caller did not ask for, or reports fewer matching products than exist.
  Fix: the GetProducts handler and the catalog it pages over — the selection/ordering the handler pages (the `matched` vector built in handle) and the token minted for the page. The offer-document TEXT itself is rendered by the catalog seed/serializer.
  Traces: pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4 (representative), pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4.

Cause 2 of 2 — fixture pricing-ecc-traj-upstream-lookup-page-token-and-os-split, step task#3 (cluster also covers pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3 as its own representative).
  AWS: same modelled contract as above. Recorded behavior only for the page content: continuing the SAME selection with the token the previous page answered with returns the NEXT product of that selection — in this recording the next t3 size up (t3.micro, sku CRAJUW7BTXFMT2UJ), again as a single-element page — and the token the page is continued with resolves to the same boundary it was minted for.
  Emulator: answers 200 with a matching $.NextToken (so the query fingerprint and the page boundary agree with the recording — the selection is being walked at the same offset) but a DIFFERENT $.PriceList[0] offer-document text. divergence_key 'service=pricing|GetProducts|status=200->200|keys=$.PriceList[0]'. Because the boundary agrees and only the item at that boundary differs, the emulator's matched set holds a different product at that position: the ORDER (or the membership) of the selection differs from the published one, independently of pagination arithmetic.
  Why: pagination is only meaningful over a stable, published order. A caller that walks a filtered selection page by page — exactly what the 'page token and os split' recording does — receives products it did not select at the offsets it did select, so a per-size or per-platform price comparison built by paging reads the wrong product for a given position and may never see products that the published order places in the pages it walked.
  Why (shared): both causes are the same defect class — the page GetProducts composes for a bounded query (which product is at which offset of the matched selection, and the token that names the boundary behind it) does not reproduce the published catalog walk.
  Fix: the GetProducts handler's selection/ordering step and the catalog ordering it reads (`ServiceCatalog::products` order and the filter matching that builds `matched`), not the pagination primitive itself, whose token agrees here.
  Traces: pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, bootstrap_signal false, steps_total 40, steps_passed 34, steps_mismatched 5, steps_blocked 1, score_pct 85.0, divergence_count 2.

Cluster 1 (representative pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4, affected_count 4):
  service=pricing, operation=GetProducts, verdict=mismatch, expected_status=200, actual_status=200
  divergence_key: service=pricing|GetProducts|status=200->200|keys=$.NextToken,$.PriceList[0]
  detail: "$.PriceList[0]: value_mismatch (expected '{\"product\":{\"productFamily\":\"Compute Instance\",\"attributes\":{...\"instanceType\":\"t3.nano\"...},\"sku\":\"K7ERD2Q28HHU97DT\"},\"serviceCode\":\"AmazonEC2\",\"terms\":{\"OnDemand\":{\"K7ERD2Q28HHU97DT.JRTCKXETXF\":{...\"pricePerUnit\":{\"USD\":\"0.0052000000\"}...}},\"Reserved\":{\"K7ERD2Q28HHU97DT.4NA7Y494T4\":{...}}}}')"
  EXPECTED: PriceList[0] is that offer document, and NextToken is the continuation token for the boundary behind this one-element page.
  ACTUAL: a different offer-document text at index 0 and a different NextToken value. No other PriceList index diverges, so the page itself holds one element.
  affected: pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4, pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4
  stub_path: "" (not blocked by an unimplemented operation), owned_by: [] (not owned by an open issue)

Cluster 2 (representative pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3, affected_count 1):
  service=pricing, operation=GetProducts, verdict=mismatch, expected_status=200, actual_status=200
  divergence_key: service=pricing|GetProducts|status=200->200|keys=$.PriceList[0]
  detail: "$.PriceList[0]: value_mismatch (expected '{\"product\":{\"productFamily\":\"Compute Instance\",\"attributes\":{...\"instanceType\":\"t3.micro\"...},\"sku\":\"CRAJUW7BTXFMT2UJ\"},\"serviceCode\":\"AmazonEC2\",\"terms\":{\"OnDemand\":{\"CRAJUW7BTXFMT2UJ.JRTCKXETXF\":{...\"pricePerUnit\":{\"USD\":\"0.0104000000\"}...}},\"Reserved\":{\"CRAJUW7BTXFMT2UJ.MZU6U2429S\":{\"priceDimensions\":{\"CRAJUW7BTXFMT2UJ.MZU6U2429S.2TG2D8R56U\":{\"unit\":\"Quantity\",\"description\":\"Upfront Fee\",...}}}}}}')"
  EXPECTED: PriceList[0] is the NEXT product of the same selection; NextToken matches (not listed among the diverging keys).
  ACTUAL: a different offer-document text at index 0 while the continuation token agrees — i.e. the same boundary of the same query holds a different product.
  affected: pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3
  stub_path: "" , owned_by: []

Note: the replay tool clipped the tail of each `detail` string, so the ACTUAL offer-document text is not quoted above; the diverging JSON paths and the expected documents are reproduced verbatim from the divergence records. Model citations: GetProducts input ServiceCode (required), Filters (len 0..50), FormatVersion (len 1..32), NextToken, MaxResults (range 1..100); output FormatVersion, PriceList (PriceListJsonItems), NextToken; @paginated{inputToken: NextToken, outputToken: NextToken, items: PriceList, pageSize: MaxResults}. Relevant emulator code: services/service-com-amazonaws-pricing-awspricelistservice/src/ops/get_products.rs (handle: filter matching, `matched` selection, crate::state::paginate call) and services/service-com-amazonaws-pricing-awspricelistservice/src/state.rs (ServiceCatalog::products order, paginate/encode_next_token, offer_document rendering).

## Steps to Reproduce
1. git clone the project repo and build the emulator from the checkout; boot it (health at /__admin/health, data listener accepting).
2. Replay the simparity-wire-aws-v1 wire corpus against it (replay_wire_corpus).
3. Cause 1: replay fixture `pricing-ecc-traj-ec2-vocabulary-in-price-filters` and stop at step `task#4` — a bounded GetProducts against ServiceCode AmazonEC2 with the EC2 price-filter vocabulary. Compare the response body against the recorded one: `$.PriceList[0]` is a different product-offer document and `$.NextToken` is a different continuation token. The same cluster reproduces at `pricing-ecc-traj-get-products-request-mistakes#task#7`, `pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1` and `pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4`.
4. Cause 2: replay fixture `pricing-ecc-traj-upstream-lookup-page-token-and-os-split` through step `task#3` — i.e. issue the first GetProducts page, then continue the same selection with the NextToken it answered. The continuation token matches the recording but `$.PriceList[0]` of the continued page is a different product-offer document.
5. After a fix, re-replay both fixture steps named in Issue-Trace/Issue-Step and trace_ids and confirm `$.PriceList[0]` (and, for cause 1, `$.NextToken`) match the recorded page byte for byte.
