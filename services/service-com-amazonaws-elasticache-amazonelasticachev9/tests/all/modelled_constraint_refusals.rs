// SPDX-License-Identifier: CC0-1.0

//! The refusal a request that breaks a MODELLED input constraint is owed: the domain fault
//! ElastiCache calls it, in ElastiCache's own words.
//!
//! The rule under test: where a request violates a constraint this service's model declares
//! over an input member — the element count of a list, the length of a value inside one, the
//! value set of an enum — the answer is the fault class the operation MODELS for it (HTTP 400,
//! `awsQuery` code `InvalidParameterValue` for a value one member cannot hold,
//! `InvalidParameterCombination` where the remedy lies across two members) carrying the
//! sentence the service words for that fault, and never the generic constraint-violation
//! envelope under a validation code no operation of this service declares: a client catching
//! the modelled `InvalidParameterValueException` or `InvalidParameterCombinationException` has
//! to catch it.
//!
//! Where the service's own bound is not the per-member one the model states — the number of
//! resources an update-action call may name is a bound over its TWO id lists together — the
//! bound that is checked is the service's: trimming one list while filling the other does not
//! get a request past it. The FORM of each of those identifiers is the service's rule too, and
//! it is answered the same way: a call that RESOLVES an id to act on the resource it names
//! refuses an id no resource of this service could carry as the bad parameter value it is,
//! stating the identifier grammar rather than reporting one more resource it could not
//! process.
//!
//! The tables are inputs, not the one recorded request each row came from: the rows differ
//! along what the rule generalises over — which operation takes the member, which member it is,
//! which end of the bound the request misses, how far past it the request is, how the count is
//! split across the two members that share a bound, and the position a bad element arrives at —
//! and each bound is walked at its published edge as well as one past it, so a row that is
//! served tells the bound from the member.
//!
//! The expected sentences are written out here on purpose: a test that built them from the same
//! constant the service reads would pass whatever that constant said.

use crate::harness::{assert_refusal, params, Emulator};

/// The awsQuery error code ElastiCache names a bad parameter value with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The awsQuery error code ElastiCache names an incompatible — or incomplete — set of
/// parameters with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// AWS's refusal for an update-action call naming more resources than one call takes: fixed
/// text apart from the bound, which is the maximum each id list is modelled with.
const TOO_MANY_TARGETS: &str =
    "Too many replication group id/cache cluster id provided. Maximum 20 in total.";

/// AWS's refusal for a service-update status filter naming more statuses than the filter takes:
/// wholly fixed text.
const TOO_MANY_SERVICE_UPDATE_STATUSES: &str =
    "Too many values provided for service update status.";

/// AWS's refusal for the sibling update-action status filter.
const TOO_MANY_UPDATE_ACTION_STATUSES: &str = "Too many values provided for update action status.";

/// AWS's refusal for a `DataStorage` unit that is not the one the member takes.
const INVALID_DATA_STORAGE_UNIT: &str = "Invalid value for DataStorage unit. Must be GB.";

/// AWS's refusal for a catalogue read that names one service update AND filters on status.
const NAME_AND_STATUS_TOGETHER: &str =
    "Service update name and service update status cannot both be provided.";

/// AWS's refusal for a user-id list member that carries no user id.
const USER_ID_REQUIRED: &str = "User id is required.";

/// The grammar every identifier of this service satisfies, as the service states it after the
/// subject of the refusal.
const IDENTIFIER_FORM: &str = "Identifiers must begin with a letter; must contain only ASCII \
     letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive \
     hyphens.";

/// AWS's refusal for a membership change that names no user to add and none to remove.
const USER_IDENTIFIERS_REQUIRED: &str =
    "Please specify the list of user identifiers to be added or removed.";

/// The most resources one update-action call may name between its two id lists, which is the
/// maximum each list is modelled with (`smithy_query(query="operation",
/// operation="BatchApplyUpdateAction")`: `ReplicationGroupIds` and `CacheClusterIds` are both
/// `@length(min: 0, max: 20)`).
const MAX_TARGETS: usize = 20;

/// The statuses `ServiceUpdateStatus` holds and the most a filter may name, from the model
/// (`smithy_query(query="shape", shape="ServiceUpdateStatus,ServiceUpdateStatusList")`).
const SERVICE_UPDATE_STATUSES: &[&str] = &["available", "cancelled", "expired"];
const MAX_SERVICE_UPDATE_STATUSES: usize = 3;

/// The statuses `UpdateActionStatus` holds and the most a filter may name
/// (`smithy_query(query="shape", shape="UpdateActionStatus,UpdateActionStatusList")`).
const UPDATE_ACTION_STATUSES: &[&str] = &[
    "not-applied",
    "waiting-to-start",
    "in-progress",
    "stopping",
    "stopped",
    "complete",
    "scheduling",
    "scheduled",
    "not-applicable",
];
const MAX_UPDATE_ACTION_STATUSES: usize = 9;

/// The user the account holds without anybody creating one, which a `CreateUserGroup` for an
/// engine whose groups need it names.
const BUILT_IN_USER: &str = "default";

/// The form pairs naming `replication_groups` replication groups and `cache_clusters` cache
/// clusters as the targets of an update-action call.
fn target_pairs(replication_groups: usize, cache_clusters: usize) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for position in 1..=replication_groups {
        pairs.push((
            format!("ReplicationGroupIds.member.{position}"),
            format!("group-{position}"),
        ));
    }
    for position in 1..=cache_clusters {
        pairs.push((
            format!("CacheClusterIds.member.{position}"),
            format!("cluster-{position}"),
        ));
    }
    pairs
}

/// The form pairs naming `count` values at `member`, cycling `vocabulary` so every value is one
/// the member's enum holds and only the COUNT is what the row is about.
fn filter_pairs(member: &str, vocabulary: &[&str], count: usize) -> Vec<(String, String)> {
    (1..=count)
        .map(|position| {
            (
                format!("{member}.member.{position}"),
                vocabulary[(position - 1) % vocabulary.len()].to_string(),
            )
        })
        .collect()
}

/// One status filter under test: the operation that takes it, the member, the vocabulary its
/// enum holds, the most values the filter takes, the sentence a longer one is refused with, and
/// the pairs the request needs beside it for the refusal to be about the count.
struct FilterUnderTest {
    action: &'static str,
    member: &'static str,
    vocabulary: &'static [&'static str],
    bound: usize,
    sentence: &'static str,
    companion: &'static [(&'static str, &'static str)],
}

/// One user-id row: the case, the operation, the members the request carries, and the code and
/// sentence the refusal has to answer with.
struct UserIdRow {
    case: &'static str,
    action: &'static str,
    members: &'static [(&'static str, &'static str)],
    code: &'static str,
    sentence: &'static str,
}

/// A call naming more update-action targets than one call takes is refused as the combined
/// total it is, whichever operation takes the two lists and however the count is split between
/// them — and a call AT the bound is judged on everything else about it instead.
#[tokio::test]
async fn more_update_action_targets_than_one_call_takes_is_refused_on_the_combined_total() {
    let emulator = Emulator::new();

    // The axis: how the resources are split across the two members, and how far past the bound
    // the request is. A split that leaves each list within its own modelled maximum is the row
    // a per-member check would serve.
    let splits: &[(&str, usize, usize)] = &[
        ("one list one past the bound", MAX_TARGETS + 1, 0),
        ("the other list one past the bound", 0, MAX_TARGETS + 1),
        ("one past the bound across both lists", MAX_TARGETS - 9, 10),
        ("the bound in one list and one in the other", MAX_TARGETS, 1),
        ("twice the bound in one list", MAX_TARGETS * 2, 0),
        ("twice the bound across both lists", MAX_TARGETS, MAX_TARGETS),
    ];
    // Every operation that takes the two id lists. `ServiceUpdateName` is required of the two
    // batch calls, so each row names one; the update it names is never read, because the count
    // is refused first.
    let actions: &[(&str, &[(&str, &str)])] = &[
        (
            "BatchApplyUpdateAction",
            &[("ServiceUpdateName", "an-update-this-row-does-not-read")],
        ),
        (
            "BatchStopUpdateAction",
            &[("ServiceUpdateName", "an-update-this-row-does-not-read")],
        ),
        ("DescribeUpdateActions", &[]),
    ];

    for (action, companion) in actions {
        for (split, replication_groups, cache_clusters) in splits {
            let mut pairs = params(companion);
            pairs.extend(target_pairs(*replication_groups, *cache_clusters));
            let refused = emulator.call(action, &pairs).await;
            assert_refusal(
                &format!("{action} with {split} ({replication_groups} + {cache_clusters})"),
                &refused,
                400,
                INVALID_PARAMETER_VALUE,
                TOO_MANY_TARGETS,
            );
        }
    }

    // AT the bound the count is not what the request is refused on: the two batch calls go on to
    // resolve the service update they name, which the published catalogue does not hold, and
    // the report serves the filter.
    let at_the_bound: &[(&str, usize, usize)] = &[
        ("the whole bound in one list", MAX_TARGETS, 0),
        ("the whole bound in the other list", 0, MAX_TARGETS),
        ("the bound split across both lists", MAX_TARGETS / 2, MAX_TARGETS / 2),
    ];
    for (split, replication_groups, cache_clusters) in at_the_bound {
        for (action, companion) in actions {
            let mut pairs = params(companion);
            pairs.extend(target_pairs(*replication_groups, *cache_clusters));
            let reply = emulator.call(action, &pairs).await;
            let case = format!("{action} with {split}");
            if *action == "DescribeUpdateActions" {
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: a filter at the bound must be served, got {} {}",
                    reply.status, reply.body
                );
            } else {
                assert_eq!(
                    (reply.status, reply.error_code()),
                    (404, "ServiceUpdateNotFoundFault"),
                    "case {case:?}: a call at the bound must be judged on the update it names, \
                     got {} {}",
                    reply.status,
                    reply.body
                );
            }
        }
    }
}

/// An update-action target that could name no resource of this service is refused as the bad
/// parameter value it is, in the words the service states that member's identifier rule in —
/// before the service update the call names is resolved.
#[tokio::test]
async fn an_update_action_target_outside_the_identifier_form_is_refused_as_a_bad_parameter_value()
{
    let emulator = Emulator::new();

    // The axis: how the identifier misses the form every identifier of this service shares.
    let malformed = [
        ("an id beginning with a digit", "9group"),
        ("an id ending in a hyphen", "group-"),
        ("an id with two consecutive hyphens", "gro--up"),
        ("an id carrying a character the form excludes", "group_one"),
        ("nothing at all", ""),
    ];
    // The two calls that RESOLVE each id to act on the resource it names, and the two members
    // they take them in — each with the subject the service states that member's rule with.
    let members = [
        (
            "ReplicationGroupIds",
            "Replication Group ID specified is not a valid identifier.",
        ),
        (
            "CacheClusterIds",
            "Cache Cluster ID specified is not a valid identifier.",
        ),
    ];

    for action in ["BatchApplyUpdateAction", "BatchStopUpdateAction"] {
        for (member, lead_in) in members {
            for (misses, id) in malformed {
                // Behind a well-formed id, so the refusal is about the value rather than about
                // the member carrying anything at all.
                let pairs = params(&[
                    ("ServiceUpdateName", "an-update-this-row-does-not-read"),
                    (&format!("{member}.member.1"), "a-real-looking-id"),
                    (&format!("{member}.member.2"), id),
                ]);
                let refused = emulator.call(action, &pairs).await;
                assert_refusal(
                    &format!("{action} {member} with {misses}"),
                    &refused,
                    400,
                    INVALID_PARAMETER_VALUE,
                    &format!("{lead_in} {IDENTIFIER_FORM}"),
                );
            }
        }
    }

    // Ids the form admits get past the rule: the call goes on to resolve the service update it
    // names, which the published catalogue does not hold.
    for action in ["BatchApplyUpdateAction", "BatchStopUpdateAction"] {
        let pairs = params(&[
            ("ServiceUpdateName", "an-update-this-row-does-not-read"),
            ("ReplicationGroupIds.member.1", "a-real-looking-id"),
            ("CacheClusterIds.member.1", "another-real-looking-id"),
        ]);
        let reply = emulator.call(action, &pairs).await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (404, "ServiceUpdateNotFoundFault"),
            "case {action} with ids the form admits: must be judged on the update it names, got \
             {} {}",
            reply.status,
            reply.body
        );
    }
}

/// A status filter naming more statuses than it takes is refused with the sentence the service
/// words for THAT filter, and a filter at the bound is served.
#[tokio::test]
async fn a_status_filter_past_its_bound_is_refused_with_the_services_own_sentence() {
    let emulator = Emulator::new();

    // The axis: which filter, which operation takes it, and the bound its own model states.
    // `UpdateActionStatus` is only served together with the update it narrows, so a row about
    // its COUNT names one.
    let filters: &[FilterUnderTest] = &[
        FilterUnderTest {
            action: "DescribeServiceUpdates",
            member: "ServiceUpdateStatus",
            vocabulary: SERVICE_UPDATE_STATUSES,
            bound: MAX_SERVICE_UPDATE_STATUSES,
            sentence: TOO_MANY_SERVICE_UPDATE_STATUSES,
            companion: &[],
        },
        FilterUnderTest {
            action: "DescribeUpdateActions",
            member: "ServiceUpdateStatus",
            vocabulary: SERVICE_UPDATE_STATUSES,
            bound: MAX_SERVICE_UPDATE_STATUSES,
            sentence: TOO_MANY_SERVICE_UPDATE_STATUSES,
            companion: &[],
        },
        FilterUnderTest {
            action: "DescribeUpdateActions",
            member: "UpdateActionStatus",
            vocabulary: UPDATE_ACTION_STATUSES,
            bound: MAX_UPDATE_ACTION_STATUSES,
            sentence: TOO_MANY_UPDATE_ACTION_STATUSES,
            companion: &[("ServiceUpdateName", "an-update-this-row-does-not-read")],
        },
    ];

    for filter in filters {
        let FilterUnderTest {
            action,
            member,
            vocabulary,
            bound,
            sentence,
            companion,
        } = filter;
        // One past the bound, and far past it: the count is what is refused, not how far past.
        for count in [bound + 1, bound * 2] {
            let mut pairs = params(companion);
            pairs.extend(filter_pairs(member, vocabulary, count));
            let refused = emulator.call(action, &pairs).await;
            assert_refusal(
                &format!("{action} naming {count} {member} values"),
                &refused,
                400,
                INVALID_PARAMETER_VALUE,
                sentence,
            );
        }

        // At the bound, and one inside it: the same member, served.
        for count in [*bound, bound - 1] {
            let mut pairs = params(companion);
            pairs.extend(filter_pairs(member, vocabulary, count));
            let served = emulator.call(action, &pairs).await;
            assert_eq!(
                served.status,
                200,
                "case {action} naming {count} {member} values: must be served, got {} {}",
                served.status,
                served.body
            );
        }
    }
}

/// Naming ONE service update and filtering the catalogue by status at once is refused as the
/// incompatible pair it is — ahead of anything about the statuses themselves.
#[tokio::test]
async fn a_service_update_name_and_a_status_filter_together_are_refused_on_the_combination() {
    let emulator = Emulator::new();

    // The axis: what the status filter holds beside the name — one value, the whole bound, more
    // values than the filter takes, and a value outside the enum. None of it changes the
    // answer, because the rule is about which parameters the request carries.
    let statuses: &[(&str, usize)] = &[
        ("one status inside the enum", 1),
        ("as many statuses as the filter takes", MAX_SERVICE_UPDATE_STATUSES),
        ("more statuses than the filter takes", MAX_SERVICE_UPDATE_STATUSES + 1),
    ];
    for (case, count) in statuses {
        let mut pairs = params(&[("ServiceUpdateName", "an-update-this-row-does-not-read")]);
        pairs.extend(filter_pairs(
            "ServiceUpdateStatus",
            SERVICE_UPDATE_STATUSES,
            *count,
        ));
        let refused = emulator.call("DescribeServiceUpdates", &pairs).await;
        assert_refusal(
            case,
            &refused,
            400,
            INVALID_PARAMETER_COMBINATION,
            NAME_AND_STATUS_TOGETHER,
        );
    }
    let outside = emulator
        .call(
            "DescribeServiceUpdates",
            &params(&[
                ("ServiceUpdateName", "an-update-this-row-does-not-read"),
                ("ServiceUpdateStatus.member.1", "notarealstatus"),
            ]),
        )
        .await;
    assert_refusal(
        "a status outside the enum beside the name",
        &outside,
        400,
        INVALID_PARAMETER_COMBINATION,
        NAME_AND_STATUS_TOGETHER,
    );

    // Either parameter ALONE is served: the name is resolved against the published catalogue,
    // and the filter narrows it.
    let named = emulator
        .call(
            "DescribeServiceUpdates",
            &params(&[("ServiceUpdateName", "an-update-the-catalogue-does-not-hold")]),
        )
        .await;
    assert_eq!(
        (named.status, named.error_code()),
        (404, "ServiceUpdateNotFoundFault"),
        "case the name alone: must be resolved against the catalogue, got {} {}",
        named.status,
        named.body
    );
    let filtered = emulator
        .call(
            "DescribeServiceUpdates",
            &params(&[("ServiceUpdateStatus.member.1", SERVICE_UPDATE_STATUSES[0])]),
        )
        .await;
    assert_eq!(
        filtered.status, 200,
        "case the filter alone: must be served, got {} {}",
        filtered.status, filtered.body
    );
}

/// A `DataStorage` unit outside the one value the member takes is refused as the bad parameter
/// value it is, at every operation that stores a usage limit — and the unit it does take is
/// served.
#[tokio::test]
async fn a_data_storage_unit_outside_the_member_s_enum_is_refused_as_a_bad_parameter_value() {
    let emulator = Emulator::new();

    // The axis: how the unit misses the single value `DataStorageUnit` holds.
    let outside = [
        ("another unit of storage", "TB"),
        ("the unit in the wrong case", "gb"),
        ("a word no vocabulary holds", "notaunit"),
        ("nothing at all", ""),
    ];
    // Both operations that take `CacheUsageLimits`. The sentence belongs to the MEMBER, so both
    // answer the same one; neither row's cache exists, because the value is refused before a
    // handler reads the request.
    let actions = ["CreateServerlessCache", "ModifyServerlessCache"];

    for action in actions {
        for (misses, unit) in outside {
            let mut pairs = params(&[
                ("ServerlessCacheName", "unit-cache"),
                ("CacheUsageLimits.DataStorage.Unit", unit),
                ("CacheUsageLimits.DataStorage.Maximum", "10"),
            ]);
            if action == "CreateServerlessCache" {
                pairs.extend(params(&[("Engine", "redis")]));
            }
            let refused = emulator.call(action, &pairs).await;
            assert_refusal(
                &format!("{action} with {misses}"),
                &refused,
                400,
                INVALID_PARAMETER_VALUE,
                INVALID_DATA_STORAGE_UNIT,
            );
        }
    }

    // The one unit the member takes is served, so the rule is about the value rather than about
    // naming a storage limit at all.
    let created = emulator
        .call(
            "CreateServerlessCache",
            &params(&[
                ("ServerlessCacheName", "unit-cache"),
                ("Engine", "redis"),
                ("CacheUsageLimits.DataStorage.Unit", "GB"),
                ("CacheUsageLimits.DataStorage.Maximum", "10"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case the unit the member takes: must be served, got {} {}",
        created.status, created.body
    );
}

/// A user-id list that carries no user id is refused as the service words it: the bad parameter
/// value for a member that names no id, and the combination across the two members a membership
/// change names ids in.
#[tokio::test]
async fn a_user_id_list_that_names_no_id_is_refused_as_the_service_words_it() {
    let emulator = Emulator::new();

    // The axis: which member carries no id, whether it is one ELEMENT that is empty or the whole
    // LIST, the position an empty element arrives at, and the operation that takes the member.
    let rows: &[UserIdRow] = &[
        UserIdRow {
            case: "a create whose only user id is empty",
            action: "CreateUserGroup",
            members: &[("UserIds.member.1", "")],
            code: INVALID_PARAMETER_VALUE,
            sentence: USER_ID_REQUIRED,
        },
        UserIdRow {
            case: "a create with an empty user id behind a real one",
            action: "CreateUserGroup",
            members: &[("UserIds.member.1", BUILT_IN_USER), ("UserIds.member.2", "")],
            code: INVALID_PARAMETER_VALUE,
            sentence: USER_ID_REQUIRED,
        },
        UserIdRow {
            case: "a create with an empty user id ahead of a real one",
            action: "CreateUserGroup",
            members: &[("UserIds.member.1", ""), ("UserIds.member.2", BUILT_IN_USER)],
            code: INVALID_PARAMETER_VALUE,
            sentence: USER_ID_REQUIRED,
        },
        UserIdRow {
            case: "a create whose user id list is empty",
            action: "CreateUserGroup",
            members: &[("UserIds", "")],
            code: INVALID_PARAMETER_VALUE,
            sentence: USER_ID_REQUIRED,
        },
        UserIdRow {
            case: "a change with an empty id to add",
            action: "ModifyUserGroup",
            members: &[("UserIdsToAdd.member.1", "")],
            code: INVALID_PARAMETER_VALUE,
            sentence: USER_ID_REQUIRED,
        },
        UserIdRow {
            case: "a change with an empty id to remove behind a real one",
            action: "ModifyUserGroup",
            members: &[
                ("UserIdsToRemove.member.1", BUILT_IN_USER),
                ("UserIdsToRemove.member.2", ""),
            ],
            code: INVALID_PARAMETER_VALUE,
            sentence: USER_ID_REQUIRED,
        },
        UserIdRow {
            case: "a change whose list of ids to remove is empty",
            action: "ModifyUserGroup",
            members: &[("UserIdsToRemove", "")],
            code: INVALID_PARAMETER_COMBINATION,
            sentence: USER_IDENTIFIERS_REQUIRED,
        },
        UserIdRow {
            case: "a change whose list of ids to add is empty",
            action: "ModifyUserGroup",
            members: &[("UserIdsToAdd", "")],
            code: INVALID_PARAMETER_COMBINATION,
            sentence: USER_IDENTIFIERS_REQUIRED,
        },
        UserIdRow {
            case: "a change whose two lists are both empty",
            action: "ModifyUserGroup",
            members: &[("UserIdsToAdd", ""), ("UserIdsToRemove", "")],
            code: INVALID_PARAMETER_COMBINATION,
            sentence: USER_IDENTIFIERS_REQUIRED,
        },
        UserIdRow {
            case: "a change that names neither list at all",
            action: "ModifyUserGroup",
            members: &[],
            code: INVALID_PARAMETER_COMBINATION,
            sentence: USER_IDENTIFIERS_REQUIRED,
        },
    ];

    for row in rows {
        let mut pairs = params(&[("UserGroupId", "id-list-group")]);
        if row.action == "CreateUserGroup" {
            pairs.extend(params(&[("Engine", "redis")]));
        }
        pairs.extend(params(row.members));
        let refused = emulator.call(row.action, &pairs).await;
        assert_refusal(row.case, &refused, 400, row.code, row.sentence);
    }

    // A list that DOES name an id gets past the rule and is judged on what it names: the create
    // stores the group, and the change is answered on the group it addresses.
    let created = emulator
        .call(
            "CreateUserGroup",
            &params(&[
                ("UserGroupId", "id-list-group"),
                ("Engine", "redis"),
                ("UserIds.member.1", BUILT_IN_USER),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case a create naming one user id: must be served, got {} {}",
        created.status, created.body
    );
    let unresolved = emulator
        .call(
            "ModifyUserGroup",
            &params(&[
                ("UserGroupId", "no-such-group"),
                ("UserIdsToAdd.member.1", BUILT_IN_USER),
            ]),
        )
        .await;
    assert_eq!(
        (unresolved.status, unresolved.error_code()),
        (404, "UserGroupNotFound"),
        "case a change naming one user id: must be judged on the group it addresses, got {} {}",
        unresolved.status,
        unresolved.body
    );
}
