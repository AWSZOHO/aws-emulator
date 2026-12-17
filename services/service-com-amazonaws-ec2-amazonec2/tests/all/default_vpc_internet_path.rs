// SPDX-License-Identifier: CC0-1.0

//! The account's DEFAULT VPC comes with the internet path AWS gives it: an internet gateway
//! attached to that VPC, and a main route table that sends internet-bound traffic to it.
//!
//! RULE: "when you create an AWS account, we create a default VPC for you in each AWS Region"
//! and the resources AWS creates with it include "an internet gateway and connect it to your
//! default VPC" and "a main route table for your default VPC with a route that sends all
//! traffic destined for the internet to the internet gateway" (Amazon VPC User Guide, "Default
//! VPCs"), so an account that created nothing already holds that gateway and that route, while
//! a VPC the caller created holds neither until the caller makes them.
//!
//! The rows differ in how the VPC came to be: the ambient default VPC of the Region the
//! request is signed for, and a VPC the caller created in the same account. Every answer is
//! read over this service's own ec2Query wire, through the shared harness in
//! `crate::ec2_query`.

use crate::ec2_query::{call, element, elements, emulator, filters};

/// The region every request below is signed for.
const REGION: &str = "us-east-1";

/// The destination of the route that carries traffic off a VPC.
const INTERNET_DESTINATION: &str = "0.0.0.0/0";

/// The CIDR block of the VPC the second row creates.
const OWN_VPC_CIDR: &str = "10.75.0.0/16";

/// Drive one ec2Query action that must succeed, and answer its XML body.
async fn ec2(
    router: &smithy_server_runtime::MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "EC2 {action} must succeed, got {status} with body {body}"
    );
    body
}

/// Every `<item>…</item>` block of `xml`, in document order — one reported resource each.
fn items(xml: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<item>") {
        let after = &rest[start + "<item>".len()..];
        match after.find("</item>") {
            Some(end) => {
                found.push(after[..end].to_string());
                rest = &after[end + "</item>".len()..];
            }
            None => break,
        }
    }
    found
}

#[tokio::test]
async fn the_default_vpc_holds_an_internet_gateway_and_a_route_to_it() {
    let (router, _engine) = emulator();

    // The ambient default VPC of the Region, which this suite creates nothing for.
    let default_vpc = element(
        &ec2(
            &router,
            "DescribeVpcs",
            &filters(&[("isDefault", &["true"])]),
        )
        .await,
        "vpcId",
    )
    .expect("the Region's default VPC must report a vpcId");
    // And a VPC of the caller's own, which comes with neither.
    let own_vpc = element(
        &ec2(
            &router,
            "CreateVpc",
            &[("CidrBlock".to_string(), OWN_VPC_CIDR.to_string())],
        )
        .await,
        "vpcId",
    )
    .expect("a created VPC must report a vpcId");

    // (case, the VPC, whether it comes with an attached gateway and a default route to it)
    let cases: [(&str, &str, bool); 2] = [
        ("the account's default VPC", default_vpc.as_str(), true),
        ("a VPC the caller created", own_vpc.as_str(), false),
    ];

    for (case, vpc, comes_with_a_path) in cases {
        let gateways = ec2(
            &router,
            "DescribeInternetGateways",
            &filters(&[("attachment.vpc-id", &[vpc])]),
        )
        .await;
        let attached = elements(&gateways, "internetGatewayId");
        let tables = ec2(
            &router,
            "DescribeRouteTables",
            &filters(&[("vpc-id", &[vpc])]),
        )
        .await;
        // The default route of the VPC's route tables, as the gateway it points at.
        let routed_to: Option<String> = items(&tables)
            .into_iter()
            .find(|item| {
                elements(item, "destinationCidrBlock")
                    .iter()
                    .any(|block| block == INTERNET_DESTINATION)
            })
            .and_then(|item| elements(&item, "gatewayId").into_iter().next());

        if comes_with_a_path {
            assert_eq!(
                attached.len(),
                1,
                "case {case:?}: expected one internet gateway attached to {vpc}, got {gateways}"
            );
            assert_eq!(
                elements(&gateways, "state"),
                vec!["available".to_string()],
                "case {case:?}: expected the attachment reported available, got {gateways}"
            );
            assert_eq!(
                routed_to.as_deref(),
                attached.first().map(String::as_str),
                "case {case:?}: expected {INTERNET_DESTINATION} routed to the VPC's gateway, \
                 got {tables}"
            );
        } else {
            assert!(
                attached.is_empty(),
                "case {case:?}: expected no gateway attached to {vpc}, got {gateways}"
            );
            assert_eq!(
                routed_to, None,
                "case {case:?}: expected no route off the VPC, got {tables}"
            );
        }
    }
}
