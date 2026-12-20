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
Issue-Commit: 968588ffe0e3031cc54e1faf262663f315bdc1c9

# pricing GetProducts serves a different page than the recorded walk (first offer document, and the continuation boundary on page one)

> _Note: this issue was identified against the code base at commit `968588ffe0e3031cc54e1faf262663f315bdc1c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProducts

## Description
Two net-new causes, both on pricing GetProducts, both answered HTTP 200 with a body whose PriceList does not carry the offer document the recorded page carries. They share one fault: the SELECTION a filtered GetProducts walks — which products it matches and therefore which product sits at a given offset of the walk and where the walk's next boundary is — is not the selection the recording walks, so a page comes back with the wrong product's offer document and, on the page that opens a walk, with a continuation token naming a different boundary.

Cause 1 of 2: the FIRST page of a filtered EC2 lookup carries the wrong offer document and the wrong NextToken.
  AWS: GetProducts "Returns a list of all products that match the filter criteria" and answers PriceList with the matched products' aws_v1 offer documents, each carried as JSON text (Smithy: GetProducts.output PriceList -> PriceListJsonItems, member SynthesizedJsonPriceListJsonItem @mediaType("application/json"); @paginated inputToken=NextToken, outputToken=NextToken, items=PriceList, pageSize=MaxResults). Which products a filter set matches is stated by Filter.Type: TERM_MATCH "Returns only products that match both the given filter field and the given value", EQUALS "exactly matching the provided value", CONTAINS "contains the provided value as a substring", ANY_OF "is any of the provided values", NONE_OF "is not any of the provided values"; Filter.Field is "the product metadata field" with "Valid values include: ServiceCode, and all attribute names". The model states nothing about which product a page opens at or about the token's form, so for the page CONTENT and the continuation boundary this is recorded behavior only: the recorded page opens with the us-east-1 / Linux / Shared / Used "Compute Instance" product for instanceType t3.nano (sku K7ERD2Q28HHU97DT, usagetype BoxUsage:t3.nano, memory 0.5 GiB, terms.OnDemand rate 0.0052000000 USD per Hrs with description "$0.0052 per On Demand Linux t3.nano Instance Hour", plus a terms.Reserved block), and is answered with a NextToken, i.e. the recording's matched set still holds products behind that page.
  Emulator: replayed against the same recorded request the emulator answers 200 but diverges on exactly two response keys, $.PriceList[0] and $.NextToken (replay verdict: mismatch, divergence key service=pricing|GetProducts|status=200->200|keys=$.NextToken,$.PriceList[0]). The element at offset 0 is a different offer document from the recorded one, and the continuation token the page is answered with is not the recorded one. Because this service mints a token purely from the query fingerprint and the page's end offset (services/service-com-amazonaws-pricing-awspricelistservice/src/state.rs, encode_next_token/paginate) and a LATER page of the same walk replays the recorded token successfully (see Cause 2, whose request carries a recorded NextToken and is accepted), the token encoding itself agrees with the recording; a differing token on the opening page therefore means the page ends at a different boundary, i.e. the emulator matched a different NUMBER of products for the same filter set. Hypothesis: the selection is widened/narrowed by the handler's matching rules rather than by the catalog contents — filter FIELD and VALUE are compared with eq_ignore_ascii_case (same_value/contains_value/any_of in ops/get_products.rs) and an unknown field falls back to a case-insensitive attribute lookup (Product::values_of in state.rs), so a filter spelled in another service's vocabulary or casing selects products the recorded service did not match.
  Why: a client doing a price lookup is handed some other product's price document as the first (often the only) result, and a client that walks the result set resumes at a boundary the recorded service never named — so a cost estimate is computed from the wrong SKU's rate, and a paged walk reads a different slice of the catalog than the one it asked for.
  Fix: the GetProducts handler's filter matching and the selection it paginates — filter_matches/same_value/contains_value/any_of in the operation handler, the attribute lookup it rests on in the service state, and the result-set ordering/pagination boundary those feed.
  Traces: pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4 (representative), and the same cluster at pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4.

Cause 2 of 2: a CONTINUED page of the same walk carries the wrong offer document.
  AWS: same contract as above; the token "indicates the next set of results that you want to retrieve", so the page continued at a boundary holds the products behind that boundary of the SAME selection, in the same published order. Recorded behavior only for the page's content: continuing the walk, the recorded page carries the us-east-1 / Linux / Shared / Used "Compute Instance" product for instanceType t3.micro (sku CRAJUW7BTXFMT2UJ, usagetype BoxUsage:t3.micro, memory 1 GiB, terms.OnDemand rate 0.0104000000 USD per Hrs with description "$0.0104 per On Demand Linux t3.micro Instance Hour", terms.Reserved including the 3yr All Upfront term MZU6U2429S whose Quantity "Upfront Fee" dimension prices 123 USD).
  Emulator: 200, the recorded NextToken is accepted, but $.PriceList[0] is a different offer document than the recorded one (replay verdict: mismatch, divergence key service=pricing|GetProducts|status=200->200|keys=$.PriceList[0]). The boundary decoded, so the walk resumed; the product published at that boundary is not the recorded one.
  Why: a client paging a filtered lookup reads a product it did not ask for at that position — and, together with Cause 1, cannot reconstruct the recorded result set from any sequence of pages.
  Fix: same component — the order the selected products are published in and the page window the handler cuts from it (the result-set construction in the GetProducts handler plus the catalog order it iterates in the service state).
  Traces: pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3.

No open issue covers either cause: the open list carries nothing for pricing GetProducts (the two GetProduct* issues on file are apiportal GetProductSharingPolicy, and the other pricing-family issues are bcm-pricing-calculator / pricing-plan-manager / billingconductor).

## Evidence
Replay summary: trace_set_id=simparity-wire-aws-v1, emulator_up=true, 40 steps, 34 passed, 5 mismatched, 1 blocked, score 85.0%, divergence_count=2, bootstrap_signal=false, not_implemented=0.

Cause 1 — fixture pricing-ecc-traj-ec2-vocabulary-in-price-filters, step task#4 (affected_count=4: pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4, pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4):
  expected_status 200, actual_status 200.
  diverging keys: $.NextToken, $.PriceList[0].
  detail: "$.PriceList[0]: value_mismatch (expected '{\"product\":{\"productFamily\":\"Compute Instance\",\"attributes\":{... \"memory\":\"0.5 GiB\", \"vcpu\":\"2\", \"instanceType\":\"t3.nano\", \"usagetype\":\"BoxUsage:t3.nano\", \"operatingSystem\":\"Linux\", \"regionCode\":\"us-east-1\", \"tenancy\":\"Shared\", \"capacitystatus\":\"Used\", \"operation\":\"RunInstances\", ...},\"sku\":\"K7ERD2Q28HHU97DT\"},\"serviceCode\":\"AmazonEC2\",\"terms\":{\"OnDemand\":{\"K7ERD2Q28HHU97DT.JRTCKXETXF\":{\"priceDimensions\":{\"K7ERD2Q28HHU97DT.JRTCKXETXF.6YS6EN2CT7\":{\"unit\":\"Hrs\",\"endRange\":\"Inf\",\"description\":\"$0.0052 per On Demand Linux t3.nano Instance Hour\",...,\"pricePerUnit\":{\"USD\":\"0.0052000000\"}}},\"sku\":\"K7ERD2Q28HHU97DT\",\"effectiveDate\":\"2026-10-01T00:00:00Z\",\"offerTermCode\":\"JRTCKXETXF\",\"termAttributes\":{}}},\"Reserved\":{...}'".
  Expected: PriceList[0] is that t3.nano document and NextToken is the recorded continuation token.
  Actual: PriceList[0] is a different document (value_mismatch) and NextToken differs from the recorded one.

Cause 2 — fixture pricing-ecc-traj-upstream-lookup-page-token-and-os-split, step task#3 (affected_count=1):
  expected_status 200, actual_status 200.
  diverging key: $.PriceList[0] only (the request's recorded NextToken was accepted, so the boundary decoded).
  detail: "$.PriceList[0]: value_mismatch (expected '{\"product\":{\"productFamily\":\"Compute Instance\",\"attributes\":{... \"memory\":\"1 GiB\", \"instanceType\":\"t3.micro\", \"usagetype\":\"BoxUsage:t3.micro\", \"operatingSystem\":\"Linux\", \"regionCode\":\"us-east-1\", ...},\"sku\":\"CRAJUW7BTXFMT2UJ\"},\"serviceCode\":\"AmazonEC2\",\"terms\":{\"OnDemand\":{\"CRAJUW7BTXFMT2UJ.JRTCKXETXF\":{\"priceDimensions\":{...\"description\":\"$0.0104 per On Demand Linux t3.micro Instance Hour\",...,\"pricePerUnit\":{\"USD\":\"0.0104000000\"}}},...}},\"Reserved\":{\"CRAJUW7BTXFMT2UJ.MZU6U2429S\":{\"priceDimensions\":{\"CRAJUW7BTXFMT2UJ.MZU6U2429S.2TG2D8R56U\":{\"unit\":\"Quantity\",\"description\":\"Upfront Fee\",...,\"pricePerUnit\":{\"USD\":\"123\"}},...'".
  Expected: PriceList[0] is that t3.micro document.
  Actual: PriceList[0] is a different document (value_mismatch); every other key of the response matched.

Corroborating source read (for the Fix pointers only, not as a recorded value): services/service-com-amazonaws-pricing-awspricelistservice/src/ops/get_products.rs filter_matches/same_value/contains_value/any_of compare a filter's Field and Value with eq_ignore_ascii_case; src/state.rs Product::values_of falls back to a case-insensitive attribute lookup; src/state.rs paginate/encode_next_token derive the token from the query fingerprint and the page's end offset only, so an unchanged request can only produce a different token when the matched set's size changed.

## Steps to Reproduce
1. git_clone() the project and boot the emulator built from that checkout.
2. replay_wire_corpus() against it (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture pricing-ecc-traj-ec2-vocabulary-in-price-filters step task#4 — the recorded GetProducts request for the AmazonEC2 catalog. Compare the response body against the recording: $.PriceList[0] is not the recorded t3.nano (sku K7ERD2Q28HHU97DT) offer document and $.NextToken is not the recorded continuation token, although the status is 200 in both. The same cluster reproduces at pricing-ecc-traj-get-products-request-mistakes#task#7 and at pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1 and #task#4.
4. Cause 2: replay fixture pricing-ecc-traj-upstream-lookup-page-token-and-os-split step task#3 — the continuation request carrying the recorded NextToken. The token is accepted (200), but $.PriceList[0] is not the recorded t3.micro (sku CRAJUW7BTXFMT2UJ) offer document.
5. After a fix, re-replay both bindings (pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4 and pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3) and confirm all 5 previously mismatched steps pass.
