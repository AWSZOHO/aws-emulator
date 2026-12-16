// SPDX-License-Identifier: CC0-1.0

//! The OPTION STATUS a client polls a log-publishing change by.
//!
//! RULE, one level above the recorded case: **`DescribeDomainConfig` reports the log-publishing
//! container with its own `OptionStatus` for every domain — the options it holds, and the state
//! the clock has left them in — so a client polling that option's state sees `Active` once the
//! domain has settled, whether the create enabled a log type or named one enabled by nothing.**
//! That poll is how a client knows a publishing change has landed; a container reported without
//! a status leaves it waiting for a state that never arrives.
//!
//! The rows span what the rule generalises over: whether the create ENABLED the log type it
//! named.
//!
//! The harness comes from [`super::domain_lifecycle`].

use serde_json::json;

use super::domain_lifecycle::{baseline_create, log_group_arn, settled_domain, Emulator};

/// The group the create-time option names.
const GROUP: &str = "/aws/opensearch/create-time/search-slow";

/// One row: whether the create ENABLED the log type it named, and the domain it is read on.
struct Row {
    case: &'static str,
    domain: &'static str,
    enabled: bool,
}

/// RULE: every domain's log-publishing container carries an `OptionStatus`, `Active` once the
/// domain has settled.
#[tokio::test]
async fn the_log_publishing_option_status_settles_active_on_every_domain() {
    let rows = [
        Row {
            case: "a domain whose create enabled the log type it named",
            domain: "create-time-publishing",
            enabled: true,
        },
        Row {
            case: "a domain whose create enabled no log type",
            domain: "create-time-silent",
            enabled: false,
        },
    ];
    let emulator = Emulator::with_log_groups();
    emulator.created_log_group(GROUP).await;
    for row in rows {
        let mut body = baseline_create(row.domain);
        body["LogPublishingOptions"] = json!({
            "SEARCH_SLOW_LOGS": {
                "Enabled": row.enabled,
                "CloudWatchLogsLogGroupArn": log_group_arn(GROUP),
            },
        });
        let created = emulator.create(body).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
        let status = settled_domain(&emulator, row.domain).await;
        assert_eq!(
            (
                status["Processing"].as_bool(),
                status["DomainProcessingStatus"].as_str(),
                status["Endpoint"].as_str().is_some(),
            ),
            (Some(false), Some("Active"), true),
            "case {:?}: expected the settled domain a client waits for, got {status:?}",
            row.case
        );
        let config = emulator.describe_config(row.domain).await;
        let options = &config.body["DomainConfig"]["LogPublishingOptions"];
        assert_eq!(
            (
                options["Status"]["State"].as_str(),
                options["Status"]["PendingDeletion"].as_bool(),
                options["Options"]["SEARCH_SLOW_LOGS"]["Enabled"].as_bool(),
            ),
            (Some("Active"), Some(false), Some(row.enabled)),
            "case {:?}: expected the option's own status, got {options:?}",
            row.case
        );
        assert!(
            options["Options"].is_object(),
            "case {:?}: expected the container to carry the map the domain holds, got \
             {options:?}",
            row.case
        );
    }
}
