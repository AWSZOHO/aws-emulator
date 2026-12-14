// SPDX-License-Identifier: CC0-1.0

//! Who may delete the hosted zone a private DNS namespace IS.
//!
//! RULE: the hosted zone Cloud Map creates for a DNS namespace is a zone Cloud Map MANAGES
//! (`HostedZone$LinkedService`), so its lifecycle is the namespace's: a direct Route 53
//! `DeleteHostedZone` of it is refused with the `AccessDenied` code naming the zone's resource
//! path and the ARN of the namespace that owns it — whatever the zone holds. Deleting the
//! NAMESPACE is what deletes the zone, which the sibling suite `route53_zone_records` asserts
//! end to end.
//!
//! The rows differ along what the rule generalises over: whether any service published records
//! into the zone before the delete was attempted, which is what the refusal takes precedence
//! over.
//!
//! Every Cloud Map call goes through `MultiServiceRouter::dispatch` and every Route 53 call is
//! made with the AWS SDK over the emulator's in-process transport, so what is asserted is what a
//! Route 53 client would be told.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::cloud_map_core::{emulator, ok};
use super::route53_zone_records::route53;

/// A VPC id the account of this target holds (`cloud_map_core::HELD_VPCS`).
const VPC: &str = "vpc-0a1b2c3d4e5f60718";

/// The error code Route 53 refuses a direct call about a zone another service manages with.
const ACCESS_DENIED: &str = "AccessDenied";

#[tokio::test]
async fn a_direct_delete_of_a_namespace_zone_is_refused_naming_the_namespace() {
    // (case, the service published into the zone before the delete is attempted)
    let rows = [
        ("a namespace nothing has registered in yet", false),
        ("a namespace whose service publishes records", true),
    ];

    let router = emulator();
    for (index, (case, publishes)) in rows.iter().enumerate() {
        let name = format!("owned-{index}.example.com");
        let (namespace_id, zone_id) = namespace_with_zone(&router, &name).await;
        let namespace_arn = ok(&router, "GetNamespace", json!({ "Id": &namespace_id })).await
            ["Namespace"]["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a namespace reports its ARN"))
            .to_string();

        if *publishes {
            let service = ok(
                &router,
                "CreateService",
                json!({
                    "Name": "backend",
                    "NamespaceId": &namespace_id,
                    "DnsConfig": { "DnsRecords": [{ "Type": "A", "TTL": 60 }] },
                }),
            )
            .await;
            let service_id = service["Service"]["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: CreateService returns the service"))
                .to_string();
            ok(
                &router,
                "RegisterInstance",
                json!({
                    "ServiceId": service_id,
                    "InstanceId": "i-1",
                    "Attributes": { "AWS_INSTANCE_IPV4": "10.0.0.11" },
                }),
            )
            .await;
        }

        // The direct delete: refused for the OWNERSHIP, naming the namespace the zone belongs
        // to, whether or not the zone holds records of a service.
        let refused = route53(&router)
            .delete_hosted_zone()
            .id(&zone_id)
            .send()
            .await
            .expect_err("case: a zone Cloud Map manages must not be deleted through Route 53");
        use ::aws_sdk_route53::error::ProvideErrorMetadata;
        assert_eq!(
            refused.code(),
            Some(ACCESS_DENIED),
            "case {case:?}: expected the {ACCESS_DENIED} code, got {refused:?}"
        );
        let expected = format!(
            "The resource hostedzone/{zone_id} can only be managed through AWS Cloud Map \
             ({namespace_arn})"
        );
        assert_eq!(
            refused.message(),
            Some(expected.as_str()),
            "case {case:?}: expected the message {expected:?}, got {refused:?}"
        );

        // And the zone is still there to be managed through Cloud Map.
        let read = route53(&router).get_hosted_zone().id(&zone_id).send().await;
        assert!(
            read.is_ok(),
            "case {case:?}: the refused delete must have deleted nothing, got {read:?}"
        );
    }
}

/// Create a private DNS namespace and answer `(namespace id, hosted zone id)`.
async fn namespace_with_zone(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let created = ok(
        router,
        "CreatePrivateDnsNamespace",
        json!({ "Name": name, "Vpc": VPC }),
    )
    .await;
    let operation_id = created["OperationId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create files an operation, got {created}"))
        .to_string();
    let filed = ok(router, "GetOperation", json!({ "OperationId": operation_id })).await;
    let namespace_id = filed["Operation"]["Targets"]["NAMESPACE"]
        .as_str()
        .unwrap_or_else(|| panic!("the operation targets a namespace, got {filed}"))
        .to_string();
    let read = ok(router, "GetNamespace", json!({ "Id": &namespace_id })).await;
    let zone_id = read["Namespace"]["Properties"]["DnsProperties"]["HostedZoneId"]
        .as_str()
        .unwrap_or_else(|| panic!("a DNS namespace reports a HostedZoneId, got {read}"))
        .to_string();
    (namespace_id, zone_id)
}
