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
Issue-Commit: 642946d6df249a4956399573f02d1199b4bfba55

# GetProducts answers a diverging first PriceList offer document and paging boundary

> _Note: this issue was identified against the code base at commit `642946d6df249a4956399573f02d1199b4bfba55`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProducts

## Description
GetProducts answers HTTP 200 for the recorded requests, but the offer document it publishes at the head of the page — and, for a page that is not the end of its walk, the NextToken that names the rest of that walk — are not the ones AWS recorded for the identical request. Two net-new causes, both on the pricing service's GetProducts, bundled here because they are the same fault at the same JSON path ($.PriceList[0]) of the same operation.

Cause 1 of 2: a page-1 EC2 product lookup returns a different first offer document AND a different NextToken (fixture pricing-ecc-traj-ec2-vocabulary-in-price-filters, step task#4; same cluster also at pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1 and #task#4).
  AWS: the Smithy model fixes the shape of the answer, not the catalog behind it, so the contents here are recorded behavior only. Smithy: GetProducts output = FormatVersion (FormatVersion, len 1..32), PriceList (PriceListJsonItems — a list of aws_v1 offer-document JSON strings), NextToken (String); paginated { inputToken: NextToken, outputToken: NextToken, items: PriceList, pageSize: MaxResults }; success status 200. The recording answers this request 200 with $.PriceList[0] = the Compute Instance offer document for instanceType t3.nano in us-east-1 / operatingSystem Linux / tenancy Shared / capacitystatus Used (productFamily "Compute Instance", usagetype BoxUsage:<instanceType>, normalizationSizeFactor 0.25, memory 0.5 GiB, vcpu 2, dedicatedEbsThroughput "Up to 2085 Mbps" with dedicatedEbsThroughputDescription "43 Mbps", networkPerformance "Up to 5 Gigabit"), carrying both terms.OnDemand (offerTermCode JRTCKXETXF, unit Hrs, beginRange 0 / endRange Inf) and terms.Reserved (e.g. offerTermCode 4NA7Y494T4), every term stamped effectiveDate 2026-10-01T00:00:00Z — AND a non-empty NextToken, i.e. the selection holds more products than the page returned. The two dimension sentences are templates, not literals: the on-demand one is "$<rate> per On Demand <operatingSystem> <instanceType> Instance Hour" and the reserved one is "<platform> (Amazon VPC), <instanceType> reserved instance applied" (the Linux platform written as "Linux/UNIX"); the fixed text is those words and their order, while the rate, operating system, instance type, sku, rateCode and term keys are values of the product being priced and of the catalog's own publication — never values to copy from this one recording.
  Emulator: same request, status 200 as expected, but the replay reports verdict=mismatch with divergence_key "service=pricing|GetProducts|status=200->200|keys=$.NextToken,$.PriceList[0]" — $.PriceList[0] is value_mismatch against the document above and $.NextToken does not equal the recorded token. Every other element of the page compares equal, so the answer is the right size and shape and wrong at the head of the page and at the paging boundary. (The replay detail truncates after the expected value, so this issue names the diverging JSON paths rather than the single diverging member; re-replaying the step prints the actual document beside the expected one.)
  Why: a client that reads the first match of a price lookup — the common way a cost estimate resolves a rate — reads an offer document AWS does not publish for that query, and a client that walks the result set continues from a token that does not name the same boundary, so the walk visits a different set of products (or re-reads/skips a page) than it does against AWS.
  Fix: the operation's handler and the state that backs it — the selection, ordering and paging in GetProducts::handle, and the offer-document builder the catalog publishes each product through.
  Traces: pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4 (representative), pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4.

Cause 2 of 2: a narrowed lookup returns a different offer document at $.PriceList[0] while its paging boundary agrees (fixture pricing-ecc-traj-upstream-lookup-page-token-and-os-split, step task#3).
  AWS: recorded behavior only, under the same modelled shape as above. The recording answers 200 with $.PriceList[0] = the Compute Instance offer document for instanceType t3.micro in us-east-1 / Linux / Shared / Used (memory 1 GiB, vcpu 2, normalizationSizeFactor 0.5, dedicatedEbsThroughput "Up to 2085 Mbps" with dedicatedEbsThroughputDescription "87 Mbps"), with terms.OnDemand (unit Hrs, offerTermCode JRTCKXETXF) and terms.Reserved including an all-upfront term (offerTermCode MZU6U2429S) that carries a SECOND price dimension beside its hourly one: unit "Quantity", description "Upfront Fee", no beginRange/endRange, its pricePerUnit stated as a count of whole currency units. "Upfront Fee" and "Quantity" are the fixed text; the fee amount, the rateCode and the term key are derived from the product and its lease, not copied from this recording.
  Emulator: same request, status 200 as expected, verdict=mismatch with divergence_key "service=pricing|GetProducts|status=200->200|keys=$.PriceList[0]" — only the offer document at index 0 diverges; NextToken agrees, so this is the document's content rather than the page boundary.
  Why: a client resolving a rate or a reservation's upfront fee for a specific instance type reads a document that differs from the published one, so a cost calculation built on it is wrong even though the call succeeded.
  Fix: the same component as cause 1 — the offer document GetProducts serialises for a selected product (its attributes and its terms blocks), in the service's state, and the ordering GetProducts::handle returns the selection in.
  Traces: pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3.

No open issue covers pricing/GetProducts: the other pricing-named open issues belong to different services (bcm-pricing-calculator TagResource, pricing-plan-manager subscriptions, billingconductor pricing rules) and none carries these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 40 steps, 34 passed, 5 mismatched, score 85%).

Cause 1 — fixture pricing-ecc-traj-ec2-vocabulary-in-price-filters, step task#4, service=pricing, operation=GetProducts, verdict=mismatch, expected_status=200, actual_status=200, affected_count=4.
  divergence_key: service=pricing|GetProducts|status=200->200|keys=$.NextToken,$.PriceList[0]
  detail: "$.PriceList[0]: value_mismatch (expected '{\"product\":{\"productFamily\":\"Compute Instance\",\"attributes\":{... \"memory\":\"0.5 GiB\", \"instanceType\":\"t3.nano\", \"usagetype\":\"BoxUsage:t3.nano\", \"normalizationSizeFactor\":\"0.25\", \"dedicatedEbsThroughputDescription\":\"43 Mbps\", \"capacitystatus\":\"Used\", \"operatingSystem\":\"Linux\", \"regionCode\":\"us-east-1\"},\"sku\":\"K7ERD2Q28HHU97DT\"},\"serviceCode\":\"AmazonEC2\",\"terms\":{\"OnDemand\":{\"<sku>.JRTCKXETXF\":{\"priceDimensions\":{\"<sku>.JRTCKXETXF.6YS6EN2CT7\":{\"unit\":\"Hrs\",\"endRange\":\"Inf\",\"description\":\"$0.0052 per On Demand Linux t3.nano Instance Hour\",\"beginRange\":\"0\",\"pricePerUnit\":{\"USD\":\"0.0052000000\"}}},\"effectiveDate\":\"2026-10-01T00:00:00Z\",\"offerTermCode\":\"JRTCKXETXF\",\"termAttributes\":{}}},\"Reserved\":{\"<sku>.4NA7Y494T4\":{... \"description\":\"Linux/UNIX (Amazon VPC), t3.nano reserved instance applied\" ..." (the replay detail is truncated at this point; $.NextToken diverges as well, per the divergence key).
  affected: pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4, pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4.

Cause 2 — fixture pricing-ecc-traj-upstream-lookup-page-token-and-os-split, step task#3, service=pricing, operation=GetProducts, verdict=mismatch, expected_status=200, actual_status=200, affected_count=1.
  divergence_key: service=pricing|GetProducts|status=200->200|keys=$.PriceList[0]
  detail: "$.PriceList[0]: value_mismatch (expected '{\"product\":{\"productFamily\":\"Compute Instance\",\"attributes\":{... \"memory\":\"1 GiB\", \"instanceType\":\"t3.micro\", \"usagetype\":\"BoxUsage:t3.micro\", \"normalizationSizeFactor\":\"0.5\", \"dedicatedEbsThroughputDescription\":\"87 Mbps\"},\"sku\":\"CRAJUW7BTXFMT2UJ\"},\"serviceCode\":\"AmazonEC2\",\"terms\":{\"OnDemand\":{...\"description\":\"$0.0104 per On Demand Linux t3.micro Instance Hour\",\"pricePerUnit\":{\"USD\":\"0.0104000000\"}...},\"Reserved\":{\"<sku>.MZU6U2429S\":{\"priceDimensions\":{\"<sku>.MZU6U2429S.2TG2D8R56U\":{\"unit\":\"Quantity\",\"description\":\"Upfront Fee\",\"pricePerUnit\":{\"USD\":\"<whole currency units>\"}}, ..." (truncated; $.NextToken matched for this step).

Expected (both causes): HTTP 200 whose $.PriceList[0] is the offer document AWS publishes for the selected product, and whose $.NextToken names the same paging boundary.
Actual (both causes): HTTP 200 whose $.PriceList[0] differs, plus (cause 1) a $.NextToken that differs.

Components implicated in this checkout: services/service-com-amazonaws-pricing-awspricelistservice/src/ops/get_products.rs (handle: filter selection at the `matched` collection, the query fingerprint, and the call to crate::state::paginate) and services/service-com-amazonaws-pricing-awspricelistservice/src/state.rs (offer_document / on_demand_term / reserved_terms, and paginate / condition_set_fingerprint).

## Steps to Reproduce
1. Clone this branch and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Cause 1: replay fixture pricing-ecc-traj-ec2-vocabulary-in-price-filters step task#4 (and the clustered steps pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1 and #task#4). The step issues GetProducts against the pricing endpoint with the fixture's ServiceCode/Filters. Observe HTTP 200 whose $.PriceList[0] is not the recorded offer document and whose $.NextToken is not the recorded token.
4. Cause 2: replay fixture pricing-ecc-traj-upstream-lookup-page-token-and-os-split step task#3. Observe HTTP 200 whose $.PriceList[0] is not the recorded offer document (NextToken agrees).
5. Diff the actual offer document against the recorded one member by member (product.attributes, terms.OnDemand, terms.Reserved, version/publicationDate) to see which member diverges; for cause 1 also diff the NextToken and the page boundary it encodes.
6. After a fix, re-replay all five steps named above to confirm every bundled cause is closed.
