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
Issue-Commit: 9a4558f2a2fb8ef5a1962e17f6dc6b871cc5ce51

# pricing GetProducts answers 200 with an offer document and a continuation token that diverge from the recorded wire response

> _Note: this issue was identified against the code base at commit `9a4558f2a2fb8ef5a1962e17f6dc6b871cc5ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProducts

## Description
GetProducts is reached, authorizes, selects products and answers HTTP 200 — the status, the envelope and the member set are right. What diverges is the CONTENT of the two output members a client actually consumes: the `PriceList` offer documents and the `NextToken` continuation token. Two distinct causes, both on `pricing`/`GetProducts`.

What this pass VERIFIED is already correct, so a fixer does not re-derive it: for the recorded t3.nano and t3.micro Compute Instance offers the emulator reproduces, byte for byte, the whole published attribute inventory (`dedicatedEbsThroughputDescription` "43 Mbps"/"87 Mbps", `networkPerformance` "Up to 5 Gigabit", `clockSpeed`, `ecu`, `processorFeatures`, `instanceFamilyCategory`, `classicnetworkingsupport`, `storage`, `normalizationSizeFactor`), the on-demand `pricePerUnit` at the ten-place rate scale and its description sentence, the SKU-derived term and rate codes, and the reserved-term arithmetic including the `Quantity` upfront fee. The divergence is NOT in the catalog data or the price arithmetic.

Cause 1 of 2: the `PriceList` offer document does not match the recorded document.

  AWS: Smithy: GetProducts output member `PriceList` (target PriceListJsonItems, paginated `items`), each element a JSON offer document carrying `product` (productFamily/attributes/sku), `serviceCode`, `terms.OnDemand` and, for a reservable product, `terms.Reserved`, plus the document's `version` and `publicationDate`; each term carries its own `effectiveDate`, `offerTermCode`, `termAttributes` and `priceDimensions`. The model constrains none of those values, so for the values themselves this is recorded behavior only: the recording shows one document per matched product, with `terms.OnDemand.<sku>.JRTCKXETXF.effectiveDate` = "2026-10-01T00:00:00Z" and every `Reserved` term dated the same instant — i.e. the SAME publication instant across every document and every term of a reply, and that instant is a property OF THE PUBLISHED PRICE LIST, stable for every reader of that publication.

  Emulator: answers 200 with a document whose `$.PriceList[0]` is reported `value_mismatch` against the recorded one on every step that returns a non-empty PriceList (5 of the corpus's 40 steps; the other 34 pass).

  Hypothesis: the document's publication instant is read from the WALL CLOCK at first touch of the catalog rather than being a property of the published catalog — `services/service-com-amazonaws-pricing-awspricelistservice/src/state.rs` resolves `CATALOG_PUBLICATION_DATE` as `month_start_text(SystemTime::now())` (lines 1899-1905) and stamps it into every document as the top-level `publicationDate`, as the digits of `version`, and as each term's `effectiveDate` (lines 1523-1534, 1554, 1598). A reply served in a different calendar month from the recording therefore reports a different `effectiveDate`/`publicationDate`/`version` for the same, unchanged catalog, and this is the one value in the diverging documents that is not reproducible from the request and the seeded catalog. Secondary candidate, should the comparison be byte-exact on the JSON string: `product.attributes` is held as a `BTreeMap` and so is serialized in ASCII-sorted key order, whereas the recorded document publishes that object unsorted (it opens `enhancedNetworkingSupported`, `intelTurboAvailable`, `memory`, `dedicatedEbsThroughput`, `vcpu`, ...).

  Why: a client that keys a price cache on `(version, effectiveDate)`, picks "the rate in effect for month M", or asserts that two products of one reply were published together, reads a date that moves with the emulator's uptime and the calendar rather than with the catalog. The rate it then applies is attributed to the wrong publication, and two replies taken either side of a month boundary disagree about a catalog that never changed.

  Fix: the pricing crate's state/catalog seeding — the offer-document renderer and the publication instant it stamps into `version`, `publicationDate` and every term's `effectiveDate`; the catalog is immutable, so its publication instant belongs to the seeded data, not to a clock read.

  Traces: pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4 (representative); also pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4, and pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3 (the t3.micro document).

Cause 2 of 2: the `NextToken` a bounded GetProducts page is answered with diverges from the recorded one.

  AWS: Smithy: GetProducts is `@paginated(inputToken: NextToken, outputToken: NextToken, items: PriceList, pageSize: MaxResults)`; `GetProductsResponse$NextToken` is "The pagination token that indicates the next set of results to retrieve", `MaxResults` has range 1..100, and a token the service did not mint for the query being continued is refused with the modelled `InvalidNextTokenException` (HTTP 400) or `ExpiredNextTokenException` (HTTP 400). The token is opaque, so its REQUIREMENT is the round trip: the token a page is answered with, fed back verbatim as `NextToken` with the same query, continues that walk at the boundary the page ended on.

  Emulator: on the paged lookup the cluster reports a 200 whose diverging keys are `$.NextToken` AND `$.PriceList[0]` (divergence_key `service=pricing|GetProducts|status=200->200|keys=$.NextToken,$.PriceList[0]`), i.e. the continuation token it mints is not the recorded one. One further corpus step is reported BLOCKED (steps_blocked: 1), which is what a broken continuation looks like downstream: the follow-up step replays the token it was given, and a walk whose token does not round-trip cannot proceed.

  Candidates, both in the pricing crate's pagination: (a) the token's query fingerprint is computed over a CANONICALIZED condition set — each `(Type, Field, Value)` triple lowercased, then sorted and deduped (`condition_set_fingerprint`, state.rs:1062-1074, over `["GetProducts", ServiceCode]` from ops/get_products.rs:248-261) — so a token minted over the request's literal filter list, or over a different part vector, encodes a different fingerprint for the same selection; (b) the mint rule withholds a token whenever the page exactly consumes the result set (`let token = (end < items.len()).then(...)`, state.rs:1124), so a bounded lookup that matches exactly as many products as it asked for ends its own walk and is answered with no token at all, where the recording shows a token on that page.

  Why: pagination is the only way a client reads a price list larger than one page. A token that is not the one the recorded walk continues with means a client that pages — an SDK paginator, or any caller that stores the token and resumes later — either resumes at the wrong boundary (silently skipping or repeating products, so a lookup reports the wrong product's rate) or is refused with InvalidNextTokenException mid-walk, and a client that stops because no token came back reports a truncated price list as a complete one.

  Fix: the GetProducts handler's pagination seam and the shared token codec in the pricing crate's state — the fingerprint the token is minted over, and the condition under which a page is answered with a token at all.

  Traces: pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4 (representative; the cluster also covers pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1 and #task#4, the fixture whose whole point is the page token).

No open issue covers either cause: the open `pricing`-named issues all belong to other services (bcm-pricing-calculator TagResource, pricing-plan-manager subscriptions, billingconductor DisassociatePricingRules, cloudformation EstimateTemplateCost) and none carries a GetProducts replay key.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 40 steps, 34 passed, 5 mismatched, 1 blocked, score 85.0%, emulator_up=true, bootstrap_signal=false. Both divergence clusters are service=pricing, operation=GetProducts, verdict=mismatch, expected_status=200, actual_status=200 — so the fault is purely in the response body.

Cluster A — divergence_key `service=pricing|GetProducts|status=200->200|keys=$.NextToken,$.PriceList[0]`, representative pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4, affected_count=4 (pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4, pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4).
  detail: `$.PriceList[0]: value_mismatch` — expected an offer document for sku K7ERD2Q28HHU97DT, productFamily "Compute Instance", serviceCode "AmazonEC2", instanceType t3.nano / operatingSystem Linux / regionCode us-east-1, with terms.OnDemand `K7ERD2Q28HHU97DT.JRTCKXETXF` priced `pricePerUnit.USD = "0.0052000000"` per `Hrs`, description `"$0.0052 per On Demand Linux t3.nano Instance Hour"`, `offerTermCode "JRTCKXETXF"`, `effectiveDate "2026-10-01T00:00:00Z"`, `termAttributes {}`, and terms.Reserved `K7ERD2Q28HHU97DT.4NA7Y494T4` described `"Linux/UNIX (Amazon VPC), t3.nano reserved instance applied"`. `$.NextToken` diverges on the same reply.

Cluster B — divergence_key `service=pricing|GetProducts|status=200->200|keys=$.PriceList[0]`, representative pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3, affected_count=1.
  detail: `$.PriceList[0]: value_mismatch` — expected the offer document for sku CRAJUW7BTXFMT2UJ, instanceType t3.micro, memory "1 GiB", dedicatedEbsThroughputDescription "87 Mbps", terms.OnDemand `CRAJUW7BTXFMT2UJ.JRTCKXETXF` `pricePerUnit.USD = "0.0104000000"`, description `"$0.0104 per On Demand Linux t3.micro Instance Hour"`, `effectiveDate "2026-10-01T00:00:00Z"`, and terms.Reserved `CRAJUW7BTXFMT2UJ.MZU6U2429S` carrying the `Quantity` dimension `...2TG2D8R56U` described "Upfront Fee" at `pricePerUnit.USD = "123"`.

Cross-check performed against the checkout, which is what isolates the fault:
  - t3.nano baseline EBS: burst 2085 Mbps (state/instance_shapes.rs:377) x size 0.25 -> `(2085*25 + 600)/1200 = 43` -> "43 Mbps"; t3.micro -> 87. Both equal the recording.
  - t3.micro 3yr standard All Upfront (RESERVED_TERMS "MZU6U2429S", rate_percent 45, upfront_percent 100, state.rs:1227-1234) over 3 x 8760 h: `0.0104 * 45% * 26280` rounded to whole units = 123. Equals the recording's "123".
  - rate_text/display_rate reproduce `"0.0052000000"` / `"$0.0052 ..."` and `"0.0104000000"` / `"$0.0104 ..."` exactly.
  So the attribute inventory, the SKUs, the term codes and every published amount agree; the residue is the publication instant stamped into `version`/`publicationDate`/`effectiveDate`, which state.rs:1899-1905 reads from `SystemTime::now()`, and the continuation token minted by state.rs:1041-1126.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout; confirm it is serving (/__admin/health 200, data listener accepting).
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Cause 1 — replay fixture pricing-ecc-traj-ec2-vocabulary-in-price-filters step task#4: a GetProducts for ServiceCode "AmazonEC2" filtered to the Linux t3.nano, us-east-1 Compute Instance offer. The reply is 200 but `$.PriceList[0]` does not equal the recorded offer document. Diff the returned document against the recorded one and note that `product.attributes`, the SKU, the term/rate codes and every `pricePerUnit` agree, while the document's `version`, top-level `publicationDate` and each term's `effectiveDate` do not: the recording carries "2026-10-01T00:00:00Z", the emulator carries the first instant of the month the emulator process happens to be started in. Restart the emulator in a different calendar month and the same request answers a different `effectiveDate` for an unchanged catalog.
   Same cause, other steps: pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1 and #task#4, and pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3 (the t3.micro document).
4. Cause 2 — replay fixture pricing-ecc-traj-upstream-lookup-page-token-and-os-split from task#1: the bounded GetProducts page is answered 200 with a `$.NextToken` that is not the recorded token (the cluster's diverging keys are `$.NextToken,$.PriceList[0]`). Then feed the RECORDED token back as `NextToken` with the same ServiceCode and Filters and observe the walk does not continue as recorded; one later step of the corpus is reported blocked.
5. Also exercise the boundary case the mint rule turns on: issue a GetProducts whose Filters match exactly `MaxResults` products and observe whether a `NextToken` is returned at all, against what the recording shows for that page.
