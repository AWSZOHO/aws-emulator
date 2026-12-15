// SPDX-License-Identifier: CC0-1.0

//! How a `TagFilters` entry SELECTS a resource of the tagged-resource index: by an EXACT
//! key and an EXACT value.
//!
//! THE RULE, from `GetResourcesInput$TagFilters`: the filters "restrict the output to only
//! those resources that have tags with the specified keys and, if included, the specified
//! values"; "if you specify more than one filter in a single request, the response returns
//! only those resources that satisfy all filters"; "if you specify a filter that contains
//! more than one value for a key, the response returns resources that match any of the
//! specified values for that key"; and "if you don't specify a value for a key, the response
//! returns all resources that are tagged with that key, with any or no value". A tag pair is
//! a pair of opaque strings, so "have tags with the specified keys … values" is string
//! EQUALITY: a value that differs from the resource's in case, in length, in surrounding
//! whitespace or in script is a DIFFERENT value and selects nothing of it, and so is a key
//! that differs that way.
//!
//! What this suite adds over its siblings — [`crate::sns_sdk_written_tags_reach_the_index`],
//! which pins that a tag an SDK client wrote is discovered, filtered and withdrawn, and
//! [`crate::sns_tagged_resource_index`], which pins the two APIs over one tag set — is the
//! MATCHING itself: an estate of resources whose values differ from one another only in the
//! ways a near-miss differs (case, a longer value with the same prefix, a strict prefix, a
//! trailing space, another script), read through every filter FORM the member admits (one
//! value, several values, no value at all, two filters AND-ed). A filter that matched by
//! prefix, case-insensitively or on trimmed text would answer every one of these the same,
//! and a client's tag inventory would report resources it was never asked about.
//!
//! The estate is Amazon SNS topics, created through an AWS SDK client over the in-process
//! callback into this emulator, so the tags are written the way a client writes them and the
//! index is read the way a client's paginator reads it.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The SDK client, the modelled tag and the PAGINATED index read this crate already owns, so
// a tag is written and the index is read exactly as the sibling suite writes and reads them.
use crate::sns_sdk_written_tags_reach_the_index::{index, sns, tag};
// The router carrying this API beside Amazon SNS over ONE engine, which is this crate's one
// copy of that arrangement.
use crate::sns_tagged_resource_index::emulator;

/// The key every topic of the estate carries its distinguishing value under.
const KEY: &str = "sim2real-exact-key";

/// A second key every topic carries a value of its own under, so a request can AND two
/// filters and a resource can be selected by one key after the other was taken off it.
const TIER: &str = "sim2real-exact-tier";

/// One topic of the estate: the case it stands for, its name, the value its create declares
/// under [`KEY`], and the one it declares under [`TIER`].
struct Topic {
    case: &'static str,
    name: &'static str,
    value: &'static str,
    tier: &'static str,
}

/// The estate: values that differ from one another ONLY in the ways a near-miss differs, so
/// a filter naming one of them has to pick out exactly its own resource.
const ESTATE: &[Topic] = &[
    Topic {
        case: "the value itself",
        name: "exact-match-lower",
        value: "prod",
        tier: "gold",
    },
    Topic {
        case: "the same letters upper-cased",
        name: "exact-match-upper",
        value: "PROD",
        tier: "silver",
    },
    Topic {
        case: "a longer value with the same prefix",
        name: "exact-match-longer",
        value: "production",
        tier: "bronze",
    },
    Topic {
        case: "the value with a trailing space",
        name: "exact-match-spaced",
        value: "prod ",
        tier: "tin",
    },
    Topic {
        case: "a value spelled in another script",
        name: "exact-match-script",
        value: "produção",
        tier: "zinc",
    },
];

/// One filter request: the case, the `TagFilters` entries, and the estate cases whose topics
/// it must select — all of them and no others.
struct Row {
    case: &'static str,
    filters: &'static [(&'static str, Option<&'static [&'static str]>)],
    selects: &'static [&'static str],
}

/// Every filter form the member admits, over the estate above.
const ROWS: &[Row] = &[
    Row {
        case: "one value, the one a topic carries",
        filters: &[(KEY, Some(&["prod"]))],
        selects: &["the value itself"],
    },
    Row {
        case: "the same letters upper-cased",
        filters: &[(KEY, Some(&["PROD"]))],
        selects: &["the same letters upper-cased"],
    },
    Row {
        case: "a longer value with the same prefix",
        filters: &[(KEY, Some(&["production"]))],
        selects: &["a longer value with the same prefix"],
    },
    Row {
        case: "the value with a trailing space",
        filters: &[(KEY, Some(&["prod "]))],
        selects: &["the value with a trailing space"],
    },
    Row {
        case: "a value spelled in another script",
        filters: &[(KEY, Some(&["produção"]))],
        selects: &["a value spelled in another script"],
    },
    Row {
        // A STRICT PREFIX of two of the values: a filter is not a prefix search.
        case: "a strict prefix of a value the estate carries",
        filters: &[(KEY, Some(&["pro"]))],
        selects: &[],
    },
    Row {
        case: "a value nothing in the estate carries",
        filters: &[(KEY, Some(&["prod-extra"]))],
        selects: &[],
    },
    Row {
        // "the response returns resources that match any of the specified values for that
        // key": the values of ONE filter are OR-ed.
        case: "several values, two of which are carried",
        filters: &[(KEY, Some(&["PROD", "produção", "staging"]))],
        selects: &[
            "the same letters upper-cased",
            "a value spelled in another script",
        ],
    },
    Row {
        // "If you don't specify a value for a key, the response returns all resources that
        // are tagged with that key, with any or no value."
        case: "the key with no value at all",
        filters: &[(KEY, None)],
        selects: &[
            "the value itself",
            "the same letters upper-cased",
            "a longer value with the same prefix",
            "the value with a trailing space",
            "a value spelled in another script",
        ],
    },
    Row {
        // The KEY is matched exactly too, so the same key cased differently names a key
        // nothing in the estate carries.
        case: "the key cased differently",
        filters: &[("SIM2REAL-EXACT-KEY", Some(&["prod"]))],
        selects: &[],
    },
    Row {
        case: "a key nothing carries, with a value that is carried",
        filters: &[("sim2real-exact-absent", Some(&["prod"]))],
        selects: &[],
    },
    Row {
        // "the response returns only those resources that satisfy all filters": two filters
        // one topic satisfies.
        case: "two filters one topic satisfies",
        filters: &[(KEY, Some(&["prod"])), (TIER, Some(&["gold"]))],
        selects: &["the value itself"],
    },
    Row {
        // The same two keys, with values no ONE topic carries together.
        case: "two filters no one topic satisfies",
        filters: &[(KEY, Some(&["prod"])), (TIER, Some(&["silver"]))],
        selects: &[],
    },
];

/// Create the estate through Amazon SNS's own API, with each topic's tags declared by its
/// create, and answer the ARN that service minted for each case.
async fn create_estate(router: &MultiServiceRouter) -> Vec<(&'static str, String)> {
    let client = sns(router);
    let mut arns = Vec::new();
    for topic in ESTATE {
        let created = client
            .create_topic()
            .name(topic.name)
            .tags(tag(KEY, topic.value))
            .tags(tag(TIER, topic.tier))
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {:?}: CreateTopic({}) {error:?}", topic.case, topic.name)
            });
        let arn = created
            .topic_arn()
            .unwrap_or_else(|| panic!("case {:?}: CreateTopic answered no TopicArn", topic.case))
            .to_string();
        arns.push((topic.case, arn));
    }
    arns
}

/// The `TagFilters` request one row names.
fn request(filters: &[(&str, Option<&[&str]>)]) -> Value {
    let entries: Vec<Value> = filters
        .iter()
        .map(|(key, values)| match values {
            Some(values) => json!({ "Key": key, "Values": values }),
            None => json!({ "Key": key }),
        })
        .collect();
    json!({ "TagFilters": entries })
}

/// The ARNs one row expects, by estate case.
fn expected(arns: &[(&'static str, String)], cases: &[&str]) -> BTreeSet<String> {
    cases
        .iter()
        .map(|case| {
            arns.iter()
                .find(|(known, _)| known == case)
                .unwrap_or_else(|| panic!("no topic of the estate stands for {case:?}"))
                .1
                .clone()
        })
        .collect()
}

/// The ARNs one PAGINATED read selects.
async fn selected(
    router: &MultiServiceRouter,
    case: &str,
    filters: &Value,
) -> BTreeSet<String> {
    index(router, case, filters).await.into_keys().collect()
}

/// THE MATCHING RULE: every filter form picks out exactly the resources whose own tag set
/// carries the named key with one of the named values, compared as written.
#[tokio::test]
async fn a_tag_filter_selects_by_an_exact_key_and_an_exact_value() {
    let router = emulator();
    let arns = create_estate(&router).await;

    for row in ROWS {
        let filters = request(row.filters);
        let got = selected(&router, row.case, &filters).await;
        let want = expected(&arns, row.selects);
        assert_eq!(
            got, want,
            "case {:?}: expected GetResources {filters} to select {want:?}, got {got:?}",
            row.case
        );
    }
}

/// The tag set each selected resource is reported with is the resource's WHOLE tag set, not
/// the pairs the filter named: the filter restricts which resources answer, not what each one
/// reports.
#[tokio::test]
async fn a_selected_resource_reports_its_whole_tag_set() {
    let router = emulator();
    let arns = create_estate(&router).await;

    for topic in ESTATE {
        let case = topic.case;
        let arn = expected(&arns, &[case]).into_iter().next().expect("one ARN");
        let filters = request(&[(KEY, Some(&[topic.value]))]);
        let reported = index(&router, case, &filters).await;
        let held = reported
            .get(&arn)
            .unwrap_or_else(|| panic!("case {case:?}: {arn} must be selected, got {reported:?}"));
        let want: std::collections::BTreeMap<String, String> = [
            (KEY.to_string(), topic.value.to_string()),
            (TIER.to_string(), topic.tier.to_string()),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            held, &want,
            "case {case:?}: expected {arn} to be reported with {want:?}, got {held:?}"
        );
    }
}

/// A key the OWNING service takes off leaves only the selections that named THAT key: the
/// resource stops being selected by it at once, goes on being selected by the key it still
/// carries, and the rest of the estate is untouched.
#[tokio::test]
async fn removing_one_key_leaves_only_the_selections_that_named_it() {
    let router = emulator();
    let arns = create_estate(&router).await;
    let client = sns(&router);

    for topic in ESTATE {
        let case = topic.case;
        let arn = expected(&arns, &[case]).into_iter().next().expect("one ARN");

        // Before: the value's own filter selects it.
        let own = request(&[(KEY, Some(&[topic.value]))]);
        let before = selected(&router, case, &own).await;
        assert!(
            before.contains(&arn),
            "case {case:?}: {arn} must be selected by its own value before the key is \
             removed, got {before:?}"
        );

        client
            .untag_resource()
            .resource_arn(&arn)
            .tag_keys(KEY)
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: UntagResource({arn}) {error:?}"));

        // After: no filter naming the removed key selects it — neither the one that did nor
        // the key alone.
        for (named, filters) in [
            ("its own value", own.clone()),
            ("the key with no value", request(&[(KEY, None)])),
        ] {
            let after = selected(&router, case, &filters).await;
            assert!(
                !after.contains(&arn),
                "case {case:?}: {arn} must leave the selection of {named} once {KEY} is \
                 removed, got {after:?}"
            );
        }

        // The key it still carries goes on selecting it, so the removal took one key and not
        // the resource's place in the index.
        let other = request(&[(TIER, Some(&[topic.tier]))]);
        let still = selected(&router, case, &other).await;
        assert!(
            still.contains(&arn),
            "case {case:?}: {arn} must still be selected by {TIER}={}, got {still:?}",
            topic.tier
        );
    }

    // And once every topic has lost that key, the filter that selected the whole estate
    // answers the modelled success with nothing selected.
    let emptied = selected(&router, "the whole estate untagged", &request(&[(KEY, None)])).await;
    assert!(
        emptied.is_empty(),
        "expected {KEY} to select nothing once every topic lost it, got {emptied:?}"
    );
}
