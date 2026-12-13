// SPDX-License-Identifier: CC0-1.0

//! The tag-mutability setting and its exclusion filters, over the wire, on every
//! operation whose request names that whole configuration.
//!
//! The rule under test: an `imageTagMutability` setting and an
//! `imageTagMutabilityExclusionFilters` list are ONE configuration, so each half requires
//! the other — the two `*_WITH_EXCLUSION` settings are defined by the tags they exclude
//! and so are refused without filters, the two plain settings have no exclusion to apply
//! and so are refused with them, and either refusal is `InvalidParameterException` naming
//! the filter list. The check is on the request alone, so it is decided before the
//! registry is consulted: a request carrying the illegal pair is refused for what it
//! carries even where the resource it names already exists.

use serde_json::{json, Value};

use crate::wire::{at, call, ok, REGISTRY_ID};

/// Every value `ImageTagMutability` admits, from the model's enum
/// (`smithy_query(query="shape", shape="ImageTagMutability")`): the whole catalog, so a
/// setting the rule never judges is visible as a gap.
const IMAGE_TAG_MUTABILITY: [&str; 4] = [
    "MUTABLE",
    "IMMUTABLE",
    "MUTABLE_WITH_EXCLUSION",
    "IMMUTABLE_WITH_EXCLUSION",
];

/// Whether `setting` is one of the settings defined by an exclusion — the two the model
/// spells with the `_WITH_EXCLUSION` suffix, which are exactly the ones a filter list
/// belongs to.
fn honours_exclusion(setting: &str) -> bool {
    setting == "MUTABLE_WITH_EXCLUSION" || setting == "IMMUTABLE_WITH_EXCLUSION"
}

/// The clause ECR words a refused parameter in: `Invalid parameter at '<parameter>' failed
/// to satisfy constraint: '<constraint>'`, spelled out here rather than imported so a
/// change of wording in the implementation fails this suite.
fn parameter_clause(constraint: &str) -> String {
    format!(
        "Invalid parameter at 'imageTagMutabilityExclusionFilters' failed to satisfy \
         constraint: '{constraint}'"
    )
}

/// The message the rule's two halves are refused with, or `None` where `filters` and
/// `setting` belong together and the request is accepted.
fn expected_message(setting: &str, filters: &[Value]) -> Option<String> {
    match (filters.is_empty(), honours_exclusion(setting)) {
        (false, false) => Some(parameter_clause(&format!(
            "ImageTagMutabilityExclusionFilters are not allowed when imageTagMutability \
             is set as {setting}"
        ))),
        (true, true) => Some(parameter_clause(&format!(
            "ImageTagMutabilityExclusionFilters can't be null when imageTagMutability is \
             set as {setting}"
        ))),
        _ => None,
    }
}

/// The filter-list rows the table pairs every setting with: none at all, the list's
/// minimum of one, and the maximum of five the model's `@length(1..5)` admits. `*` is the
/// only metacharacter `ImageTagMutabilityExclusionFilterValue`'s `^[0-9a-zA-Z._*-]{1,128}$`
/// admits.
fn filter_rows() -> Vec<(&'static str, Vec<Value>)> {
    vec![
        ("no filters", Vec::new()),
        (
            "one filter, the list's minimum",
            vec![json!({"filterType": "WILDCARD", "filter": "release-*"})],
        ),
        (
            "the five filters the list's maximum admits",
            vec![
                json!({"filterType": "WILDCARD", "filter": "dev-*"}),
                json!({"filterType": "WILDCARD", "filter": "test-*"}),
                json!({"filterType": "WILDCARD", "filter": "tmp"}),
                json!({"filterType": "WILDCARD", "filter": "a.b_c-*"}),
                json!({"filterType": "WILDCARD", "filter": "nightly"}),
            ],
        ),
    ]
}

/// `CreateRepositoryCreationTemplate` judges the pair before it writes anything: an
/// accepted create reports and stores the configuration, and a refused one leaves the
/// registry holding no template for the prefix at all.
#[tokio::test]
async fn a_template_create_requires_the_setting_and_its_filters_to_belong_together() {
    for setting in IMAGE_TAG_MUTABILITY {
        for (filter_case, filters) in filter_rows() {
            let case = format!("CreateRepositoryCreationTemplate: {setting} with {filter_case}");
            let router = crate::wire::emulator();
            let prefix = "team/app";
            let mut request = json!({
                "prefix": prefix,
                "appliedFor": ["CREATE_ON_PUSH"],
                "imageTagMutability": setting,
            });
            if !filters.is_empty() {
                request["imageTagMutabilityExclusionFilters"] = json!(filters);
            }

            let answer = call(&router, "CreateRepositoryCreationTemplate", &request).await;
            let listed = ok(
                &router,
                &case,
                "DescribeRepositoryCreationTemplates",
                &json!({}),
            )
            .await;

            match expected_message(setting, &filters) {
                Some(message) => {
                    assert_eq!(
                        answer.status, 400,
                        "case {case:?}: expected HTTP 400, got {} with {:?}",
                        answer.status, answer.body
                    );
                    assert_eq!(
                        answer.error_code(),
                        "InvalidParameterException",
                        "case {case:?}: expected InvalidParameterException, got {:?}",
                        answer.body
                    );
                    assert_eq!(
                        answer.message(),
                        message,
                        "case {case:?}: expected the message {message:?}, got {:?}",
                        answer.message()
                    );
                    // Nothing was written: a refused create leaves the prefix free.
                    assert_eq!(
                        listed["repositoryCreationTemplates"],
                        json!([]),
                        "case {case:?}: a refused create must store no template, got {:?}",
                        listed["repositoryCreationTemplates"]
                    );
                }
                None => {
                    assert_eq!(
                        answer.status, 200,
                        "case {case:?}: expected HTTP 200, got {} with {:?}",
                        answer.status, answer.body
                    );
                    let reported = at(&answer.body, "/repositoryCreationTemplate");
                    assert_eq!(
                        reported["imageTagMutability"],
                        json!(setting),
                        "case {case:?}: expected the setting {setting:?} reported, got {:?}",
                        reported["imageTagMutability"]
                    );
                    let expected_filters = if filters.is_empty() {
                        Value::Null
                    } else {
                        json!(filters)
                    };
                    assert_eq!(
                        at(&reported, "/imageTagMutabilityExclusionFilters"),
                        expected_filters,
                        "case {case:?}: expected the filters {expected_filters:?} reported, got {:?}",
                        at(&reported, "/imageTagMutabilityExclusionFilters")
                    );
                    // The answer is the stored record: the listing reports it unchanged.
                    assert_eq!(
                        listed["repositoryCreationTemplates"],
                        json!([reported]),
                        "case {case:?}: the registry must hold exactly that template, got {:?}",
                        listed["repositoryCreationTemplates"]
                    );
                    assert_eq!(
                        listed["registryId"].as_str(),
                        Some(REGISTRY_ID),
                        "case {case:?}: the listing must report this registry, got {:?}",
                        listed["registryId"]
                    );
                }
            }
        }
    }
}

/// The same rule on the two operations that write a REPOSITORY's tag-mutability
/// configuration: `CreateRepository`, which names it as the repository is created, and
/// `PutImageTagMutability`, which replaces it afterwards. The rows are the same table, so
/// the rule is one rule rather than one operation's wording.
#[tokio::test]
async fn a_repositorys_configuration_requires_the_setting_and_its_filters_to_belong_together() {
    for setting in IMAGE_TAG_MUTABILITY {
        for (filter_case, filters) in filter_rows() {
            let expected = expected_message(setting, &filters);

            // CreateRepository: the configuration the repository is born with.
            let create_case = format!("CreateRepository: {setting} with {filter_case}");
            let router = crate::wire::emulator();
            let mut create = json!({"repositoryName": "team/app", "imageTagMutability": setting});
            if !filters.is_empty() {
                create["imageTagMutabilityExclusionFilters"] = json!(filters);
            }
            let answer = call(&router, "CreateRepository", &create).await;
            assert_pair(&create_case, &answer, expected.as_deref());
            let described = call(
                &router,
                "DescribeRepositories",
                &json!({"repositoryNames": ["team/app"]}),
            )
            .await;
            if expected.is_some() {
                // A refused create leaves no repository behind, so the describe cannot
                // resolve the name.
                assert_eq!(
                    described.error_code(),
                    "RepositoryNotFoundException",
                    "case {create_case:?}: a refused create must store no repository, got {:?}",
                    described.body
                );
            } else {
                assert_eq!(
                    at(&described.body, "/repositories/0/imageTagMutability"),
                    json!(setting),
                    "case {create_case:?}: expected the stored setting {setting:?}, got {:?}",
                    at(&described.body, "/repositories/0/imageTagMutability")
                );
            }

            // PutImageTagMutability: the same pair, replacing the configuration of a
            // repository created with the plain default.
            let put_case = format!("PutImageTagMutability: {setting} with {filter_case}");
            let router = crate::wire::emulator();
            ok(
                &router,
                &put_case,
                "CreateRepository",
                &json!({"repositoryName": "team/app"}),
            )
            .await;
            let mut put = json!({"repositoryName": "team/app", "imageTagMutability": setting});
            if !filters.is_empty() {
                put["imageTagMutabilityExclusionFilters"] = json!(filters);
            }
            let answer = call(&router, "PutImageTagMutability", &put).await;
            assert_pair(&put_case, &answer, expected.as_deref());
            let stored = ok(
                &router,
                &put_case,
                "DescribeRepositories",
                &json!({"repositoryNames": ["team/app"]}),
            )
            .await;
            let expected_setting = if expected.is_some() {
                // A refused put changes nothing, so the created default still stands.
                json!("MUTABLE")
            } else {
                json!(setting)
            };
            assert_eq!(
                at(&stored, "/repositories/0/imageTagMutability"),
                expected_setting,
                "case {put_case:?}: expected {expected_setting:?} stored, got {:?}",
                at(&stored, "/repositories/0/imageTagMutability")
            );
        }
    }
}

/// A request carrying the illegal pair is refused for what it carries, not for the state
/// it would have collided with: the pair is judged before the prefix is looked up, so a
/// create for a prefix the registry ALREADY holds a template for still answers
/// `InvalidParameterException` rather than `TemplateAlreadyExistsException` — the code a
/// client dispatches on tells it the request is malformed, not that the template is
/// already provisioned. The rows differ in the illegal pair sent and in the setting the
/// existing template carries.
#[tokio::test]
async fn an_illegal_pair_is_refused_before_the_prefix_collision() {
    let cases: Vec<(&str, Value, Value)> = vec![
        (
            "filters beside the plain immutable setting",
            json!({"imageTagMutability": "IMMUTABLE"}),
            json!({
                "imageTagMutability": "IMMUTABLE",
                "imageTagMutabilityExclusionFilters": [
                    {"filterType": "WILDCARD", "filter": "latest"},
                ],
            }),
        ),
        (
            "filters beside the plain mutable setting",
            json!({
                "imageTagMutability": "MUTABLE_WITH_EXCLUSION",
                "imageTagMutabilityExclusionFilters": [
                    {"filterType": "WILDCARD", "filter": "keep-*"},
                ],
            }),
            json!({
                "imageTagMutability": "MUTABLE",
                "imageTagMutabilityExclusionFilters": [
                    {"filterType": "WILDCARD", "filter": "keep-*"},
                ],
            }),
        ),
        (
            "an exclusion setting with no filters",
            json!({"imageTagMutability": "MUTABLE"}),
            json!({"imageTagMutability": "IMMUTABLE_WITH_EXCLUSION"}),
        ),
        (
            "the other exclusion setting with no filters",
            json!({"imageTagMutability": "IMMUTABLE"}),
            json!({"imageTagMutability": "MUTABLE_WITH_EXCLUSION"}),
        ),
    ];

    for (case, existing, illegal) in cases {
        let router = crate::wire::emulator();
        let prefix = "team/app";
        let mut first = json!({"prefix": prefix, "appliedFor": ["CREATE_ON_PUSH"]});
        for (member, value) in existing.as_object().expect("a request is an object") {
            first[member] = value.clone();
        }
        let created = ok(&router, case, "CreateRepositoryCreationTemplate", &first).await;

        let mut second = json!({"prefix": prefix, "appliedFor": ["REPLICATION"]});
        for (member, value) in illegal.as_object().expect("a request is an object") {
            second[member] = value.clone();
        }
        let answer = call(&router, "CreateRepositoryCreationTemplate", &second).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "InvalidParameterException",
            "case {case:?}: the illegal pair must be refused before the prefix collision, got {:?}",
            answer.body
        );
        let filters: Vec<Value> = illegal["imageTagMutabilityExclusionFilters"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let setting = illegal["imageTagMutability"]
            .as_str()
            .expect("every row names a setting");
        let message = expected_message(setting, &filters)
            .unwrap_or_else(|| panic!("case {case:?}: the row must carry an illegal pair"));
        assert_eq!(
            answer.message(),
            message,
            "case {case:?}: expected the message {message:?}, got {:?}",
            answer.message()
        );

        // The refused create left the first template exactly as it was.
        let listed = ok(
            &router,
            case,
            "DescribeRepositoryCreationTemplates",
            &json!({}),
        )
        .await;
        assert_eq!(
            listed["repositoryCreationTemplates"],
            json!([created["repositoryCreationTemplate"]]),
            "case {case:?}: the registry must still hold exactly the first template, got {:?}",
            listed["repositoryCreationTemplates"]
        );
    }
}

/// One answer judged against the rule: refused with the clause `expected` names, or
/// accepted when the pair belongs together.
fn assert_pair(case: &str, answer: &crate::wire::Answer, expected: Option<&str>) {
    match expected {
        Some(message) => {
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                "InvalidParameterException",
                "case {case:?}: expected InvalidParameterException, got {:?}",
                answer.body
            );
            assert_eq!(
                answer.message(),
                message,
                "case {case:?}: expected the message {message:?}, got {:?}",
                answer.message()
            );
        }
        None => assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        ),
    }
}
