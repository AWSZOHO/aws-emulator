// SPDX-License-Identifier: CC0-1.0

//! What a read reports for the `encryptionConfiguration` of a resource encrypted under a
//! customer managed key, driven over this service's own wire protocol (`awsJson1_0`,
//! `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter` with AWS KMS mounted beside it.
//!
//! RULE under test: **a read reports an encryption configuration at the values it is IN
//! FORCE at — under `CUSTOMER_MANAGED_KMS_KEY` that includes the
//! `kmsDataKeyReusePeriodSeconds` the configuration states, and the documented default of
//! 300 seconds where it states none, because that is how long the resource's data keys
//! really serve before the next `GenerateDataKey`. Under `AWS_OWNED_KEY` the member
//! "only applies to customer managed keys" and is reported for nothing.**
//!
//! A configuration read back without the period a client never set is a configuration the
//! client cannot act on: code that indexes the member to verify a deployment, to compute
//! drift or to decide whether a change needs a replacement raises instead of reading the
//! period in force.
//!
//! The rows differ along what the rule generalises over: the period the configuration
//! states (none at all, each published bound of the modelled 60..900 range, and a value
//! inside it) and the `type` the configuration carries. Every row is asserted through each
//! kind of resource this service encrypts under a customer managed key — an ACTIVITY and a
//! STATE MACHINE — and through every read that reports one of them, so no reader can drift
//! from another.
//!
//! The harness (`Emulator`, `discriminated`, `string`) is the one `state_machine_lifecycle`
//! builds; `tests/all/main.rs` makes every suite of this target one crate, so it is reached
//! through `crate::state_machine_lifecycle`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    discriminated, start_execution, string, Emulator, HELLO_DEFINITION, ROLE_ARN,
};

/// The two values `EncryptionType` declares
/// (`smithy_query(query="shape",shape="EncryptionType")`).
const AWS_OWNED_KEY: &str = "AWS_OWNED_KEY";
const CUSTOMER_MANAGED_KMS_KEY: &str = "CUSTOMER_MANAGED_KMS_KEY";

/// The reuse period in force on a customer-managed configuration that states none: the
/// default the API reference documents for `kmsDataKeyReusePeriodSeconds` ("default is 300
/// seconds"). Spelled out here rather than imported, so this assertion cannot follow the
/// implementation if it drifts.
const DOCUMENTED_DEFAULT_PERIOD: i64 = 300;

/// The published bounds of `kmsDataKeyReusePeriodSeconds`, whose modelled `range` is
/// 60..900 (`smithy_query(query="shape",shape="EncryptionConfiguration")`).
const MIN_PERIOD: i64 = 60;
const MAX_PERIOD: i64 = 900;

/// A period inside those bounds that is neither a bound nor the default, so no row passes
/// on another's value.
const INSIDE_PERIOD: i64 = 120;

/// One row: the configuration a create states, and the period the resource is then in force
/// at — `None` for a configuration the member applies to no key of.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The `type` the configuration states.
    encryption_type: &'static str,
    /// The `kmsDataKeyReusePeriodSeconds` the configuration states, if any.
    stated_period: Option<i64>,
    /// The period every read must report, if any.
    period_in_force: Option<i64>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a customer managed key stating no reuse period",
        encryption_type: CUSTOMER_MANAGED_KMS_KEY,
        stated_period: None,
        period_in_force: Some(DOCUMENTED_DEFAULT_PERIOD),
    },
    Row {
        case: "a customer managed key at the lowest period the range allows",
        encryption_type: CUSTOMER_MANAGED_KMS_KEY,
        stated_period: Some(MIN_PERIOD),
        period_in_force: Some(MIN_PERIOD),
    },
    Row {
        case: "a customer managed key at the highest period the range allows",
        encryption_type: CUSTOMER_MANAGED_KMS_KEY,
        stated_period: Some(MAX_PERIOD),
        period_in_force: Some(MAX_PERIOD),
    },
    Row {
        case: "a customer managed key at a period inside the range",
        encryption_type: CUSTOMER_MANAGED_KMS_KEY,
        stated_period: Some(INSIDE_PERIOD),
        period_in_force: Some(INSIDE_PERIOD),
    },
    Row {
        case: "a customer managed key stating the default period explicitly",
        encryption_type: CUSTOMER_MANAGED_KMS_KEY,
        stated_period: Some(DOCUMENTED_DEFAULT_PERIOD),
        period_in_force: Some(DOCUMENTED_DEFAULT_PERIOD),
    },
    Row {
        // The other member of the enum: the period applies to no Amazon Web Services owned
        // key, so a read of one reports neither KMS member.
        case: "the Amazon Web Services owned key, which the period does not apply to",
        encryption_type: AWS_OWNED_KEY,
        stated_period: None,
        period_in_force: None,
    },
];

/// The `encryptionConfiguration` a row's create carries.
fn configured(row: &Row, key: &str) -> Value {
    let mut configuration = json!({ "type": row.encryption_type });
    if row.encryption_type == CUSTOMER_MANAGED_KMS_KEY {
        configuration["kmsKeyId"] = json!(key);
    }
    if let Some(period) = row.stated_period {
        configuration["kmsDataKeyReusePeriodSeconds"] = json!(period);
    }
    configuration
}

/// The `encryptionConfiguration` every read of the row's resource must report, with the
/// type discriminator this service puts on a nested structure
/// (`tests/all/nested_type_discriminator.rs` holds that rule).
fn in_force(row: &Row, key: &str) -> Value {
    let mut configuration = json!({ "type": row.encryption_type });
    if row.encryption_type == CUSTOMER_MANAGED_KMS_KEY {
        configuration["kmsKeyId"] = json!(key);
    }
    if let Some(period) = row.period_in_force {
        configuration["kmsDataKeyReusePeriodSeconds"] = json!(period);
    }
    discriminated("EncryptionConfiguration", configuration)
}

/// Assert that `answered` reports exactly the configuration in force.
fn assert_in_force(case: &str, reader: &str, answered: &Value, expected: &Value) {
    assert_eq!(
        answered.get("encryptionConfiguration"),
        Some(expected),
        "case {case:?}: expected {reader} to report the encryption configuration in force \
         {expected}, got {answered:?}"
    );
}

/// Every reader of an ACTIVITY's and a STATE MACHINE's encryption configuration reports the
/// configuration in force, whatever the create stated.
#[tokio::test]
async fn every_read_reports_the_encryption_configuration_in_force() {
    let emulator = Emulator::new();
    // The key every customer-managed row names, which has to EXIST: a configuration naming
    // a key KMS holds nothing for is one the service cannot apply.
    let key = emulator.kms_key().await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let configuration = configured(row, &key);
        let expected = in_force(row, &key);

        // The activity, read back through `DescribeActivity`.
        let activity = string(
            &emulator
                .ok(
                    "CreateActivity",
                    &json!({
                        "name": format!("in-force-activity-{index}"),
                        "encryptionConfiguration": configuration,
                    }),
                )
                .await,
            "activityArn",
        );
        let described = emulator
            .ok("DescribeActivity", &json!({ "activityArn": activity }))
            .await;
        assert_in_force(case, "DescribeActivity", &described, &expected);

        // The state machine, read back through `DescribeStateMachine` and through the read
        // an execution of it is described by.
        let machine = string(
            &emulator
                .ok(
                    "CreateStateMachine",
                    &json!({
                        "name": format!("in-force-machine-{index}"),
                        "definition": HELLO_DEFINITION,
                        "roleArn": ROLE_ARN,
                        "encryptionConfiguration": configuration,
                    }),
                )
                .await,
            "stateMachineArn",
        );
        let described = emulator
            .ok(
                "DescribeStateMachine",
                &json!({ "stateMachineArn": machine }),
            )
            .await;
        assert_in_force(case, "DescribeStateMachine", &described, &expected);

        let execution = start_execution(
            &emulator,
            &machine,
            &format!("in-force-execution-{index}"),
            "{}",
        )
        .await;
        let described = emulator
            .ok(
                "DescribeStateMachineForExecution",
                &json!({ "executionArn": execution }),
            )
            .await;
        assert_in_force(
            case,
            "DescribeStateMachineForExecution",
            &described,
            &expected,
        );
    }
}
