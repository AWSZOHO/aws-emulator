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
//! RULE, the display metadata: a definition the service provides carries the service's OWN
//! label and the service's OWN sentence for it — both fixed text of this catalog — so every
//! projection of one reports a `DisplayName` a person reads (not the definition's internal
//! `CalculatedAttributeName`) and a `Description` saying what it computes. The fallback that
//! labels a definition by its own name belongs to a CREATE that supplied no `DisplayName`
//! ([`super::StoredCalculatedAttribute::from_request`]); a provided definition never falls
//! back to it, because the service has a label of its own for each one.
//!
//! WHAT THIS CATALOG IS, AND WHAT IT IS NOT. The service's own set is neither in the
//! Smithy model nor derivable from it, so the only thing that establishes an entry is an
//! observation of the service: an entry is in the table below only where that observation
//! states its name, its label AND its sentence, and it carries exactly that text (including
//! the one sentence the service writes without a full stop).
//!
//! The recorded listing is LONGER than this catalog, and the rest of it is deliberately
//! not here: neither the names of those entries nor their text are known in this
//! checkout, so seeding something plausible for them would answer a definition AWS does
//! not have — and refuse a create of a name AWS would accept. A recording of
//! `ListCalculatedAttributeDefinitions` for a fresh domain is what extends this table; the
//! shape of every entry here stays exactly as it is.
//!
//! Each entry aggregates one attribute of one object type the SERVICE itself names. The
//! asset entries aggregate the standard profile object type the service's own API names:
//! the predefined search key `_assetId` ([`super::PREDEFINED_SEARCH_KEYS`], as
//! `SearchProfiles$KeyName` lists them) identifies one asset, so the object type is
//! `_asset`. The two entries whose sentence describes a VOICE CALL aggregate the contact
//! centre's contact records, the object this service publishes an object type template for
//! (`CTR`, whose `SourceObject` is Connect's `ContactTraceRecord`,
//! [`super::object_type_templates`]), so the object type is that template's own identifier.
//! A definition's `AttributeDetails` names its attribute in the
//! `{ObjectTypeName.AttributeName}` form
//! (`smithy_query(query="doc", shape="AttributeDetails", member="Expression")`).
//!
//! The attribute each entry reads and the `Statistic` it aggregates it with are what the
//! entry's NAME states — `_assets_name_first_occurrence` is the first occurrence of the
//! asset's name, `_assets_price_average` averages its price, `_average_hold_time` averages
//! the contact record's hold time — and where the name states no attribute, the asset's
//! purchase date for the entries whose sentence describes one that way and the asset's own
//! identifier for the one that counts the objects.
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

/// The object type holding the contact centre's contact records, named by the identifier
/// this service publishes its template under (`CTR`, reading `ContactTraceRecord`).
const OBJECT_TYPE_CONTACT_RECORD: &str = "CTR";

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
/// `Statistic` totalling the attribute over the objects covered.
const SUM: &str = "SUM";

/// One catalog entry, as the table below states it.
struct StandardSpec {
    /// `CalculatedAttributeName`: the name every domain holds this definition under.
    name: &'static str,
    /// `DisplayName`: the service's own label for this definition, the text a listing or a
    /// read of it reports.
    display_name: &'static str,
    /// `Description`: the service's own sentence saying what this definition computes.
    description: &'static str,
    /// `Statistic`: the aggregation performed, one of the modelled values.
    statistic: &'static str,
    /// The object type the service names for this definition, aggregated over.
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

/// The service's own label and sentence for the definition `name`, or `None` for a name
/// the service provides no definition under.
pub fn standard_calculated_attribute_metadata(name: &str) -> Option<(&'static str, &'static str)> {
    STANDARD_CATALOG
        .iter()
        .find(|spec| spec.name == name)
        .map(|spec| (spec.display_name, spec.description))
}

/// One catalog entry as a stored definition: the same record type a created definition is
/// held in, so every reader serves a standard definition through exactly the projection
/// it serves a created one through.
fn stored(spec: &StandardSpec, now: SystemTime) -> StoredCalculatedAttribute {
    let qualified = format!("{}.{}", spec.object_type, spec.attribute);
    StoredCalculatedAttribute {
        name: spec.name.to_string(),
        // The service's own label and sentence, which is what a provided definition is
        // labelled and described with.
        display_name: spec.display_name.to_string(),
        description: Some(spec.description.to_string()),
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
/// Every entry here is one an observation of the service establishes, with the label and
/// the sentence that observation states for it, verbatim; see the module docs for why the
/// set is no longer than this and what would extend it.
const STANDARD_CATALOG: &[StandardSpec] = &[
    StandardSpec {
        name: "_asset_first_occurrence",
        display_name: "First asset purchased date",
        description: "Returns purchase date of the customer's first asset.",
        statistic: FIRST_OCCURRENCE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: ATTRIBUTE_PURCHASE_DATE,
    },
    StandardSpec {
        name: "_asset_last_occurrence",
        display_name: "Last asset purchased date",
        description: "Returns purchase date of the customer's last asset.",
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: ATTRIBUTE_PURCHASE_DATE,
    },
    StandardSpec {
        name: "_assets_count",
        display_name: "Count of assets",
        description: "Returns the count of assets for a customer.",
        statistic: COUNT,
        object_type: OBJECT_TYPE_ASSET,
        attribute: ATTRIBUTE_ASSET_ID,
    },
    StandardSpec {
        name: "_assets_name_first_occurrence",
        display_name: "First asset name",
        // The one sentence of the catalog the service writes without a full stop; the text
        // is the service's, so it is carried as observed rather than tidied up.
        description: "Returns name of the customer's first asset",
        statistic: FIRST_OCCURRENCE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: "Name",
    },
    StandardSpec {
        name: "_assets_name_last_occurrence",
        display_name: "Last asset name",
        description: "Returns name of the customer's last asset.",
        statistic: LAST_OCCURRENCE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: "Name",
    },
    StandardSpec {
        name: "_assets_price_average",
        display_name: "Average asset price",
        description: "Returns customer's average asset price.",
        statistic: AVERAGE,
        object_type: OBJECT_TYPE_ASSET,
        attribute: "Price",
    },
    StandardSpec {
        name: "_assets_price_sum",
        display_name: "Total asset price",
        description: "Returns customer's total asset price.",
        statistic: SUM,
        object_type: OBJECT_TYPE_ASSET,
        attribute: "Price",
    },
    StandardSpec {
        name: "_average_call_duration",
        display_name: "Customer's average call duration",
        description: "Returns customer's average call duration for voice calls.",
        statistic: AVERAGE,
        object_type: OBJECT_TYPE_CONTACT_RECORD,
        attribute: "CallDuration",
    },
    StandardSpec {
        name: "_average_hold_time",
        display_name: "Customer's average hold time",
        description: "Returns customer's average hold time for voice calls.",
        statistic: AVERAGE,
        object_type: OBJECT_TYPE_CONTACT_RECORD,
        attribute: "HoldTime",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry is named once, in name order — the order a listing walks the
    /// definitions in — and each names an object type the service names and a modelled
    /// statistic.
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
            assert!(
                [OBJECT_TYPE_ASSET, OBJECT_TYPE_CONTACT_RECORD].contains(&spec.object_type),
                "case {case:?}: expected an object type the service names, got {:?}",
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
        assert_eq!(
            standard_calculated_attribute_metadata("_leading_underscore"),
            None,
            "case \"a name the catalog does not hold\": the service has no label for it"
        );
    }

    /// RULE: every provided definition carries the service's own label and its own
    /// sentence, both within the bounds the listing item models for them, and neither is
    /// ever the definition's internal name or nothing. Asserted over the whole catalog, and
    /// on the text of each entry for the rows spelled out.
    #[test]
    fn a_seeded_definition_carries_the_label_and_sentence_the_service_states() {
        let now = SystemTime::now();
        let seeded = seeded_definitions(now);
        assert_eq!(
            seeded.len(),
            STANDARD_CATALOG.len(),
            "case \"seeded count\": expected one definition per catalog entry, got {}",
            seeded.len()
        );

        for spec in STANDARD_CATALOG {
            let case = spec.name;
            let definition = seeded
                .get(spec.name)
                .unwrap_or_else(|| panic!("case {case:?}: expected the definition seeded"));
            assert_eq!(
                definition.display_name, spec.display_name,
                "case {case:?}: expected the service's own label, got {:?}",
                definition.display_name
            );
            assert_eq!(
                definition.description.as_deref(),
                Some(spec.description),
                "case {case:?}: expected the service's own sentence, got {:?}",
                definition.description
            );
            assert_ne!(
                definition.display_name, spec.name,
                "case {case:?}: a provided definition is never labelled by its own name"
            );
            // `ListCalculatedAttributeDefinitionItem$DisplayName` is @length 1-255 and
            // `$Description` is @length 1-1000, so the catalog's text stays inside both.
            assert!(
                (1..=255).contains(&definition.display_name.chars().count()),
                "case {case:?}: expected a label of the modelled length, got {:?}",
                definition.display_name
            );
            assert!(
                (1..=1000).contains(&spec.description.chars().count()),
                "case {case:?}: expected a sentence of the modelled length, got {:?}",
                spec.description
            );
        }

        // The label and the sentence of each entry, spelled out: this is the service's own
        // fixed text, so a row here is the text itself, not a shape.
        for (name, label, sentence) in [
            (
                "_asset_last_occurrence",
                "Last asset purchased date",
                "Returns purchase date of the customer's last asset.",
            ),
            (
                "_assets_count",
                "Count of assets",
                "Returns the count of assets for a customer.",
            ),
            (
                "_assets_price_sum",
                "Total asset price",
                "Returns customer's total asset price.",
            ),
            (
                "_average_hold_time",
                "Customer's average hold time",
                "Returns customer's average hold time for voice calls.",
            ),
        ] {
            assert_eq!(
                standard_calculated_attribute_metadata(name),
                Some((label, sentence)),
                "case {name:?}: expected the service's own label and sentence, got {:?}",
                standard_calculated_attribute_metadata(name)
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
            ("_assets_price_sum", "{_asset.Price}", "SUM"),
            ("_assets_count", "{_asset.AssetId}", "COUNT"),
            (
                "_asset_first_occurrence",
                "{_asset.PurchaseDate}",
                "FIRST_OCCURRENCE",
            ),
            ("_average_call_duration", "{CTR.CallDuration}", "AVERAGE"),
            ("_average_hold_time", "{CTR.HoldTime}", "AVERAGE"),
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
