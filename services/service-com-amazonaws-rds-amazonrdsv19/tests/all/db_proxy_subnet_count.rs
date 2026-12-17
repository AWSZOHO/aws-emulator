// SPDX-License-Identifier: CC0-1.0

//! How many subnets a DB proxy has to be placed in.
//!
//! RULE: a proxy has to be reachable in more than one Availability Zone, so the RDS Proxy
//! prerequisites publish "you must have at least two subnets in different Availability Zones"
//! for the VPC a proxy is created in: a `CreateDBProxy` naming fewer than two subnets is a
//! placement the service does not accept, and is refused HTTP 400 with the Query API's
//! `InvalidParameterCombination` and the sentence that states the minimum and the number the
//! request named. The count is a statement about the request's own parameters — no identifier
//! is at fault — so it is decided before any of them is resolved, and nothing is left behind:
//! the refused name reports no proxy afterwards.
//!
//! The rows differ along what the rule generalises over: how many subnets the request names
//! (one, two and three, so each side of the minimum and one past it are covered), the
//! `EngineFamily` behind the proxy — the families whose wire this emulator serves included, so
//! the refusal is asserted where a served create would have published a database-login endpoint
//! — the FORM of the identifiers (both the published 8- and 17-hexadecimal subnet id forms),
//! and whether the one subnet named is repeated.
//!
//! The sentence itself is read from the service rather than restated here
//! (`crate::state::too_few_proxy_subnets_message`), so this suite and the handler cannot drift;
//! the MINIMUM it states is asserted against the published one.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    too_few_proxy_subnets_message, MIN_SUBNETS_PER_DB_PROXY,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, text};

/// An IAM role ARN of the form `CreateDBProxy$RoleArn` takes.
const PROXY_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/rds-proxy";

/// Subnet ids of both published forms (`subnet-` and 8 or 17 lowercase hexadecimal
/// characters), which is what the count rule is asserted over: whichever form they take, it is
/// how MANY of them the request names that decides.
const SUBNET_IDS: [&str; 3] = [
    "subnet-0a1b2c3d",
    "subnet-0e4f5a6b7c8d9e0f1",
    "subnet-1b2c3d4e",
];

/// The class a request whose members cannot hold together is refused with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// `CreateDBProxy` for `name`, placed in `subnets` and asking for end-to-end IAM
/// authentication, which is what a create that names no `Auth` entry needs.
async fn create_proxy(
    router: &MultiServiceRouter,
    name: &str,
    engine_family: &str,
    subnets: &[&str],
) -> (u16, String) {
    let mut params: Vec<(String, String)> = vec![
        ("DBProxyName".to_string(), name.to_string()),
        ("EngineFamily".to_string(), engine_family.to_string()),
        ("RoleArn".to_string(), PROXY_ROLE_ARN.to_string()),
        ("DefaultAuthScheme".to_string(), "IAM_AUTH".to_string()),
    ];
    for (index, subnet) in subnets.iter().enumerate() {
        params.push((
            format!("VpcSubnetIds.member.{}", index + 1),
            (*subnet).to_string(),
        ));
    }
    call(router, "CreateDBProxy", &params).await
}

/// RULE: fewer subnets than the published minimum is a refusal naming the minimum and the
/// count, and the minimum itself — and more — is served.
#[tokio::test]
async fn a_proxy_create_naming_too_few_subnets_is_refused_and_creates_nothing() {
    let router = emulator();

    // (the case, the engine family, the subnets the create names)
    let refused: [(&str, &str, Vec<&str>); 4] = [
        ("one subnet, in the 8-hex id form", "MYSQL", vec![SUBNET_IDS[0]]),
        (
            "one subnet, in the 17-hex id form",
            "POSTGRESQL",
            vec![SUBNET_IDS[1]],
        ),
        (
            "one subnet, on the family this emulator opens no listener for",
            "SQLSERVER",
            vec![SUBNET_IDS[2]],
        ),
        // One subnet named twice is still one subnet the proxy could be placed in; what the
        // sentence reports is how many the request NAMED.
        (
            "the same subnet named twice",
            "MYSQL",
            vec![SUBNET_IDS[0], SUBNET_IDS[0]],
        ),
    ];

    for (index, (case, engine_family, subnets)) in refused.iter().enumerate() {
        let proxy = format!("emu-subnet-count-{index}");
        let answered = create_proxy(&router, &proxy, engine_family, subnets).await;
        let named = subnets.len();
        if named >= MIN_SUBNETS_PER_DB_PROXY {
            // The repeated row names two entries, so it is past the count and is served: the
            // rule is about the COUNT, and that row is here to show it is the count the
            // sentence reports rather than the distinct subnets.
            let created = expect_ok(case, answered);
            assert_eq!(
                text(&created, "DBProxyName"),
                proxy,
                "case {case:?}: expected the created proxy to be reported, got {created}"
            );
            continue;
        }
        let body = expect_error(case, answered, 400, INVALID_PARAMETER_COMBINATION);
        let expected = too_few_proxy_subnets_message(named);
        let message = text(&body, "Message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            message.contains(&MIN_SUBNETS_PER_DB_PROXY.to_string()),
            "case {case:?}: expected the sentence to state the minimum, got {message:?}"
        );
        // Nothing was left behind: the refused name reports no proxy at all.
        expect_error(
            case,
            call(&router, "DescribeDBProxies", &[("DBProxyName", &proxy)]).await,
            404,
            "DBProxyNotFoundFault",
        );
    }

    // The minimum itself, and one past it, are served — on every engine family.
    let served: [(&str, &str, Vec<&str>); 3] = [
        (
            "the two subnets the minimum asks for",
            "MYSQL",
            SUBNET_IDS[..MIN_SUBNETS_PER_DB_PROXY].to_vec(),
        ),
        (
            "one subnet past the minimum",
            "POSTGRESQL",
            SUBNET_IDS.to_vec(),
        ),
        (
            "the minimum on the family this emulator opens no listener for",
            "SQLSERVER",
            vec![SUBNET_IDS[1], SUBNET_IDS[2]],
        ),
    ];
    for (index, (case, engine_family, subnets)) in served.iter().enumerate() {
        let proxy = format!("emu-subnet-served-{index}");
        let created = expect_ok(
            case,
            create_proxy(&router, &proxy, engine_family, subnets).await,
        );
        assert_eq!(
            text(&created, "DBProxyName"),
            proxy,
            "case {case:?}: expected the created proxy to be reported, got {created}"
        );
        // …and it really is stored, which is what makes the refusals above a statement about
        // the count and not about the call.
        let reported = expect_ok(
            case,
            call(&router, "DescribeDBProxies", &[("DBProxyName", &proxy)]).await,
        );
        assert_eq!(
            text(&reported, "DBProxyName"),
            proxy,
            "case {case:?}: expected the stored proxy to be reported, got {reported}"
        );
    }
}
