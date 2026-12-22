// SPDX-License-Identifier: CC0-1.0

//! The log types a DB CLUSTER may be asked to export to CloudWatch Logs, per DB engine.
//!
//! `CreateDBClusterMessage$EnableCloudwatchLogsExports` is "the list of log types that need to
//! be enabled for exporting to CloudWatch Logs", and the member publishes WHICH types each
//! cluster engine exports — "the following values are valid for each DB engine"
//! (`smithy_query(query="doc",shape="CreateDBClusterMessage",member="EnableCloudwatchLogsExports")`,
//! and the identical list on
//! `smithy_query(query="doc",shape="ModifyDBClusterMessage",member="CloudwatchLogsExportConfiguration")`):
//!
//! * Aurora MySQL — `audit | error | general | instance | slowquery | iam-db-auth-error`
//! * Aurora PostgreSQL — `instance | postgresql | iam-db-auth-error`
//! * RDS for MySQL — `error | general | slowquery | iam-db-auth-error`
//! * RDS for PostgreSQL — `postgresql | upgrade | iam-db-auth-error`
//!
//! A log type outside the list of the engine the cluster runs is a log that engine does not
//! write, so there is nothing to export and no `/aws/rds/cluster/<id>/<log type>` group can
//! ever appear ([`super::data_plane::log_export::cluster_log_group`]): the caller refuses the
//! request before anything is stored, exactly as [`super::check_instance_log_exports`] does for
//! the DB INSTANCE member, and with the same sentence
//! ([`super::unsupported_log_types_message`]).
//!
//! The engines the member publishes no list for are held to nothing here — the RDS Custom
//! engines publish no CloudWatch log export at all, and the graph and document control planes
//! this front door also serves publish the member in their OWN models. Refusing a type no
//! published list carries would refuse types AWS accepts, exactly as
//! [`super::check_master_username`] says of the same kind of clause.
//!
//! The CLUSTER lists are not the INSTANCE ones: Aurora is "managed by the DB cluster" and
//! publishes no instance list at all, while a Multi-AZ DB cluster's RDS for MySQL list carries
//! no `audit` even though the same engine's instance list does. This is also not the
//! `ExportableLogTypes` an engine VERSION reports
//! (`crate::ops::describe_db_engine_versions`), which is a property of the version and carries
//! no `iam-db-auth-error`: this one is what the member accepts.

/// The log types Aurora MySQL exports.
const AURORA_MYSQL_LOG_EXPORTS: &[&str] = &[
    "audit",
    "error",
    "general",
    "instance",
    "slowquery",
    "iam-db-auth-error",
];

/// The log types Aurora PostgreSQL exports.
const AURORA_POSTGRESQL_LOG_EXPORTS: &[&str] = &["instance", "postgresql", "iam-db-auth-error"];

/// The log types a Multi-AZ DB cluster running RDS for MySQL exports.
const MYSQL_CLUSTER_LOG_EXPORTS: &[&str] = &["error", "general", "slowquery", "iam-db-auth-error"];

/// The log types a Multi-AZ DB cluster running RDS for PostgreSQL exports.
const POSTGRES_CLUSTER_LOG_EXPORTS: &[&str] = &["postgresql", "upgrade", "iam-db-auth-error"];

/// The log types the DB cluster log-export members publish for `engine`, or `None` for an
/// engine they publish no list for.
#[must_use]
pub fn cluster_exportable_log_types(engine: &str) -> Option<&'static [&'static str]> {
    match engine.to_ascii_lowercase().as_str() {
        "aurora-mysql" => Some(AURORA_MYSQL_LOG_EXPORTS),
        "aurora-postgresql" => Some(AURORA_POSTGRESQL_LOG_EXPORTS),
        "mysql" => Some(MYSQL_CLUSTER_LOG_EXPORTS),
        "postgres" => Some(POSTGRES_CLUSTER_LOG_EXPORTS),
        _ => None,
    }
}

/// Refuse a log type the engine the DB cluster runs does not export.
///
/// `engine_version` is the version the cluster would run once the call is applied, which the
/// refusal names beside the engine; `None` for a request whose version this service could not
/// resolve, where the sentence names the engine alone.
///
/// Returns the sentence to refuse the request with; the CALLER answers it with
/// `InvalidParameterCombination` — the log types and the engine version cannot hold together,
/// which is the Query API common error for exactly that, and the code recorded for this
/// refusal. Every entry outside the engine's published list is named, in the order the request
/// carried them, so one answer tells the caller about the whole list rather than only its first
/// defect.
pub fn check_cluster_log_exports(
    engine: &str,
    engine_version: Option<&str>,
    requested: &[String],
) -> Result<(), String> {
    let Some(published) = cluster_exportable_log_types(engine) else {
        return Ok(());
    };
    let unsupported: Vec<&str> = requested
        .iter()
        .filter(|value| !published.contains(&value.as_str()))
        .map(String::as_str)
        .collect();
    if unsupported.is_empty() {
        return Ok(());
    }
    Err(super::unsupported_log_types_message(
        engine,
        engine_version,
        &unsupported,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each cluster engine's own published list is what a request is held to: a type the list
    /// carries is accepted and one it does not is refused, naming that type and the engine.
    /// The rows span the four engines the member publishes a list for, and each row's refused
    /// type is one ANOTHER engine on this table exports, so the refusal is the per-engine
    /// list's doing and not a global vocabulary.
    #[test]
    fn a_log_type_is_held_to_the_list_its_cluster_engine_publishes() {
        let rows: [(&str, &str, &str); 4] = [
            ("aurora-mysql", "instance", "postgresql"),
            ("aurora-postgresql", "postgresql", "slowquery"),
            ("mysql", "slowquery", "upgrade"),
            ("postgres", "upgrade", "general"),
        ];
        for (engine, published, outside) in rows {
            assert_eq!(
                check_cluster_log_exports(engine, Some("1.2.3"), &[published.to_string()]),
                Ok(()),
                "case {engine}/{published}: a published log type must be accepted"
            );
            assert_eq!(
                check_cluster_log_exports(engine, Some("1.2.3"), &[outside.to_string()]),
                Err(super::super::unsupported_log_types_message(
                    engine,
                    Some("1.2.3"),
                    &[outside]
                )),
                "case {engine}/{outside}: a log type the engine does not export must be refused"
            );
        }
    }

    /// `iam-db-auth-error` is on every published cluster list, and the case of the engine name
    /// does not decide which list a request is held to.
    #[test]
    fn the_shared_type_is_accepted_whatever_the_case_of_the_engine() {
        for engine in ["aurora-mysql", "AURORA-PostgreSQL", "MySQL", "postgres"] {
            assert_eq!(
                check_cluster_log_exports(
                    engine,
                    Some("1.2.3"),
                    &["iam-db-auth-error".to_string()]
                ),
                Ok(()),
                "case {engine}: the type every published list carries must be accepted"
            );
        }
    }

    /// Every entry outside the engine's list is named, in the order the request carried them,
    /// and the entries inside it are not.
    #[test]
    fn every_unsupported_entry_is_named() {
        let requested = [
            "error".to_string(),
            "postgresql".to_string(),
            "trace".to_string(),
        ];
        assert_eq!(
            check_cluster_log_exports("aurora-mysql", Some("8.0.mysql_aurora.3.10.3"), &requested),
            Err(super::super::unsupported_log_types_message(
                "aurora-mysql",
                Some("8.0.mysql_aurora.3.10.3"),
                &["postgresql", "trace"]
            )),
            "both entries outside the engine's list must be named"
        );
    }

    /// An engine the cluster members publish no list for is held to nothing here.
    #[test]
    fn an_engine_with_no_published_list_is_held_to_nothing() {
        for engine in ["docdb", "neptune", "custom-oracle-ee", "mariadb"] {
            assert_eq!(
                check_cluster_log_exports(engine, Some("1.2.3"), &["anything".to_string()]),
                Ok(()),
                "case {engine}: an engine with no published list establishes no refusal"
            );
        }
    }

    /// A request that names no log type at all is refused nothing, whatever the engine.
    #[test]
    fn an_empty_request_is_refused_nothing() {
        for engine in ["aurora-mysql", "aurora-postgresql", "mysql", "postgres"] {
            assert_eq!(
                check_cluster_log_exports(engine, Some("1.2.3"), &[]),
                Ok(()),
                "case {engine}: a request naming no log type must be accepted"
            );
        }
    }
}
