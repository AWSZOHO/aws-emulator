Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: d1b951c72126354a3428587b6e2188947a1616ea

# Every entity id is minted `ent-…`, so an OfferSet entity carries an id the model's own OfferSet EntityId filter forbids

_Filed: 2026-12-18T00:30:38Z_
_Operation: StartChangeSet | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d1b951c72126354a3428587b6e2188947a1616ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`mint_entity_id` mints ONE id form for every entity type — `ENTITY_ID_PREFIX` (`"ent-"`) plus twelve hex digits — and `StartChangeSet` uses it for a change that creates an entity of any of the seventeen types in `ENTITY_TYPES`, `OfferSet` included.

The model, however, declares a narrower form for the entity id of an OfferSet: `OfferSetEntityIdFilterValueList`, the list `OfferSetFilters$EntityId$ValueList` targets ("Allows filtering on entity id of an offer set"), bounds its member with `@pattern("^offerset-[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$")`. Every one of the other ten per-type `*EntityIdFilterValueList` shapes uses the bare entity-id pattern; `OfferSet` is the one type whose own id the model states carries the `offerset-` prefix.

Two consequences follow from the single minted form:

1. `ListEntities` (and `DescribeEntity` / `BatchDescribeEntities`) report an OfferSet entity's `EntityId` as `ent-000000000001`, and that value, fed back into the per-type filter the model provides for exactly that purpose, is refused by the boundary walk against the pattern above. So `EntityTypeFilters.OfferSetFilters.EntityId` can never select any OfferSet entity this emulator creates: the field is dead for every record in the store.
2. The two filter surfaces of one operation then disagree about the same id. The generic `FilterList` `EntityId` filter judges its values with `crate::state::is_entity_id` (`^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$`), which admits `ent-…`, so the id the listing reported selects the entity on the generic surface and is refused on the per-type surface — while `list_entities.rs` maps both onto the same record attribute (`EntityCriterion::on("EntityId")` -> `EntityRecord::attribute_values("EntityId")` -> `vec![self.id]`).

This is the very failure mode the crate states a rule against for the other values it mints: `MINTED_ARN_MAX` exists so that a minted ARN satisfies every member that takes it back, "an ARN past it would be answered in a member that forbids it, and then refused as input by the very operation that reported it". An OfferSet entity id is answered in a member that reports it and then refused by the member that takes it back. The crate also already states the `offerset-` prefix in one place — `DetailSyntax::PrefixedId("offerset-")` for `OfferSummary$OfferSetId` — so the form is known to this crate; only the minter does not know it.

## Evidence

Smithy model (`smithy_query(query="shape", shape="com.amazonaws.marketplacecatalog#OfferSetEntityIdFilterValueList")`) — the list `OfferSetFilters$EntityId$ValueList` targets:
```
"com.amazonaws.marketplacecatalog#OfferSetEntityIdFilterValueList": {"type": "list", "length": {"min": 1, "max": 10},
  "member": {"target": "OfferSetEntityIdString", "length": {"min": 1, "max": 255},
             "pattern": "^offerset-[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$"}}
```
and its filter shape's doc (`shape="OfferSetFilters"`): `"EntityId": {"target": "OfferSetEntityIdFilter", "doc": "<p>Allows filtering on <code>EntityId</code> of an offer set.</p>"}`. For contrast, the sibling `shape="OfferEntityIdFilterValueList"` member carries `"pattern": "^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$"` — no prefix.

services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:686-688
```
/// The prefix every entity id this service mints carries
/// ([`ComAmazonawsMarketplacecatalogAwsmpseymourState::mint_entity_id`]).
pub const ENTITY_ID_PREFIX: &str = "ent-";
```

services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:2263-2275 — one form for every type, with no reference to the type being created:
```
/// Mint an unused entity id matching `ResourceId`'s `^[\w\-]+$`.
pub fn mint_entity_id(&mut self) -> String {
    loop {
        self.entity_seq = self.entity_seq.wrapping_add(1);
        let id = format!("{ENTITY_ID_PREFIX}{:012x}", self.entity_seq & 0xffff_ffff_ffff);
```
called from services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/start_change_set.rs (the create branch of the change resolution):
```
                        None => (store.mint_entity_id(), true),
```

The crate already states the prefix, in state/detail_contracts.rs:291-298:
```
/// The contract of `OfferSummary$OfferSetId`: `OfferSetIdString`'s
/// `@length(min: 1, max: 50)` and its prefixed-id pattern.
pub(super) const OFFER_SET_ID: DetailContract = DetailContract {
    values: &[],
    length: (1, 50),
    syntax: &[DetailSyntax::PrefixedId("offerset-")],
```

The rule the crate states for every other value it mints — state/arns.rs:533-547:
```
/// How long an ARN this service MINTS may be: the TIGHTEST of the modelled
/// `@length` maxima of the shapes the members carrying one target.
/// ... So the
/// tighter bound is the one every minted ARN has to satisfy: an ARN past it
/// would be answered in a member that forbids it, and then refused as input by
/// the very operation that reported it.
```

The two surfaces that disagree, both inside src/ops/list_entities.rs:
```
664:        EntityTypeFilters::OfferSetFilters(asked) => {
665:            values!(&mut criteria, "EntityId", asked.entity_id);
```
versus the generic surface at list_entities.rs:283-295, whose comment claims the two agree:
```
        // The same shared rule `ListChangeSets` judges its `FilterList` by, over
        // the attributes this list publishes: each filter names one of them and
        // carries values that attribute can hold — an `EntityId` value that is
        // not an entity id at all is refused here, as every member of this
        // service that names an entity is — and no attribute is named twice.
        let predicates = match crate::state::filter_predicates(
```
and state.rs:4138 `pub const ENTITY_ID_PATTERN: &str = "^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$";` — the form `filter_value_form(ENTITY_ID_FILTER_NAME)` holds the generic surface to, which `ent-000000000001` satisfies.

Test coverage: nothing pins or justifies the current id for an OfferSet. `grep -r OfferSetFilters tests/` matches only `tests/all/entity_type_projections.rs:648` (`AssociatedOfferIds`) and `:654` (`SolutionId`) — no case filters an OfferSet listing by `EntityId`, so the dead filter field is untested. `tests/all/filter_value_forms.rs:3-21` states that it drives the entity-id form "through every surface that carries such a value: the `EntityId` filter of BOTH lists, the `ChangeSetName` filter of `ListChangeSets`, and `AssessmentTargetFilter$EntityId`" — the per-type `OfferSetFilters$EntityId` is not among them. `tests/all/summary_member_contracts.rs:647-648` pins the `offerset-` prefix only for the `OfferSetId` DETAILS member of an Offer, never for an OfferSet entity's own id.

## Steps to Reproduce

1. Start the emulator and POST /StartChangeSet with {"Catalog": "AWSMarketplace", "ChangeSet": [{"ChangeType": "CreateOfferSet", "Entity": {"Type": "OfferSet@1.0"}, "Details": "{\"Name\":\"set-one\"}"}]} (any ChangeType in crate::state::CHANGE_TYPES; the change names no Identifier, so it creates the entity).
2. Wait out CHANGE_SET_PREPARING + CHANGE_SET_APPLYING, then POST /ListEntities with {"Catalog": "AWSMarketplace", "EntityType": "OfferSet"} and read the created entity's EntityId from EntitySummaryList — it is `ent-<12 hex>`.
3. Feed that same id back into the per-type filter the model declares for it: POST /ListEntities with {"Catalog": "AWSMarketplace", "EntityType": "OfferSet", "EntityTypeFilters": {"OfferSetFilters": {"EntityId": {"ValueList": ["<that id>"]}}}}. Observe the request refused as a ValidationException against `^offerset-[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$`, not a page carrying the entity the previous call just reported.
4. Confirm the per-type field can never match: no value that satisfies the modelled pattern (e.g. "offerset-abc123") is an id any change set of this emulator mints, so OfferSetFilters.EntityId selects nothing for every record in the store.
5. Contrast the generic surface, which accepts the reported id: POST /ListEntities with {"Catalog": "AWSMarketplace", "EntityType": "OfferSet", "FilterList": [{"Name": "EntityId", "ValueList": ["<that id>"]}]} answers 200 with the entity — the same attribute, the same value, two different verdicts.
6. Contrast a sibling type, where the two surfaces agree: repeat steps 1-3 with Entity.Type "Offer@1.0" and EntityTypeFilters.OfferFilters.EntityId — the reported `ent-…` id is accepted and selects the entity, because OfferEntityIdFilterValueList carries no prefix in its pattern.
