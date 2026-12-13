// SPDX-License-Identifier: CC0-1.0

//! Which operations of this service validate a request against the MODEL itself, and so
//! which error code a request refused before any handler ran is answered under.
//!
//! DMS answers a refused argument as a PARAMETER VALUE it will not accept
//! ([`super::INVALID_PARAMETER_VALUE_EXCEPTION`]) — the code its handlers refuse a rejected
//! value with — for almost every operation it serves, whichever rule the argument broke. The
//! operations of its DATA MIGRATION API are the exception: a request to one of them is held
//! against the operation's modelled input itself, and a value outside what the model admits
//! comes back under the MODELLED-VALIDATION code ([`MODEL_VALIDATION_EXCEPTION`]) in the same
//! constraint envelope, which is also the code and the envelope the framework renders by
//! itself.
//!
//! Recorded evidence for both sides: `StartDataMigration` refusing a `StartType` outside the
//! set its member admits answers the modelled-validation code, while
//! `ExportMetadataModelAssessment` refusing an `AssessmentReportTypes` under its element-count
//! bound and `DescribeReplicationTableStatistics` refusing an absent
//! `ReplicationConfigArn` both answer the parameter-value code. Which code an operation
//! answers is a fact about the operation and not about the rule that was broken, so it is
//! carried here as DATA, one row per operation of that API.
//!
//! Nothing else changes with the code: the words are [`super::refusals`]'s, and a refusal a
//! HANDLER of one of these operations raises is that handler's own error — the API's own
//! verdicts (a filter that selects nothing, a bound the member doc publishes) are not
//! statements about the model.

/// The error code a request refused against the MODEL's own rules comes back under, for the
/// operations [`MODEL_VALIDATED_OPERATIONS`] names.
///
/// The code the framework's own boundary renderer answers with, so these operations are the
/// ones this service does NOT reword; it is named here because the rule is "which operations
/// keep it", and nothing else in this crate states it.
pub(crate) const MODEL_VALIDATION_EXCEPTION: &str = "ValidationException";

/// Every operation of the data migration API, in sorted order so a lookup is a binary search
/// — the operations the model names for the data migration they serve
/// (`smithy_query(query="list_operations")`: `CreateDataMigration`, `DeleteDataMigration`,
/// `DescribeDataMigrations`, `ModifyDataMigration`, `StartDataMigration`,
/// `StopDataMigration`).
const MODEL_VALIDATED_OPERATIONS: [&str; 6] = [
    "CreateDataMigration",
    "DeleteDataMigration",
    "DescribeDataMigrations",
    "ModifyDataMigration",
    "StartDataMigration",
    "StopDataMigration",
];

/// Whether `operation` is one whose requests are held against the model itself.
///
/// `false` for a refusal raised outside a served operation — an authentication refusal, which
/// this service does not reword at all — so the answer is the one the rest of the service
/// gives.
#[must_use]
pub(crate) fn model_validated(operation: Option<&str>) -> bool {
    operation.is_some_and(|served| MODEL_VALIDATED_OPERATIONS.binary_search(&served).is_ok())
}

/// The error code `operation`'s boundary refusals come back under.
#[must_use]
pub(crate) fn refusal_code(operation: Option<&str>) -> &'static str {
    if model_validated(operation) {
        MODEL_VALIDATION_EXCEPTION
    } else {
        super::INVALID_PARAMETER_VALUE_EXCEPTION
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows are sorted, which is what makes the binary search above find them.
    #[test]
    fn the_rows_are_sorted() {
        let mut sorted = MODEL_VALIDATED_OPERATIONS;
        sorted.sort_unstable();
        assert_eq!(
            MODEL_VALIDATED_OPERATIONS, sorted,
            "case \"the operation rows\": expected {sorted:?}, got {MODEL_VALIDATED_OPERATIONS:?}"
        );
    }

    /// Each operation of the data migration API answers the modelled-validation code, and
    /// every other operation — of any other API of this service, and a refusal raised outside
    /// an operation at all — answers the parameter-value code.
    #[test]
    fn the_data_migration_api_answers_the_modelled_validation_code() {
        for operation in MODEL_VALIDATED_OPERATIONS {
            let answered = refusal_code(Some(operation));
            assert_eq!(
                answered, MODEL_VALIDATION_EXCEPTION,
                "case {operation:?}: expected {MODEL_VALIDATION_EXCEPTION}, got {answered}"
            );
        }
        for operation in [
            // One per other API of this service: the schema conversion operations, the
            // classic replication ones, the endpoint and event operations.
            Some("ExportMetadataModelAssessment"),
            Some("CreateMigrationProject"),
            Some("DescribeReplicationTableStatistics"),
            Some("StartReplicationTaskAssessment"),
            Some("CreateEndpoint"),
            Some("DescribeEvents"),
            // A name that only LOOKS like one of the rows, so the lookup is exact.
            Some("StartDataMigrations"),
            None,
        ] {
            let answered = refusal_code(operation);
            assert_eq!(
                answered,
                super::super::INVALID_PARAMETER_VALUE_EXCEPTION,
                "case {operation:?}: expected the parameter-value code, got {answered}"
            );
        }
    }
}
