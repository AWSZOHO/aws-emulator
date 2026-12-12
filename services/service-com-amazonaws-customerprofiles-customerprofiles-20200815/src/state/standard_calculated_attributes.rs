// SPDX-License-Identifier: CC0-1.0

//! The calculated attribute definitions the SERVICE provides in every domain: the
//! definitions `ListCalculatedAttributeDefinitions` reports beside the ones a caller
//! created, and `GetCalculatedAttributeDefinition` serves for one of them.
//!
//! RULE: a calculated attribute definition the SERVICE provides exists in a domain from
//! the moment the domain is created, so the definition readers report it without any
//! caller having created one. These definitions are not created by a caller, which is why
//! the catalog below is a constant of this crate and [`super::Domain::new`] seeds a new
//! domain's definition map from it: every domain holds the same set, under the same names,
//! and a caller discovers them exactly as it discovers its own.
//!
//! WHAT THIS CATALOG IS, AND WHAT IT IS NOT. The service's own set is neither in the
//! Smithy model nor derivable from it, so the only thing that establishes an entry is an
//! observation of the service. The catalog therefore carries ONLY the entries observed:
//! the names below are the ones a recorded `ListCalculatedAttributeDefinitions` of a fresh
//! domain is known to report, and `_asset_first_occurrence` is the one entry whose
//! `DisplayName` and `Description` that observation also states, so it is the one entry
//! that carries them. For every other entry the catalog has no label of the service's but
//! the definition's own name, which is what it is labelled with — the same rule a created
//! definition that supplied no `DisplayName` is labelled under
//! ([`super::StoredCalculatedAttribute::from_request`]) — and no sentence at all, because
//! `Description` is optional and inventing one would report a definition the service does
//! not describe that way.
//!
//! The recorded listing is LONGER than this catalog, and the rest of it is deliberately
//! not here: neither the names of those entries nor their text are known in this
//! checkout, so seeding something plausible for them would answer a definition AWS does
//! not have — and refuse a create of a name AWS would accept. A recording of
//! `ListCalculatedAttributeDefinitions` for a fresh domain is what extends this table; the
//! shape of every entry here stays exactly as it is.
//!
//! Each entry aggregates one attribute of one STANDARD profile object type, and the
//! standard object type is the one this service's own API names: the predefined search key
//! `_assetId` ([`super::PREDEFINED_SEARCH_KEYS`], as `SearchProfiles$KeyName` lists them)
//! identifies one asset, so the object type is `_asset` and a definition's
//! `AttributeDetails` names its attribute in the `{ObjectTypeName.AttributeName}` form
//! (`smithy_query(query="doc", shape="AttributeDetails", member="Expression")`). The
//! attribute each entry reads and the `Statistic` it aggregates it with are what the
//! entry's NAME states — `_assets_name_first_occurrence` is the first occurrence of the
//! asset's name, `_assets_price_average` averages its price — and where the name states no
//! attribute, the asset's purchase date for the entries the observed sentence describes
//! that way and the asset's own identifier for the one that counts the objects.
//!
//! A provided definition has no historical data to index, so it is `COMPLETED` from the
//! instant the domain exists ([`super::StoredCalculatedAttribute::status`]), and it
//! carries no tags of its own — the empty tag map every definition projection reports.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{AttributeDetails, AttributeItem};

use super::StoredCalculatedAttribute;

/// The standard profile object type holding a customer's assets, named by the predefined
/// search key `_assetId`.
const OBJECT_TYPE_ASSET: &str = "_asset";

/// The asset attribute the entries describing WHEN an asset was acquired read: the date the
/// asset was purchased, which is what the observed sentence of `_asset_first_occurrence`
/// states that definition returns.
const ATTRIBUTE_PURCHASE_DATE: &str = "PurchaseDate";

/// The asset's own identifier, read by the entry that COUNTS a customer's assets — one
/// object per asset, so counting the identifier counts the assets. The predefined search
/// key `_assetId` names the same identity.
const ATTRIBUTE_ASSET_ID: &str = "AssetId";

/// `Statistic` reporting the first of the objects covered.
const FIRST_OCCURRENCE: &str = "FIRST_OCCURRENCE";
/// `Statistic` reporting the most recent of the objects covered.
const LAST_OCCURRENCE: &str = "LAST_OCCURRENCE";
/// `Statistic` counting the objects covered.
const COUNT: &str = "COUNT";
/// `Statistic` averaging the attribute over the objects covered.
const AVERAGE: &str = "AVERAGE";

/// One catalog entry, as the table below states it.
struct StandardSpec {
    /// `CalculatedAttributeName`: the name every domain holds this definition under.
    name: &'static str,
    /// `DisplayName`, where the service's own label for this definition is known, and
    /// `None` where it is not — in which case the definition is labelled by its own name.
    display_name: Option<&'static str>,
    /// `Description`, where the service's own sentence for this definition is known, and
    /// `None` where it is not — in which case the definition reports none.
    description: Option<&'static str>,
    /// `Statistic`: the aggregation performed, one of the modelled values.
    statistic: &'static str,
    /// The standard profile object type aggregated over.
    object_type: &'static str,
    /// The attribute of that object type the aggregation reads.
    attribute: &'static str,
}

/// Every standard definition a new domain holds, keyed by `CalculatedAttributeName` —
/// the map [`super::Domain::new`] starts a domain's definitions from.
///
/// `now` is the instant the domain was created: a definition the service provides exists
/// from then on, has nothing to index, and so is ready at once.
pub fn seeded_definitions(now: SystemTime) -> BTreeMap<String, StoredCalculatedAttribute> {
    STANDARD_CATALOG
        .iter()
        .map(|spec| (spec.name.to_string(), stored(spec, now)))
        .collect()
}

/// Whether `name` is one of the definitions the service provides itself, rather than one
/// a caller created.
pub fn is_standard_calculated_attribute(name: &str) -> bool {
    STANDARD_CATALOG.iter().any(|spec| spec.name == name)
}

/// Every standard definition's `CalculatedAttributeName`, in catalog order.
pub fn standard_calculated_attribute_names() -> Vec<&'static str> {
    STANDARD_CATALOG.iter().map(|spec| spec.name).collect()
}

/// One catalog entry as a stored definition: the same record type a created definition is
/// held in, so every reader serves a standard definition through exactly the projection
/// it serves a created one through.
fn stored(spec: &StandardSpec, now: SystemTime) -> StoredCalculatedAttribute {
    let qualified = format!("{}.{}", spec.object_type, spec.attribute);
    StoredCalculatedAttribute {
        name: spec.name.to_string(),
        // Every definition carries a label, and the only label this catalog has for an
        // entry whose own is not known is the definition's name.
        display_name: spec.display_name.unwrap_or(spec.name).to_string(),
        description: spec.description.map(str::to_string),
        attribute_details: AttributeDetails {
            attributes: vec![AttributeItem {
                name: qualified.clone(),
            }],
            expression: format!("{{{qualified}}}"),
        },
        // The service publishes no conditions or filter for a standard definition, so both
        // are reported present-but-unconfigured, exactly as they are for a created
        // definition that configured none.
        conditions: None,
        filter: None,
        statistic: spec.statistic.to_string(),
        // `UseHistoricalData` is the choice a CREATE makes; a standard definition carries
        // none, so it is not reported.
        use_historical_data: None,
        tags: None,
        created_at: now,
        last_updated_at: now,
        // Nothing to index, so the definition is ready the instant the domain exists.
        indexed_at: now,
    }
}

/// The standard definitions, in `CalculatedAttributeName` order — the order a listing
/// walks them in, so one page's cursor resumes the next.
///
/// Every entry here is one an observation of the service establishes; see the module docs
/// for why the set is no longer than this and what would extend it.
const STANDARD_CATALOG: &[StandardSpec] = &[
    StandardSpec {
        name: "_asset_first_occurrence",
        // The one entry whose label and sentence the observed listing states.
        display_name: Some("First asset purchased date"),
        description: Some("Returns purchase date of the customer's first asset."),
        statistic: FIRST_OCCURRENCE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: ATTRIBUTE_PURCHASE_DATE,
    },
    StandardSpec {
        name: "_asset_last_occurrence",
        display_name: None,
        description: None,
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: ATTRIBUTE_PURCHASE_DATE,
    },
    StandardSpec {
        name: "_assets_count",
        display_name: None,
        description: None,
        statistic: COUNT,
        object_type: OBJECT_TYPE_ASSET,
        attribute: ATTRIBUTE_ASSET_ID,
    },
    StandardSpec {
        name: "_assets_name_first_occurrence",
        display_name: None,
        description: None,
        statistic: FIRST_OCCURRENCE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: "Name",
    },
    StandardSpec {
        name: "_assets_name_last_occurrence",
        display_name: None,
        description: None,
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: "Name",
    },
    StandardSpec {
        name: "_assets_price_average",
        display_name: None,
        description: None,
        statistic: AVERAGE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: "Price",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry is named once, in name order — the order a listing walks the
    /// definitions in — and each names a standard object type and a modelled statistic.
    #[test]
    fn the_catalog_is_ordered_and_names_each_definition_once() {
        let names = standard_calculated_attribute_names();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            names, sorted,
            "case \"catalog order\": expected each standard definition once, in name order, \
             got {names:?}"
        );

        for spec in STANDARD_CATALOG {
            let case = spec.name;
            assert!(
                crate::ops::types::STATISTIC_VALUES.contains(&spec.statistic),
                "case {case:?}: expected a modelled Statistic, got {:?}",
                spec.statistic
            );
            assert_eq!(
                spec.object_type, OBJECT_TYPE_ASSET,
                "case {case:?}: expected the standard object type the name states, got {:?}",
                spec.object_type
            );
            assert!(
                is_standard_calculated_attribute(spec.name),
                "case {case:?}: expected the catalog to resolve its own name"
            );
        }
        assert!(
            !is_standard_calculated_attribute("_leading_underscore"),
            "case \"a name the catalog does not hold\": a leading underscore is not the test"
        );
    }

    /// The seeded definitions carry exactly what the catalog states: the observed entry its
    /// own label and sentence, and every entry whose label is not known the definition's own
    /// name and NO sentence — nothing invented stands in for either.
    #[test]
    fn a_seeded_definition_carries_the_label_the_catalog_states() {
        let now = SystemTime::now();
        let seeded = seeded_definitions(now);
        assert_eq!(
            seeded.len(),
            STANDARD_CATALOG.len(),
            "case \"seeded count\": expected one definition per catalog entry, got {}",
            seeded.len()
        );

        let observed = seeded
            .get("_asset_first_occurrence")
            .expect("the observed entry is seeded");
        assert_eq!(
            (
                observed.display_name.as_str(),
                observed.description.as_deref()
            ),
            (
                "First asset purchased date",
                Some("Returns purchase date of the customer's first asset.")
            ),
            "case \"the observed entry\": expected the label and sentence it was observed \
             with, got {:?} {:?}",
            observed.display_name,
            observed.description
        );

        for spec in STANDARD_CATALOG
            .iter()
            .filter(|spec| spec.display_name.is_none())
        {
            let case = spec.name;
            let definition = seeded
                .get(spec.name)
                .unwrap_or_else(|| panic!("case {case:?}: expected the definition seeded"));
            assert_eq!(
                definition.display_name, spec.name,
                "case {case:?}: an entry with no known label is labelled by its own name, \
                 got {:?}",
                definition.display_name
            );
            assert_eq!(
                definition.description, None,
                "case {case:?}: an entry with no known sentence reports none, got {:?}",
                definition.description
            );
        }
    }

    /// A seeded definition is ready the instant the domain exists, reports the empty tag
    /// map, and names its attribute the way `AttributeDetails$Expression` states one — the
    /// attribute and the statistic its own name states.
    #[test]
    fn a_seeded_definition_is_ready_and_names_the_attribute_it_aggregates() {
        let now = SystemTime::now();
        let seeded = seeded_definitions(now);

        for spec in STANDARD_CATALOG {
            let case = spec.name;
            let definition = seeded
                .get(spec.name)
                .unwrap_or_else(|| panic!("case {case:?}: expected the definition seeded"));
            assert_eq!(
                definition.status(now),
                super::super::READINESS_COMPLETED,
                "case {case:?}: expected a standard definition ready at once, got {:?}",
                definition.status(now)
            );
            assert_eq!(
                definition.readiness(now).progress_percentage,
                Some(100),
                "case {case:?}: expected full readiness, got {:?}",
                definition.readiness(now)
            );
            assert_eq!(
                definition.reported_tags(),
                Some(std::collections::HashMap::new()),
                "case {case:?}: expected the empty tag map, got {:?}",
                definition.reported_tags()
            );
            let qualified = format!("{}.{}", spec.object_type, spec.attribute);
            assert_eq!(
                (
                    definition.attribute_details.expression.as_str(),
                    definition.attribute_details.attributes.len()
                ),
                (format!("{{{qualified}}}").as_str(), 1),
                "case {case:?}: expected the attribute named as the model states one, got {:?}",
                definition.attribute_details
            );
            assert_eq!(
                definition.statistic, spec.statistic,
                "case {case:?}: expected the statistic its name states, got {:?}",
                definition.statistic
            );
        }

        // The attribute each name states, spelled out: the name's own middle part is the
        // attribute the definition reads, and the aggregation is the one it ends with.
        for (name, expression, statistic) in [
            (
                "_assets_name_first_occurrence",
                "{_asset.Name}",
                "FIRST_OCCURRENCE",
            ),
            (
                "_assets_name_last_occurrence",
                "{_asset.Name}",
                "LAST_OCCURRENCE",
            ),
            ("_assets_price_average", "{_asset.Price}", "AVERAGE"),
            ("_assets_count", "{_asset.AssetId}", "COUNT"),
            (
                "_asset_first_occurrence",
                "{_asset.PurchaseDate}",
                "FIRST_OCCURRENCE",
            ),
        ] {
            let definition = seeded
                .get(name)
                .unwrap_or_else(|| panic!("case {name:?}: expected the definition seeded"));
            assert_eq!(
                (
                    definition.attribute_details.expression.as_str(),
                    definition.statistic.as_str()
                ),
                (expression, statistic),
                "case {name:?}: expected the attribute and aggregation its name states, got \
                 {:?} {:?}",
                definition.attribute_details.expression,
                definition.statistic
            );
        }
    }
}
