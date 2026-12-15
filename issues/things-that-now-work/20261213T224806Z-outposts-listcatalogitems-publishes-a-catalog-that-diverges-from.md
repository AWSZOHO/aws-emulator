Issue-Source: trace-sweep-divergence
Issue-Trace: outposts-catalog-list-catalog-items
Issue-Step: task#4-placeholder
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: outposts-catalog-list-catalog-items
Issue-Shape-Id: com.amazonaws.outposts#OutpostsOlafService
Issue-Key: outposts|ListCatalogItems|2xx->2xx|$.CatalogItems[*]
Issue-Finder-Service: com.amazonaws.outposts#OutpostsOlafService
Issue-Trace-Services: com.amazonaws.outposts#OutpostsOlafService
Issue-Commit: f1240dba0e63895d076a2ad2c6d7a35edc0c6034

# outposts ListCatalogItems publishes a catalog that diverges from the third item on and is two items short

> _Note: this issue was identified against the code base at commit `f1240dba0e63895d076a2ad2c6d7a35edc0c6034`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCatalogItems

## Description
Cause 1 of 1: ListCatalogItems answers 200 with a hardware catalog whose MEMBERSHIP and per-item published facts are this emulator's own invented reference data rather than the catalog AWS Outposts publishes. Only the first two entries agree; every entry from index 2 onward is a different configuration, and the catalog is two entries short of the published one.

AWS: Smithy: ListCatalogItems -> ListCatalogItemsOutput$CatalogItems (CatalogItemListDefinition of CatalogItem), GET /catalog/items, 200. CatalogItem$CatalogItemId targets SkuCode (@length 1..10, @pattern ^OR-[A-Z0-9]{7}$) and is documented as "The ID of the catalog item"; GetCatalogItem reads a configuration back by exactly that id ({CatalogItemId} @httpLabel, same SkuCode pattern). The model declares the catalog's CONTENTS nowhere, so the requirement here is recorded behavior only: the catalog is published, account-independent reference data, so the SKU set and each SKU's published facts (ItemStatus, EC2Capacities{Family,MaxSize,Quantity}, PowerKva, WeightLbs, SupportedUplinkGbps, SupportedStorage, RackScalingType) are fixed values a client may hold and re-read, not per-run values. The recording shows a catalog of 37 items in ascending CatalogItemId order whose third, fourth and fifth entries are OR-H2X6KJ3 (RACK/AVAILABLE, EC2Capacities [{Family c7i, MaxSize 48xlarge, Quantity 5}], PowerKva 14.162, WeightLbs 1527, SupportedUplinkGbps [10,40,100], SupportedStorage [EBS], RackScalingType MULTI_RACK), OR-HSZHMMF (r5/24xlarge x12, PowerKva 14.53, WeightLbs 1677, SupportedStorage [EBS,S3], MULTI_RACK) and OR-HUZEI16 (m5/24xlarge x8 plus a second family).

Emulator: the catalog it serves is the 35-row CATALOG_ITEMS table in state, sorted ascending by sku_code. Its entries 0 and 1 (OR-FWTFFXJ, OR-G4Q39QN) coincide with the recording, and from index 2 on it publishes an entirely different SKU set: index 2 is OR-H4N2TQ8 (c5/24xlarge x4, PowerKva 10.1, WeightLbs 1392, SupportedUplinkGbps [1,10,40], SupportedStorage [EBS], SINGLE_RACK) where OR-H2X6KJ3 is expected, index 3 is OR-H7JR3MD (c5d/24xlarge x2, PowerKva 7.6, WeightLbs 1346, uplinks [10,40], SINGLE_RACK) where OR-HSZHMMF is expected, and so on through index 34; indexes 35 and 36 are absent altogether because the table holds only 35 configurations. Its rows also cap host quantities at 6 and weight at 1468 lbs, so none of them can carry the published 8- and 12-host, 1527/1677 lb configurations.

Why: a client picks hardware from this read and then orders, quotes or re-reads it BY CatalogItemId. Holding any of the 35 SKUs AWS publishes from the third entry on, it gets NotFoundException (404) from GetCatalogItem and cannot place an order or get a quote for hardware the real service offers, while an emulator-only SKU it discovered here does not exist in any real account. Capacity planning off PowerKva / WeightLbs / SupportedUplinkGbps / RackScalingType is also wrong per item, and a paginated walk of the catalog ends two items early, so a client that cross-checks the catalog against a known SKU list finds entries missing.

Fix: the service's published reference data — the CATALOG_ITEMS table that seeds the store's catalog_items, not the ListCatalogItems handler, which pages and filters that table correctly. The table must publish the same SKU set, in the same ascending-CatalogItemId order, with the same per-SKU EC2Capacities (including host quantities above the current ceiling of 6), PowerKva, WeightLbs, SupportedUplinkGbps, SupportedStorage, ItemStatus and RackScalingType the service publishes; the MAX_PUBLISHED_FAMILIES / quantity assumptions baked into the rows need to widen with it. GetCatalogItem resolves by the same sku_code, so correcting the table fixes both reads at once.

Traces: outposts-catalog-list-catalog-items#task#1 (35 of 37 CatalogItems entries diverge: $.CatalogItems[2]..$.CatalogItems[36]). No open issue covers this; the open outposts issues concern UpdateOutpost validation and UpdateSite tags.

## Evidence
Fixture outposts-catalog-list-catalog-items, step task#1, GET /catalog/items (ListCatalogItems).
Expected status 200, actual status 200 — the divergence is wholly in the body.

Diverging JSON paths: $.CatalogItems[2] through $.CatalogItems[36] (35 of 37 entries).

  $.CatalogItems[2]
    expected: {CatalogItemId: OR-H2X6KJ3, CurrentType: AC, Dimensions: OUTPOST_RACK, EC2Capacities: [{Family: c7i, MaxSize: 48xlarge, Quantity: 5}], ItemClass: RACK, ItemStatus: AVAILABLE, PowerKva: 14.162, RackScalingType: MULTI_RACK, RackUnitHeight: HEIGHT_42U, SupportedStorage: [EBS], SupportedUplinkGbps: [10,40,100], SupportedUplinkGiB: [10,40,100], WeightLbs: 1527}
    actual:   {CatalogItemId: OR-H4N2TQ8, CurrentType: AC, Dimensions: OUTPOST_RACK, EC2Capacities: [{Family: c5, MaxSize: 24xlarge, Quantity: 4}], ItemClass: RACK, ItemStatus: AVAILABLE, PowerKva: 10.1, RackScalingType: SINGLE_RACK, RackUnitHeight: HEIGHT_42U, SupportedStorage: [EBS], SupportedUplinkGbps: [1,10,40], SupportedUplinkGiB: [1,10,40], WeightLbs: 1392}

  $.CatalogItems[3]
    expected: {CatalogItemId: OR-HSZHMMF, EC2Capacities: [{Family: r5, MaxSize: 24xlarge, Quantity: 12}], PowerKva: 14.53, RackScalingType: MULTI_RACK, SupportedStorage: [EBS, S3], SupportedUplinkGbps: [10,40,100], WeightLbs: 1677, ...}
    actual:   {CatalogItemId: OR-H7JR3MD, EC2Capacities: [{Family: c5d, MaxSize: 24xlarge, Quantity: 2}], PowerKva: 7.6, RackScalingType: SINGLE_RACK, SupportedStorage: [EBS, S3], SupportedUplinkGbps: [10,40], WeightLbs: 1346, ...}

  $.CatalogItems[4]
    expected: {CatalogItemId: OR-HUZEI16, EC2Capacities: [{Family: m5, MaxSize: 24xlarge, Quantity: 8}, {...}], ...}

  $.CatalogItems[35], $.CatalogItems[36]: absent from the answer entirely — the emulator's catalog holds 35 configurations, the recorded one 37.

Entries 0 and 1 (CatalogItemId OR-FWTFFXJ, OR-G4Q39QN) match, which is why the divergence starts at index 2: the emulator sorts the same way, it simply publishes a different set of configurations.

Code: the served catalog is the CATALOG_ITEMS table in services/service-com-amazonaws-outposts-outpostsolafservice/src/state/catalog.rs (rows at lines 753-1324, 35 entries, sku_code values OR-FWTFFXJ, OR-H4N2TQ8, OR-H7JR3MD, OR-HB5YK2W, ... OR-MD9N3KQ; MAX_PUBLISHED_FAMILIES = 2 at line 633). The handler in src/ops/list_catalog_items.rs (lines 186-209) only filters and pages that table, so the table's contents are the whole divergence. The same sku_code is the label GetCatalogItem resolves by (documented at catalog.rs line 700).

## Resolution

Fixed for every configuration this report's evidence identifies, and for the catalog's published size and order: the catalog now publishes OR-H2X6KJ3, OR-HSZHMMF and OR-HUZEI16 with the facts stated above, holds 37 configurations, and serves them in ascending CatalogItemId order, with GetCatalogItem resolving each published code. The published host quantity and weight are no longer capped below what the catalog publishes, and every SkuCode this service chooses itself now sorts after every code the evidence identifies, so such a row cannot take a published configuration's position.

Declined residue: the published SkuCode and figures of the catalog's remaining configurations ($.CatalogItems[5] onward) are an opaque identity no rule produces and no source available in the checkout names — the Smithy model declares the catalog's contents nowhere, and this report identifies five of the 37 entries and nothing about the others. Those positions keep this service's own configurations, so a replay of ListCatalogItems still reports them as divergent; they cannot be derived, only guessed, and are not fitted to one recording.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture outposts-catalog-list-catalog-items, step task#1: GET /catalog/items (outposts ListCatalogItems) with no filters and no MaxResults.
3. Compare the returned CatalogItems list to the recorded response element by element. Entries 0-1 match; entry 2 onward carry different CatalogItemIds and different published facts, and the recorded entries at indexes 35 and 36 have no counterpart at all.
4. Take any CatalogItemId the recorded list carries from index 2 on (e.g. OR-H2X6KJ3) and call GetCatalogItem on it: the emulator cannot resolve it, because no row of its catalog publishes that SKU.
