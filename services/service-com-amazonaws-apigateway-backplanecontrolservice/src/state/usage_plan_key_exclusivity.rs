// SPDX-License-Identifier: CC0-1.0

//! The ONE usage plan an API key is metered by on one API stage.
//!
//! A `UsagePlan` is "used to specify who can access associated API stages" and carries the
//! throttle and quota limits a request presenting one of its API keys is metered against.
//! Two plans that both meter one key on ONE `(apiId, stageName)` pair would leave the limits
//! a request of that key is counted against undefined, so an API key reaches an API stage
//! through at most one usage plan: a request that would give it a second plan on a stage it
//! already reaches is refused, and nothing is written.
//!
//! The question is the same wherever an association is written — `CreateUsagePlanKey` adds a
//! key to a plan, `UpdateUsagePlan` adds a stage to a plan that already meters keys, and a
//! row of an `ImportApiKeys` payload names the plans one key is to be metered by — so the
//! stages a plan meters ([`metered_api_stages`]), the lookup itself
//! ([`metered_elsewhere`]) and the sentence a caller is refused with
//! ([`usage_plan_cannot_be_added`]) live here once rather than three times.
//!
//! Nothing here writes: each function reads the plans a caller handed in and answers.

use super::*;

/// The `(apiId, stageName)` pair one `apiStages` entry names, or `None` for an entry that
/// names no stage at all.
///
/// Both halves are needed for an entry to address a stage — it names one stage OF one API —
/// so an entry missing either addresses nothing and the plan meters no stage through it.
pub fn api_stage_pair(entry: &ApiStage) -> Option<(String, String)> {
    match (entry.api_id.as_deref(), entry.stage.as_deref()) {
        (Some(api_id), Some(stage)) if !api_id.is_empty() && !stage.is_empty() => {
            Some((api_id.to_string(), stage.to_string()))
        }
        _ => None,
    }
}

/// Every API stage `plan`'s limits apply to, as the pairs its `apiStages` entries name.
pub fn metered_api_stages(plan: &UsagePlanEntry) -> BTreeSet<(String, String)> {
    plan.api_stages.iter().filter_map(api_stage_pair).collect()
}

/// One API stage an API key already reaches through a usage plan OTHER than the one a
/// request is writing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeteredElsewhere {
    /// The other plan that meters the key on that stage.
    pub usage_plan_id: String,
    /// The API key both plans would then meter on that stage.
    pub key_id: String,
    /// The API of the stage both plans would then meter the key on.
    pub api_id: String,
    /// The stage of that API.
    pub stage_name: String,
}

/// The first API stage in `stages` that one of `key_ids` already reaches through a plan
/// other than `usage_plan_id`, or `None` when the write leaves every key on one plan per
/// stage.
///
/// `stages` are the pairs the write would have those keys metered on — the target plan's own
/// `apiStages` when a key is added to it, the pair being added when a stage is added to a
/// plan that already meters keys — and the plans are read in id order, so the same state
/// answers with the same stage whichever request asked.
pub fn metered_elsewhere(
    usage_plans: &BTreeMap<String, UsagePlanEntry>,
    usage_plan_id: &str,
    key_ids: &BTreeSet<String>,
    stages: &BTreeSet<(String, String)>,
) -> Option<MeteredElsewhere> {
    usage_plans
        .iter()
        .filter(|(other_id, _)| other_id.as_str() != usage_plan_id)
        .find_map(|(other_id, other)| {
            let key_id = other.keys.keys().find(|key_id| key_ids.contains(*key_id))?;
            let (api_id, stage_name) = metered_api_stages(other)
                .into_iter()
                .find(|pair| stages.contains(pair))?;
            Some(MeteredElsewhere {
                usage_plan_id: other_id.clone(),
                key_id: key_id.clone(),
                api_id,
                stage_name,
            })
        })
}

/// How one refusal spells the API stage both usage plans would meter the key on.
///
/// Recorded behaviour, and it is not ONE spelling across the writes: a write that names the
/// stage the way an `apiStages` ENTRY is keyed — a key added to a plan, a row of an import
/// naming the plans a key is to be metered by — closes the sentence on `<apiId>:<stageName>`,
/// while the PATCH that adds a stage to a plan closes it on `<apiId>/<stageName>`. Each write
/// states the spelling its own refusal carries, so a caller parsing the trailing pair splits
/// it on the separator that operation really sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiStageSpelling {
    /// `<apiId>:<stageName>`, as an `apiStages` entry is addressed by
    /// ([`no_such_api_stage`]).
    Colon,
    /// `<apiId>/<stageName>`, the pair's other published spelling.
    Slash,
}

impl ApiStageSpelling {
    /// What stands between the API and its stage in this spelling.
    fn separator(self) -> char {
        match self {
            Self::Colon => ':',
            Self::Slash => '/',
        }
    }
}

/// The refusal for a write that would have one API key metered by two usage plans on ONE
/// API stage.
///
/// Fixed text around the values the request and the store supply: the API key — named by what
/// the write knows it by and never by its value, which is a secret — and the API stage both
/// plans would meter that key on, spelled as [`ApiStageSpelling`] says that write spells it.
///
/// `api_key` is the identifier the WRITE has for the key: the key id where the request names a
/// stored key, and the NAME a row declares where an import is creating the key that row
/// carries, because the id of a key the caller has not been told about yet names nothing it
/// could match its payload against. A write with no key of its own to name names none.
///
/// This is what every write that would break the invariant states, behind the plan that could
/// not be added ([`usage_plan_cannot_be_added`]): the plan the key would then be metered by
/// twice on that stage — the plan a create adds, the plan a row of an import names, and the
/// plan an update adds the stage to.
pub fn api_key_references_multiple_usage_plans(
    api_key: Option<&str>,
    api_id: &str,
    stage_name: &str,
    spelling: ApiStageSpelling,
) -> String {
    let key = api_key.map_or_else(String::new, |api_key| format!(" {api_key}"));
    let separator = spelling.separator();
    format!(
        "API Key{key} cannot reference multiple Usage Plans with the same API Stage: \
         {api_id}{separator}{stage_name}"
    )
}

/// The same refusal for a write that adds a USAGE PLAN to the key: the plan that cannot be
/// added, and then why ([`api_key_references_multiple_usage_plans`]).
///
/// This is the sentence EVERY write that would break the invariant states, because every one
/// of them is a write that would put the key in a second plan over one stage: the create of
/// the association, a row of an import that names the plans a key is to be metered by, and
/// the update that adds a stage to a plan the key is already in — which is the plan that
/// could then not be added for that stage.
pub fn usage_plan_cannot_be_added(
    usage_plan_id: &str,
    api_key: Option<&str>,
    api_id: &str,
    stage_name: &str,
    spelling: ApiStageSpelling,
) -> String {
    format!(
        "Usage Plan {usage_plan_id} cannot be added because {}",
        api_key_references_multiple_usage_plans(api_key, api_id, stage_name, spelling)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One plan metering `keys` over `stages`.
    fn plan(id: &str, stages: &[(&str, &str)], keys: &[&str]) -> UsagePlanEntry {
        UsagePlanEntry {
            id: id.to_string(),
            api_stages: stages
                .iter()
                .map(|(api_id, stage)| ApiStage {
                    api_id: Some((*api_id).to_string()),
                    stage: Some((*stage).to_string()),
                    throttle: None,
                })
                .collect(),
            keys: keys
                .iter()
                .map(|key_id| {
                    (
                        (*key_id).to_string(),
                        UsagePlanKeyEntry {
                            key_id: (*key_id).to_string(),
                            key_type: USAGE_PLAN_KEY_TYPE.to_string(),
                            sequence: 0,
                        },
                    )
                })
                .collect(),
            ..UsagePlanEntry::default()
        }
    }

    /// The account's plans, keyed by id.
    fn plans(entries: Vec<UsagePlanEntry>) -> BTreeMap<String, UsagePlanEntry> {
        entries
            .into_iter()
            .map(|entry| (entry.id.clone(), entry))
            .collect()
    }

    /// The pairs a write would meter the keys on.
    fn stages(pairs: &[(&str, &str)]) -> BTreeSet<(String, String)> {
        pairs
            .iter()
            .map(|(api_id, stage)| ((*api_id).to_string(), (*stage).to_string()))
            .collect()
    }

    /// One key id, as a write naming a single key hands them in.
    fn keys(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| (*id).to_string()).collect()
    }

    /// RULE: a key reaches one API stage through at most one usage plan, so a write is
    /// refused exactly when another plan already meters that key on a stage the write would
    /// meter it on.
    #[test]
    fn a_stage_one_key_already_reaches_through_another_plan_is_reported() {
        // Rows differ along what the OTHER plan holds: the same stage, the same api at
        // another stage, another api at the same stage name, several stages of which one
        // overlaps, no key at all, another key, and the target plan itself.
        let held = plans(vec![
            plan("other", &[("api-one", "blue")], &["key-one"]),
            plan("wider", &[("api-one", "red"), ("api-two", "blue")], &["key-two"]),
            plan("keyless", &[("api-one", "green")], &[]),
            plan("target", &[("api-one", "blue")], &["key-one"]),
        ]);
        // (case, the plan being written to, the keys it would meter, the stages it would
        // meter them on, the other plan the write is refused for)
        type Case = (
            &'static str,
            &'static str,
            &'static [&'static str],
            &'static [(&'static str, &'static str)],
            Option<&'static str>,
        );
        let cases: [Case; 7] = [
            (
                "a stage the key already reaches through another plan",
                "target",
                &["key-one"],
                &[("api-one", "blue")],
                Some("other"),
            ),
            (
                "another stage of the same api",
                "target",
                &["key-one"],
                &[("api-one", "red")],
                None,
            ),
            (
                "the same stage name on another api",
                "target",
                &["key-one"],
                &[("api-two", "blue")],
                None,
            ),
            (
                "one of several stages the other plan meters",
                "target",
                &["key-two"],
                &[("api-two", "blue")],
                Some("wider"),
            ),
            (
                "a key no other plan meters",
                "target",
                &["key-three"],
                &[("api-one", "blue")],
                None,
            ),
            (
                "a stage metered by a plan holding no key",
                "target",
                &["key-one"],
                &[("api-one", "green")],
                None,
            ),
            (
                "the plan being written to, read as another plan",
                "other",
                &["key-one"],
                &[("api-one", "blue")],
                Some("target"),
            ),
        ];
        for (case, plan_id, key_ids, pairs, expected) in cases {
            let found = metered_elsewhere(&held, plan_id, &keys(key_ids), &stages(pairs));
            let reported = found.as_ref().map(|found| found.usage_plan_id.as_str());
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }
    }

    /// RULE: the refusal names the plan the write would add, the key it would meter and the
    /// API stage both plans would then meter it on.
    #[test]
    fn the_refusal_names_the_plan_the_key_and_the_api_stage() {
        let held = plans(vec![plan("other", &[("api-one", "blue")], &["key-one"])]);
        let found = metered_elsewhere(
            &held,
            "target",
            &keys(&["key-one", "key-two"]),
            &stages(&[("api-one", "blue")]),
        )
        .expect("the stage is metered by another plan holding the key");
        assert_eq!(
            found.key_id, "key-one",
            "case the key the other plan meters: got {found:?}"
        );
        assert_eq!(
            usage_plan_cannot_be_added(
                "target",
                Some(&found.key_id),
                &found.api_id,
                &found.stage_name,
                ApiStageSpelling::Colon,
            ),
            "Usage Plan target cannot be added because API Key key-one cannot reference \
             multiple Usage Plans with the same API Stage: api-one:blue",
            "case the sentence a write adding a usage plan is refused with"
        );
        assert_eq!(
            api_key_references_multiple_usage_plans(
                None,
                &found.api_id,
                &found.stage_name,
                ApiStageSpelling::Colon,
            ),
            "API Key cannot reference multiple Usage Plans with the same API Stage: \
             api-one:blue",
            "case the sentence a write with no key of its own to name is refused with"
        );
    }

    /// RULE: the key is named by what the WRITE knows it by, and the conflicting API stage is
    /// spelled the way that write spells the pair.
    #[test]
    fn the_refusal_names_the_key_the_write_knows_and_spells_the_stage_that_write_spells() {
        // Rows differ along both variable parts of the sentence: how the key is named (an id,
        // a name a payload row declares, and a write with none to name) and which spelling of
        // the pair the write carries.
        type Row = (&'static str, Option<&'static str>, ApiStageSpelling, &'static str);
        let rows: [Row; 6] = [
            (
                "a key named by its id, the entry spelling",
                Some("bq6o0izdxf"),
                ApiStageSpelling::Colon,
                "Usage Plan plan-two cannot be added because API Key bq6o0izdxf cannot \
                 reference multiple Usage Plans with the same API Stage: api-one:live",
            ),
            (
                "a key named by its id, the path spelling",
                Some("bq6o0izdxf"),
                ApiStageSpelling::Slash,
                "Usage Plan plan-two cannot be added because API Key bq6o0izdxf cannot \
                 reference multiple Usage Plans with the same API Stage: api-one/live",
            ),
            (
                "a key named by the name a row declares, the entry spelling",
                Some("payroll-key"),
                ApiStageSpelling::Colon,
                "Usage Plan plan-two cannot be added because API Key payroll-key cannot \
                 reference multiple Usage Plans with the same API Stage: api-one:live",
            ),
            (
                "a key named by the name a row declares, the path spelling",
                Some("payroll-key"),
                ApiStageSpelling::Slash,
                "Usage Plan plan-two cannot be added because API Key payroll-key cannot \
                 reference multiple Usage Plans with the same API Stage: api-one/live",
            ),
            (
                "no key to name, the entry spelling",
                None,
                ApiStageSpelling::Colon,
                "Usage Plan plan-two cannot be added because API Key cannot reference \
                 multiple Usage Plans with the same API Stage: api-one:live",
            ),
            (
                "no key to name, the path spelling",
                None,
                ApiStageSpelling::Slash,
                "Usage Plan plan-two cannot be added because API Key cannot reference \
                 multiple Usage Plans with the same API Stage: api-one/live",
            ),
        ];
        for (case, api_key, spelling, expected) in rows {
            let actual = usage_plan_cannot_be_added("plan-two", api_key, "api-one", "live", spelling);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a plan meters the stages its entries NAME, and an entry missing either half
    /// names no stage.
    #[test]
    fn a_plan_meters_the_stages_its_entries_name() {
        let mut entry = plan("plan", &[("api-one", "blue"), ("api-one", "red")], &[]);
        entry.api_stages.push(ApiStage {
            api_id: Some("api-two".to_string()),
            stage: None,
            throttle: None,
        });
        entry.api_stages.push(ApiStage {
            api_id: None,
            stage: Some("blue".to_string()),
            throttle: None,
        });
        entry.api_stages.push(ApiStage {
            api_id: Some(String::new()),
            stage: Some(String::new()),
            throttle: None,
        });
        let metered = metered_api_stages(&entry);
        assert_eq!(
            metered,
            stages(&[("api-one", "blue"), ("api-one", "red")]),
            "case a plan whose entries name two stages and three nothings: got {metered:?}"
        );
    }
}
