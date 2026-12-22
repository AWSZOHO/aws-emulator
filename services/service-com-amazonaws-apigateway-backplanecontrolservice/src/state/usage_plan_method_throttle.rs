// SPDX-License-Identifier: CC0-1.0

//! The throttle a usage plan states for ONE METHOD of one of its API stages, and how a
//! request to that method is accounted against it.
//!
//! `ApiStage$throttle` is "a map containing method level throttling information for API
//! stage in a usage plan", keyed by the method's own reference
//! (`{resource_path}/{http_method}`, read apart by [`method_of_settings_key`]). One entry is
//! the rate the plan's keys may call THAT method at, and it is the limit a call of that
//! method is held to in place of the plan's own `throttle`: a method the map states no entry
//! for is held to the plan's limit, exactly as every method of a plan carrying no map is.
//!
//! Each method is accounted on its OWN bucket, so a plan's limit for one method is not spent
//! by requests to another: that is what makes a per-method limit apply to its method only.

use super::*;

/// The method reference a plan's api-stage `throttle` map states a limit for the method
/// `http_method` of `resource_path` under, with the limits it states — `None` for a stage
/// whose map states nothing for that method.
///
/// An entry the map DOES state is a limit at every value it can take, zero included
/// ([`declared_throttle_limits`]): a per-method pair of zeros is how one method of a stage is
/// closed while the rest keep serving.
///
/// An entry is matched on the method its key DENOTES rather than on the key's spelling, the
/// way a stage's own method settings are resolved ([`method_settings_in_force`]), so a limit
/// written under any spelling of a method is the limit a call of that method is held to. The
/// wildcard halves a method path may carry ([`EVERY_RESOURCE`]) are the fallbacks, from the
/// most specific to the least: the method's own entry, then the entry naming every method of
/// that resource, then every resource at that verb, then every method of every resource —
/// so every key the create and the update ACCEPT
/// ([`resolve_throttled_method`]) is a key a call can be held to. Two keys that denote the
/// one method are read in key order, so one state answers one way.
///
/// `resource_path` is a resource path as a stored `Resource` carries it — absolute, and `/`
/// on the root — which is what the data plane matched the call to, so nothing here has to
/// normalise it.
pub fn api_stage_method_limits(
    entry: &ApiStage,
    resource_path: &str,
    http_method: &str,
) -> Option<(String, ThrottleLimits)> {
    let throttle = entry.throttle.as_ref()?;
    let stated = |method: &(String, String)| -> Option<(String, ThrottleLimits)> {
        let mut entries: Vec<(&String, &ThrottleSettings)> = throttle
            .iter()
            .filter(|(key, _)| {
                method_of_settings_key(key).is_some_and(|denoted| denoted == *method)
            })
            .collect();
        entries.sort_by_key(|(key, _)| *key);
        let (key, settings) = entries.first()?;
        declared_throttle_limits(Some(settings)).map(|limits| ((*key).clone(), limits))
    };
    let every = EVERY_RESOURCE.to_string();
    [
        (resource_path.to_string(), http_method.to_string()),
        (resource_path.to_string(), every.clone()),
        (every.clone(), http_method.to_string()),
        (every.clone(), every),
    ]
    .iter()
    .find_map(stated)
}

impl ComAmazonawsApigatewayBackplanecontrolserviceState {
    /// Whether the usage plan `usage_plan_id`'s throttle FOR THE METHOD `method_reference`
    /// admits one more request from the API key `key_id` at `now`, RECORDING the request it
    /// admits.
    ///
    /// The same accounting as the plan's own throttle
    /// ([`Self::throttle_admits`]) on a bucket of its own per method, because a per-method
    /// limit is the rate that method may be called at and not a share of the plan's: it is
    /// held under the plan and the method, and still ends with the API key the request
    /// presented, so a deleted key's buckets are reclaimed with it
    /// ([`Self::forget_api_key`]).
    pub fn method_throttle_admits(
        &mut self,
        usage_plan_id: &str,
        key_id: &str,
        method_reference: &str,
        limits: ThrottleLimits,
        now: ::std::time::Instant,
    ) -> bool {
        self.throttle_buckets
            .entry(metering_key(
                &format!("{usage_plan_id}:{method_reference}"),
                key_id,
            ))
            .or_insert_with(|| ThrottleBucket::full(limits, now))
            .admits(limits, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `apiStages` entry whose per-method map states `entries`.
    fn api_stage(entries: &[(&str, i32, f64)]) -> ApiStage {
        ApiStage {
            api_id: Some("api-one".to_string()),
            stage: Some("prod".to_string()),
            throttle: Some(
                entries
                    .iter()
                    .map(|(key, burst_limit, rate_limit)| {
                        (
                            (*key).to_string(),
                            ThrottleSettings {
                                burst_limit: *burst_limit,
                                rate_limit: *rate_limit,
                            },
                        )
                    })
                    .collect(),
            ),
        }
    }

    /// RULE: the limit a call is held to is the entry that denotes the called method, else
    /// the entry that denotes every method, else none.
    #[test]
    fn a_call_is_held_to_the_entry_that_denotes_its_method() {
        let stated = api_stage(&[("/pets/GET", 1, 1.0), ("/pets/{petId}/DELETE", 4, 2.0)]);
        // Rows differ along the called method: the two methods the map states, a method it
        // states nothing for, and the same methods on an entry stating no map at all.
        let cases: [(&str, &str, &str, Option<&str>); 4] = [
            ("the method one entry names", "/pets", "GET", Some("/pets/GET")),
            (
                "the method the other names",
                "/pets/{petId}",
                "DELETE",
                Some("/pets/{petId}/DELETE"),
            ),
            ("a verb the map states nothing for", "/pets", "POST", None),
            ("a resource the map states nothing for", "/orders", "GET", None),
        ];
        for (case, resource_path, http_method, expected) in cases {
            let found = api_stage_method_limits(&stated, resource_path, http_method);
            let reference = found.as_ref().map(|(key, _)| key.as_str());
            assert_eq!(
                reference, expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }

        // An entry naming every method is the fallback for a method with no entry of its
        // own, and so is an entry naming every method of one resource or every resource at
        // one verb — each of the keys the create accepts.
        let every = api_stage(&[("*/*", 2, 3.0)]);
        assert_eq!(
            api_stage_method_limits(&every, "/orders", "GET")
                .map(|(key, limits)| (key, limits.burst, limits.rate)),
            Some(("*/*".to_string(), 2.0, 3.0)),
            "case the entry that names every method"
        );
        let per_resource = api_stage(&[("/pets/*", 4, 5.0)]);
        assert_eq!(
            api_stage_method_limits(&per_resource, "/pets", "POST")
                .map(|(key, limits)| (key, limits.burst, limits.rate)),
            Some(("/pets/*".to_string(), 4.0, 5.0)),
            "case the entry that names every method of one resource"
        );
        assert_eq!(
            api_stage_method_limits(&per_resource, "/orders", "POST"),
            None,
            "case another resource, which that entry does not name"
        );
        let per_verb = api_stage(&[("*/GET", 6, 7.0)]);
        assert_eq!(
            api_stage_method_limits(&per_verb, "/orders", "GET")
                .map(|(key, limits)| (key, limits.burst, limits.rate)),
            Some(("*/GET".to_string(), 6.0, 7.0)),
            "case the entry that names every resource at one verb"
        );
        // The method's own entry wins over the wildcards beside it.
        let both = api_stage(&[("/pets/GET", 1, 1.0), ("/pets/*", 4, 5.0), ("*/*", 2, 3.0)]);
        assert_eq!(
            api_stage_method_limits(&both, "/pets", "GET").map(|(key, _)| key),
            Some("/pets/GET".to_string()),
            "case the method's own entry beside the wildcards"
        );
        assert_eq!(
            api_stage_method_limits(&both, "/pets", "POST").map(|(key, _)| key),
            Some("/pets/*".to_string()),
            "case the resource's wildcard beside the whole-stage one"
        );
        // An entry stating a pair of zeros is the pair that CLOSES the method: it meters
        // the method at no requests at all rather than metering nothing.
        let closed = api_stage(&[("/pets/GET", 0, 0.0)]);
        assert_eq!(
            api_stage_method_limits(&closed, "/pets", "GET")
                .map(|(key, limits)| (key, limits.burst, limits.rate)),
            Some(("/pets/GET".to_string(), 0.0, 0.0)),
            "case an entry whose limits close the method"
        );
        let none = ApiStage {
            api_id: Some("api-one".to_string()),
            stage: Some("prod".to_string()),
            throttle: None,
        };
        assert_eq!(
            api_stage_method_limits(&none, "/pets", "GET"),
            None,
            "case a stage stating no per-method map at all"
        );
    }
}
