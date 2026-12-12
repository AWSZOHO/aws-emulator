// SPDX-License-Identifier: CC0-1.0

//! WHERE a custom domain name's routing rules live — this service's own store, or the store
//! of the API Gateway control plane that created the domain name.
//!
//! A custom domain name is ONE resource of the account. API Gateway has two control planes
//! over it — the older one that owns REST APIs (`apigateway:CreateDomainName`, `POST
//! /domainnames`) and this one (`CreateDomainName`, `POST /v2/domainnames`) — and a name
//! created through either is the account's one custom domain name of that name, served on one
//! endpoint. The `RoutingRule` collection of a domain name is modelled ONLY on this service
//! (`/v2/domainnames/{DomainName}/routingrules`), so the rules of a domain name the other plane
//! created can be written nowhere else: "does the account hold the domain name this path
//! addresses" is therefore a question asked of EVERY store those records live in, and the name
//! resolves when either holds it.
//!
//! A rule is a record OF the domain name it was created against, so it lives WITH that record:
//! this service's own rules sit inside its [`DomainName`] and the rules of a domain name the
//! REST plane holds sit inside that plane's own record
//! (`::service_com_amazonaws_apigateway_backplanecontrolservice::state::custom_domain_routing_rules`).
//! One home per domain name, so a deleted domain name takes its rules with it and no second
//! copy of a rule can go stale.
//!
//! [`RoutingRuleHome`] is what the operations are written against: each resolves the domain
//! name its path names, and then applies its one reading to the collection it found, whichever
//! store that collection came out of. A name BOTH planes hold resolves to this service's own
//! record — the store the handler is in — and only a name neither holds is the missing resource
//! `NotFoundException` reports.
//!
//! Another service's store is reached through its own `state` accessor on the SHARED engine,
//! the way [`super::rest_endpoint`] reads the store that owns REST APIs, and under the same
//! lock order: a handler releases this service's store lock BEFORE it asks here, so nothing
//! holds one store while taking another.

use super::*;

use ::service_com_amazonaws_apigateway_backplanecontrolservice::state as rest;

/// The routing-rule collection of ONE custom domain name of the account, and the minting of
/// another id within it.
///
/// Implemented by the record that HOLDS such a collection in either control plane's store, so
/// a routing-rule operation states its reading once and applies it to whichever home the name
/// it addresses resolved to.
pub trait RoutingRuleHome {
    /// The rules this domain name holds, keyed by `RoutingRuleId`.
    fn routing_rules(&self) -> &BTreeMap<String, RoutingRule>;

    /// The same collection, for a writer.
    fn routing_rules_mut(&mut self) -> &mut BTreeMap<String, RoutingRule>;

    /// Mint a fresh `RoutingRuleId` for this domain name: never one it already minted, and
    /// never one another domain name minted either.
    fn mint_routing_rule_id(&mut self) -> String;
}

impl RoutingRuleHome for DomainName {
    fn routing_rules(&self) -> &BTreeMap<String, RoutingRule> {
        &self.routing_rules
    }

    fn routing_rules_mut(&mut self) -> &mut BTreeMap<String, RoutingRule> {
        &mut self.routing_rules
    }

    fn mint_routing_rule_id(&mut self) -> String {
        DomainName::mint_routing_rule_id(self)
    }
}

/// The routing rules of a custom domain name the REST control plane holds, read into this
/// service's own records for as long as one operation runs on them.
///
/// Held BY VALUE rather than as a borrow of the other store, because the two stores hold a
/// rule in their own record forms: the entries are read in when the collection is taken and
/// written back when the operation that was applied to them is done, inside the one lock, so a
/// reader of the other store never sees a half-applied write.
pub struct RestPlaneRoutingRules {
    /// The scope the ids of this domain name's rules are minted within: the id the REST plane
    /// assigned the record where it has one (a private custom domain name is identified by it),
    /// and the domain name itself otherwise — one scope per domain name either way, which is
    /// all the minting needs.
    id_scope: String,
    /// What the domain name's rule ids have been drawn from so far.
    id_seed: u64,
    rules: BTreeMap<String, RoutingRule>,
}

impl RoutingRuleHome for RestPlaneRoutingRules {
    fn routing_rules(&self) -> &BTreeMap<String, RoutingRule> {
        &self.rules
    }

    fn routing_rules_mut(&mut self) -> &mut BTreeMap<String, RoutingRule> {
        &mut self.rules
    }

    fn mint_routing_rule_id(&mut self) -> String {
        self.id_seed = self.id_seed.wrapping_add(1);
        mint_id(IdKind::RoutingRule, &self.id_scope, self.id_seed)
    }
}

/// Apply `operation` to the routing rules of the custom domain name the REST control plane
/// holds under `domain_name` (and `domain_name_id`, for a record identified by one), or answer
/// `None` when that plane holds no such domain name — which is also the answer where it cannot
/// be asked at all, since an engine carrying no store of that service holds no domain name
/// either.
///
/// Whatever `operation` left in the collection is written back to the record before the lock is
/// released, so a rule this call created, rewrote or removed is what the next call reads.
///
/// Call it only with this service's own store lock RELEASED — see this module's documentation.
pub fn with_rest_plane_routing_rules<Eng: Send + Sync + 'static, T>(
    engine: &Eng,
    domain_name: &str,
    domain_name_id: Option<&str>,
    operation: impl FnOnce(&mut dyn RoutingRuleHome) -> T,
) -> Option<T> {
    let owner = rest::service_state(engine)?;
    let mut store = owner.lock();
    // The other plane keys a record by its name, or by name AND id for a private custom domain
    // name several of which may carry one name — which is the same pairing this service's
    // routing-rule paths address a domain name by.
    let entry = store
        .domain_names
        .get_mut(&rest::domain_name_key(domain_name, domain_name_id))?;
    let mut home = RestPlaneRoutingRules {
        id_scope: entry
            .domain_name_id
            .clone()
            .unwrap_or_else(|| entry.domain_name.clone()),
        id_seed: entry.routing_rules.id_seed,
        rules: entry
            .routing_rules
            .rules
            .iter()
            .map(|(id, held)| (id.clone(), own_record(held)))
            .collect(),
    };
    let answered = operation(&mut home);
    entry.routing_rules.id_seed = home.id_seed;
    entry.routing_rules.rules = home
        .rules
        .iter()
        .map(|(id, rule)| (id.clone(), rest_entry(rule)))
        .collect();
    Some(answered)
}

/// One rule the REST plane holds, as THIS service's own record: the same rule, in the form every
/// reader of this service projects onto the modelled `RoutingRule` shape.
fn own_record(held: &rest::custom_domain_routing_rules::RoutingRuleEntry) -> RoutingRule {
    RoutingRule {
        routing_rule_id: held.routing_rule_id.clone(),
        routing_rule_arn: held.routing_rule_arn.clone(),
        priority: held.priority,
        actions: held
            .actions
            .iter()
            .map(|action| wire::RoutingRuleAction {
                invoke_api: wire::RoutingRuleActionInvokeApi {
                    api_id: action.invoke_api.api_id.clone(),
                    stage: action.invoke_api.stage.clone(),
                    strip_base_path: action.invoke_api.strip_base_path,
                },
            })
            .collect(),
        conditions: held
            .conditions
            .iter()
            .map(|condition| wire::RoutingRuleCondition {
                match_base_paths: condition.match_base_paths.as_ref().map(|any_of| {
                    wire::RoutingRuleMatchBasePaths {
                        any_of: any_of.clone(),
                    }
                }),
                match_headers: condition.match_headers.as_ref().map(|any_of| {
                    wire::RoutingRuleMatchHeaders {
                        any_of: any_of
                            .iter()
                            .map(|header| wire::RoutingRuleMatchHeaderValue {
                                header: header.header.clone(),
                                value_glob: header.value_glob.clone(),
                            })
                            .collect(),
                    }
                }),
            })
            .collect(),
    }
}

/// The same rule as the REST plane's own entry — the inverse of [`own_record`], so a rule
/// written through this service's operations round-trips through the store that holds the
/// domain name it belongs to.
fn rest_entry(rule: &RoutingRule) -> rest::custom_domain_routing_rules::RoutingRuleEntry {
    use rest::custom_domain_routing_rules as held;

    held::RoutingRuleEntry {
        routing_rule_id: rule.routing_rule_id.clone(),
        routing_rule_arn: rule.routing_rule_arn.clone(),
        priority: rule.priority,
        actions: rule
            .actions
            .iter()
            .map(|action| held::RoutingRuleActionEntry {
                invoke_api: held::RoutingRuleInvokeApiEntry {
                    api_id: action.invoke_api.api_id.clone(),
                    stage: action.invoke_api.stage.clone(),
                    strip_base_path: action.invoke_api.strip_base_path,
                },
            })
            .collect(),
        conditions: rule
            .conditions
            .iter()
            .map(|condition| held::RoutingRuleConditionEntry {
                match_base_paths: condition
                    .match_base_paths
                    .as_ref()
                    .map(|base_paths| base_paths.any_of.clone()),
                match_headers: condition.match_headers.as_ref().map(|headers| {
                    headers
                        .any_of
                        .iter()
                        .map(|header| held::RoutingRuleHeaderMatchEntry {
                            header: header.header.clone(),
                            value_glob: header.value_glob.clone(),
                        })
                        .collect()
                }),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One rule of this service's own form, carrying both kinds of condition and an action
    /// whose optional setting is `strip_base_path`.
    fn rule(id: &str, priority: i32, strip_base_path: Option<bool>) -> RoutingRule {
        RoutingRule {
            routing_rule_id: id.to_string(),
            routing_rule_arn: routing_rule_arn("api.example.com", id, "us-west-2"),
            priority,
            actions: vec![wire::RoutingRuleAction {
                invoke_api: wire::RoutingRuleActionInvokeApi {
                    api_id: "abcd123456".to_string(),
                    stage: "prod".to_string(),
                    strip_base_path,
                },
            }],
            conditions: vec![
                wire::RoutingRuleCondition {
                    match_base_paths: Some(wire::RoutingRuleMatchBasePaths {
                        any_of: vec!["widgets".to_string(), "gadgets/v2".to_string()],
                    }),
                    match_headers: None,
                },
                wire::RoutingRuleCondition {
                    match_base_paths: None,
                    match_headers: Some(wire::RoutingRuleMatchHeaders {
                        any_of: vec![wire::RoutingRuleMatchHeaderValue {
                            header: "x-tenant".to_string(),
                            value_glob: "beta-*".to_string(),
                        }],
                    }),
                },
            ],
        }
    }

    /// RULE: a rule stored with the domain name the OTHER control plane holds is the same rule
    /// when it is read back — every member the operations carry survives the round trip through
    /// that store's own record form, whichever conditions, actions and settings the rule names.
    #[test]
    fn a_rule_round_trips_through_the_other_planes_record_form() {
        // The rows vary what the two forms have to agree about: the optional action setting
        // (named either way, or left to the default the writers resolve), the priority at each
        // published bound of `RoutingRulePriority`, and a rule carrying no condition and no
        // action at all — which is not a rule any write stores, but is what a conversion that
        // dropped a list would look like.
        let mut cases: Vec<(&str, RoutingRule)> = vec![
            ("the setting the caller named", rule("aaaaaa", 1, Some(true))),
            (
                "the setting the writers resolve",
                rule("bbbbbb", MAX_ROUTING_RULE_PRIORITY, Some(false)),
            ),
            (
                "a setting no value was resolved for",
                rule("cccccc", MIN_ROUTING_RULE_PRIORITY, None),
            ),
        ];
        let mut empty = rule("dddddd", 500, Some(true));
        empty.actions.clear();
        empty.conditions.clear();
        cases.push(("no conditions and no actions", empty));

        for (case, original) in cases {
            let round_tripped = own_record(&rest_entry(&original));
            assert_eq!(
                format!("{round_tripped:?}"),
                format!("{original:?}"),
                "case {case:?}: expected the stored rule to read back as {original:?}, got \
                 {round_tripped:?}"
            );
        }
    }

    /// RULE: the rules of a domain name the REST control plane holds are reached under the same
    /// name (and id) its own operations address that record by, and a name that plane holds none
    /// of reaches nothing — so only a name NEITHER plane holds is a missing resource.
    #[test]
    fn only_a_domain_name_the_other_plane_holds_has_a_home_there() {
        let engine = ::engine::InMemoryEngine::new();
        let public = "api.example.com";
        let private = "private.example.com";
        let private_id = "abcd1234";
        {
            let owner = rest::service_state(&engine).expect("the REST control plane's store");
            let mut store = owner.lock();
            for (name, id) in [(public, None), (private, Some(private_id.to_string()))] {
                let entry = rest::DomainNameEntry {
                    domain_name: name.to_string(),
                    domain_name_id: id,
                    ..rest::DomainNameEntry::default()
                };
                store.domain_names.insert(entry.key(), entry);
            }
        }

        // (case, the name the request addresses, the id it names, is there a home for it?)
        let cases: &[(&str, &str, Option<&str>, bool)] = &[
            ("the name that plane holds", public, None, true),
            (
                "a private record addressed by both members",
                private,
                Some(private_id),
                true,
            ),
            (
                "a private record addressed by name alone",
                private,
                None,
                false,
            ),
            (
                "the public record under another id",
                public,
                Some(private_id),
                false,
            ),
            (
                "a name neither plane holds",
                "nobody.example.com",
                None,
                false,
            ),
        ];
        for (case, domain_name, domain_name_id, expected) in cases {
            let found = with_rest_plane_routing_rules(
                &engine,
                domain_name,
                *domain_name_id,
                |home| home.routing_rules().len(),
            );
            assert_eq!(
                found.is_some(),
                *expected,
                "case {case:?}: expected a home there to be {expected}, got {found:?}"
            );
        }
    }

    /// RULE: a write applied to such a home is PERSISTED with the domain name that holds it, and
    /// every id minted for one domain name's rules is new.
    #[test]
    fn a_write_against_the_other_plane_is_persisted_with_its_domain_name() {
        let engine = ::engine::InMemoryEngine::new();
        let domain = "api.example.com";
        {
            let owner = rest::service_state(&engine).expect("the REST control plane's store");
            let mut store = owner.lock();
            let entry = rest::DomainNameEntry {
                domain_name: domain.to_string(),
                ..rest::DomainNameEntry::default()
            };
            store.domain_names.insert(entry.key(), entry);
        }

        // Three rules written one call at a time, the way three CreateRoutingRule calls write
        // them, so what is asserted is what a LATER call reads rather than what one call left in
        // a collection it still held.
        let mut minted: BTreeSet<String> = BTreeSet::new();
        for priority in [1, 2, 3] {
            let id = with_rest_plane_routing_rules(&engine, domain, None, |home| {
                let id = home.mint_routing_rule_id();
                let mut written = rule(&id, priority, Some(true));
                written.routing_rule_arn = routing_rule_arn(domain, &id, "us-west-2");
                home.routing_rules_mut().insert(id.clone(), written);
                id
            })
            .expect("the domain name the other plane holds");
            assert!(
                minted.insert(id.clone()),
                "every minted id must be new, got {id:?} twice"
            );
        }

        let held = with_rest_plane_routing_rules(&engine, domain, None, |home| {
            home.routing_rules()
                .values()
                .map(|rule| (rule.routing_rule_id.clone(), rule.priority))
                .collect::<Vec<(String, i32)>>()
        })
        .expect("the domain name the other plane holds");
        assert_eq!(
            held.len(),
            3,
            "expected all three written rules to be held by the domain name, got {held:?}"
        );
        for (id, _) in &held {
            assert!(
                minted.contains(id),
                "expected every held rule to be one of the written ones, got {id:?} in {held:?}"
            );
        }

        // A removal is persisted the same way: the rule is gone for the next caller.
        let removed = held.first().map(|(id, _)| id.clone()).unwrap_or_default();
        with_rest_plane_routing_rules(&engine, domain, None, |home| {
            home.routing_rules_mut().remove(&removed)
        })
        .expect("the domain name the other plane holds");
        let after = with_rest_plane_routing_rules(&engine, domain, None, |home| {
            home.routing_rules().contains_key(&removed)
        })
        .expect("the domain name the other plane holds");
        assert!(
            !after,
            "expected {removed:?} to be gone from the domain name's rules"
        );
    }
}
