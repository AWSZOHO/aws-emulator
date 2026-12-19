// SPDX-License-Identifier: CC0-1.0

//! A KEY PAIR and the resources A LAUNCH NAMES belong to ONE Region, driven over the wire the
//! service speaks (`ec2Query`, through the shared [`super::ec2_query`] harness, which carries
//! the Region in the SigV4 `Credential=` scope of every call).
//!
//! The rule under test: EC2 is a regional service reached through a regional endpoint, so a
//! resource it holds belongs to the Region it was created in and a request signed for another
//! Region resolves none of them — an id or a name of another Region's resource names nothing
//! there, and is answered with that resource kind's own absent-resource refusal rather than
//! served. Two consequences this suite asserts:
//!
//! 1. a key pair is a resource of its Region: it is reported, resolved and deleted only there,
//!    and a key pair NAME is unique within a Region rather than across the account, so one name
//!    names a different key pair in each Region;
//! 2. a launch resolves every resource it names — its subnet, its security groups and its key
//!    pair — within the Region it was signed for, and launches nothing when one of them belongs
//!    to another Region.
//!
//! Every table row is a distinct input along what the rule generalises over: which pair of
//! Regions, which operation created the key pair (generated or imported), which selector the
//! request names it by (id or name), and which of the launch's resources is the foreign one.
//!
//! [`super::region_scoped_state`] asserts the same rule for the VPC-shaped resources and the
//! instance; this suite is the key-pair and launch half of it. [`super::key_pairs`] and
//! [`super::import_key_pair`] cover what those operations do within one Region.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};
use super::import_key_pair::{import_params, openssh_line, rsa_blob};
use super::wire::{param, Param};

/// The Regions every table here is crossed over: three Regions of the commercial partition the
/// account can use without opting in, of differing code shapes. Each is checked against every
/// other, so "visible in its own Region only" is asserted in both directions.
const REGIONS: [&str; 3] = ["us-east-1", "us-west-2", "eu-west-1"];

/// The image every launch here names; which image an instance came from has no bearing on
/// which Region holds the resources the launch names.
const AMI: &str = "ami-0123456789abcdef0";

/// A PREVIOUS-generation instance type, which every Availability Zone of a Region offers, so a
/// launch of this suite is refused for its REGION rather than for its zone's offerings.
const EVERYWHERE_TYPE: &str = "m1.small";

/// The code EC2 answers for a key pair a request named that the Region holds none of.
const INVALID_KEY_PAIR_NOT_FOUND: &str = "InvalidKeyPair.NotFound";

/// One `action` call signed for `region` that has to succeed, and the body it answered.
async fn ok(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[Param],
) -> String {
    let (status, body) = call(router, region, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action} in {region}, got {status} with body \
         {body}"
    );
    body
}

/// The one element `name` of a body, or a panic naming the case.
fn only(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: expected a <{name}> in {body}"))
}

/// Assert that `action`, signed for `region`, was refused HTTP 400 with `code` and exactly
/// `message`.
async fn refused(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[Param],
    code: &str,
    message: &str,
) {
    let (status, body) = call(router, region, action, params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {action} in {region}, got {status} with body \
         {body}"
    );
    let actual_code = error_code(&body);
    assert_eq!(
        actual_code, code,
        "case {case:?}: expected the code {code:?} from {action}, got {actual_code:?} in {body}"
    );
    let actual_message = error_message(&body);
    assert_eq!(
        actual_message, message,
        "case {case:?}: expected the message {message:?}, got {actual_message:?}"
    );
}

/// How a key pair of a row came to exist: EC2 mints both kinds, and both are resources of the
/// Region the call that made them was signed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// `CreateKeyPair`, which generates the key.
    Generated,
    /// `ImportKeyPair`, which takes the caller's own public key.
    Imported,
}

impl Origin {
    /// The operation that creates a key pair this way.
    fn action(self) -> &'static str {
        match self {
            Self::Generated => "CreateKeyPair",
            Self::Imported => "ImportKeyPair",
        }
    }

    /// The members an operation of this kind needs beside the name. An import carries one
    /// `ssh-rsa` public key, built and encoded for the wire by [`super::import_key_pair`]'s own
    /// builders, with `seed` distinguishing one row's key from another's.
    fn params(self, key_name: &str, seed: u8) -> Vec<Param> {
        match self {
            Self::Generated => vec![param("KeyName", key_name)],
            Self::Imported => import_params(
                key_name,
                &openssh_line("ssh-rsa", &rsa_blob(2048, seed), "imported"),
                &[],
            ),
        }
    }
}

/// Create the key pair named `key_name` in `region`, by `origin`, and answer its id.
async fn create_key_pair(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    origin: Origin,
    key_name: &str,
    seed: u8,
) -> String {
    let params = origin.params(key_name, seed);
    let body = ok(case, router, region, origin.action(), &params).await;
    only(case, &body, "keyPairId")
}

/// Every ordered pair of distinct Regions of [`REGIONS`], with an index that makes each pair's
/// resources distinguishable.
fn region_pairs() -> Vec<(usize, &'static str, &'static str)> {
    let mut pairs = Vec::new();
    for home in REGIONS {
        for other in REGIONS {
            if home != other {
                pairs.push((pairs.len(), home, other));
            }
        }
    }
    pairs
}

// ---------------------------------------------------------------------------
// 1: a key pair is a resource of its own Region
// ---------------------------------------------------------------------------

/// A key pair created in one Region is invisible from every other: a describe narrowed by its
/// name or its id is refused `InvalidKeyPair.NotFound` there, and an unfiltered describe in
/// another Region does not carry it while the one in its own Region does.
///
/// The rows cross every ordered pair of Regions with both operations that mint a key pair and
/// both selectors a request may name one by.
#[tokio::test]
async fn a_key_pair_is_visible_only_in_the_region_that_created_it() {
    let (router, _engine) = super::ec2_query::emulator();

    for (index, home, other) in region_pairs() {
        for origin in [Origin::Generated, Origin::Imported] {
            let key_name = format!("kp-{index}-{origin:?}");
            let case = format!("{origin:?} {key_name} of {home} read in {other}");
            let seed = u8::try_from(index).unwrap_or_default().wrapping_add(1);
            let key_pair_id =
                create_key_pair(&case, &router, home, origin, &key_name, seed).await;

            // Narrowed by NAME: the name names no key pair of the other Region at all.
            refused(
                &format!("{case}, by name"),
                &router,
                other,
                "DescribeKeyPairs",
                &[param("KeyName.1", &key_name)],
                INVALID_KEY_PAIR_NOT_FOUND,
                &format!("The key pair '{key_name}' does not exist"),
            )
            .await;
            // Narrowed by ID: the same class, worded for the parameter the id arrived in.
            refused(
                &format!("{case}, by id"),
                &router,
                other,
                "DescribeKeyPairs",
                &[param("KeyPairId.1", &key_pair_id)],
                INVALID_KEY_PAIR_NOT_FOUND,
                &format!("The keyPairId '{key_pair_id}' does not exist"),
            )
            .await;

            // Unfiltered, in each direction.
            let elsewhere = ok(&case, &router, other, "DescribeKeyPairs", &[]).await;
            assert!(
                !elements(&elsewhere, "keyPairId").contains(&key_pair_id),
                "case {case:?}: expected {other} to report no key pair {key_pair_id}, got \
                 {elsewhere}"
            );
            let at_home = ok(&case, &router, home, "DescribeKeyPairs", &[]).await;
            assert!(
                elements(&at_home, "keyPairId").contains(&key_pair_id),
                "case {case:?}: expected {home} to report the key pair {key_pair_id}, got \
                 {at_home}"
            );
        }
    }
}

/// A key pair NAME is unique within a Region, not across the account: the same name is created
/// in every Region, each time as a DIFFERENT key pair, and a second create of it in a Region
/// that already holds one is refused `InvalidKeyPair.Duplicate`.
#[tokio::test]
async fn one_key_pair_name_is_held_independently_in_each_region() {
    let (router, _engine) = super::ec2_query::emulator();

    // The one name every Region is asked for.
    const SHARED_NAME: &str = "estate-wide";

    let mut minted: Vec<(&str, String)> = Vec::new();
    for (index, region) in REGIONS.iter().enumerate() {
        let case = format!("{SHARED_NAME} in {region}");
        let seed = u8::try_from(index).unwrap_or_default().wrapping_add(40);
        // Alternating the operation, so neither writer is the only one that scopes its create.
        let origin = match index % 2 {
            0 => Origin::Generated,
            _ => Origin::Imported,
        };
        let key_pair_id = create_key_pair(&case, &router, region, origin, SHARED_NAME, seed).await;
        assert!(
            !minted.iter().any(|(_, held)| *held == key_pair_id),
            "case {case:?}: expected a key pair of its own, got the id {key_pair_id} another \
             Region already holds"
        );
        minted.push((region, key_pair_id));
    }

    for (region, key_pair_id) in &minted {
        let case = format!("{SHARED_NAME} resolved in {region}");
        // The name resolves to THIS Region's key pair, and to no other.
        let body = ok(
            &case,
            &router,
            region,
            "DescribeKeyPairs",
            &[param("KeyName.1", SHARED_NAME)],
        )
        .await;
        assert_eq!(
            elements(&body, "keyPairId"),
            vec![key_pair_id.clone()],
            "case {case:?}: expected exactly the key pair {key_pair_id}, got {body}"
        );
        // And a second create of the name in the SAME Region is the duplicate it is.
        let (status, duplicate) = call(
            &router,
            region,
            "CreateKeyPair",
            &[param("KeyName", SHARED_NAME)],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a duplicate create to be refused, got {status} with \
             {duplicate}"
        );
        assert_eq!(
            error_code(&duplicate),
            "InvalidKeyPair.Duplicate",
            "case {case:?}: expected the duplicate code, got {duplicate}"
        );
    }
}

/// A delete signed for another Region removes nothing: it reports the success a delete of a key
/// pair EC2 holds none of reports — with no id, because none was removed — and the key pair is
/// still there in its own Region, where the delete then takes it away.
///
/// The rows are the two selectors a delete may name a key pair by.
#[tokio::test]
async fn a_delete_in_another_region_removes_nothing() {
    let (router, _engine) = super::ec2_query::emulator();

    for (index, home, other) in region_pairs() {
        for by_id in [false, true] {
            let key_name = format!("doomed-{index}-{by_id}");
            let case = format!("{key_name} of {home} deleted from {other}, by_id={by_id}");
            let seed = u8::try_from(index).unwrap_or_default().wrapping_add(80);
            let key_pair_id =
                create_key_pair(&case, &router, home, Origin::Generated, &key_name, seed).await;
            let selector = match by_id {
                true => param("KeyPairId", &key_pair_id),
                false => param("KeyName", &key_name),
            };

            let elsewhere = ok(
                &case,
                &router,
                other,
                "DeleteKeyPair",
                ::std::slice::from_ref(&selector),
            )
            .await;
            assert_eq!(
                element(&elsewhere, "return").as_deref(),
                Some("true"),
                "case {case:?}: expected a delete of a key pair this Region holds none of to \
                 report success, got {elsewhere}"
            );
            assert_eq!(
                element(&elsewhere, "keyPairId"),
                None,
                "case {case:?}: expected no key pair to be reported removed, got {elsewhere}"
            );

            // Still readable in its own Region, by both selectors.
            let held = ok(
                &case,
                &router,
                home,
                "DescribeKeyPairs",
                &[param("KeyPairId.1", &key_pair_id)],
            )
            .await;
            assert_eq!(
                elements(&held, "keyPairId"),
                vec![key_pair_id.clone()],
                "case {case:?}: expected {home} to still hold {key_pair_id}, got {held}"
            );

            // The same delete in its OWN Region does remove it.
            let removed = ok(&case, &router, home, "DeleteKeyPair", &[selector]).await;
            assert_eq!(
                element(&removed, "keyPairId").as_deref(),
                Some(key_pair_id.as_str()),
                "case {case:?}: expected the delete at home to report {key_pair_id}, got \
                 {removed}"
            );
            refused(
                &format!("{case}, after the delete at home"),
                &router,
                home,
                "DescribeKeyPairs",
                &[param("KeyName.1", &key_name)],
                INVALID_KEY_PAIR_NOT_FOUND,
                &format!("The key pair '{key_name}' does not exist"),
            )
            .await;
        }
    }
}

// ---------------------------------------------------------------------------
// 2: a launch resolves what it names in its own Region
// ---------------------------------------------------------------------------

/// The resources one Region holds for the launch table: a VPC, a subnet of it, a security group
/// of it and a key pair of that Region.
#[derive(Debug, Clone)]
struct RegionalLaunchResources {
    region: &'static str,
    vpc_id: String,
    subnet_id: String,
    group_id: String,
    key_name: String,
}

/// Create those resources in `region`, through the operations a client would use.
async fn create_launch_resources(
    router: &MultiServiceRouter,
    region: &'static str,
    index: usize,
) -> RegionalLaunchResources {
    let case = format!("the launch resources of {region}");
    let cidr = format!("10.{}.0.0/16", 100 + index);
    let vpc_id = only(
        &case,
        &ok(&case, router, region, "CreateVpc", &[param("CidrBlock", &cidr)]).await,
        "vpcId",
    );
    // The Region's first Availability Zone, read from the service's own facts about the Region
    // rather than spelled out here, so a launch is in a zone that offers every instance type.
    let zone = ec2::state::availability_zones_in_region(region)[0]
        .zone_name
        .clone();
    let subnet_id = only(
        &case,
        &ok(
            &case,
            router,
            region,
            "CreateSubnet",
            &[
                param("VpcId", &vpc_id),
                param("CidrBlock", &cidr.replace("/16", "/24")),
                param("AvailabilityZone", &zone),
            ],
        )
        .await,
        "subnetId",
    );
    let group_id = only(
        &case,
        &ok(
            &case,
            router,
            region,
            "CreateSecurityGroup",
            &[
                param("VpcId", &vpc_id),
                param("GroupName", &format!("launch-{region}")),
                param("GroupDescription", "regional"),
            ],
        )
        .await,
        "groupId",
    );
    let key_name = format!("launch-key-{region}");
    create_key_pair(
        &case,
        router,
        region,
        Origin::Generated,
        &key_name,
        u8::try_from(index).unwrap_or_default().wrapping_add(120),
    )
    .await;
    RegionalLaunchResources {
        region,
        vpc_id,
        subnet_id,
        group_id,
        key_name,
    }
}

/// A launch refuses a subnet, a security group or a key pair of another Region as the absent
/// resource it is, and launches nothing; the same launch made of its own Region's resources
/// succeeds.
///
/// The rows cross every ordered pair of Regions with each of the three resources a launch names,
/// so no single foreign reference is the specification.
#[tokio::test]
async fn a_launch_refuses_the_resources_of_another_region() {
    let (router, _engine) = super::ec2_query::emulator();

    let mut held: Vec<RegionalLaunchResources> = Vec::new();
    for (index, region) in REGIONS.iter().enumerate() {
        held.push(create_launch_resources(&router, region, index).await);
    }

    for home in &held {
        for other in held.iter().filter(|other| other.region != home.region) {
            // (which resource the launch takes from `home`, the members it sends, the code and
            // the sentence EC2 answers)
            let cases: [(&str, Vec<Param>, &str, String); 3] = [
                (
                    "another Region's subnet",
                    vec![param("SubnetId", &home.subnet_id)],
                    "InvalidSubnetID.NotFound",
                    format!("The subnet ID '{}' does not exist", home.subnet_id),
                ),
                (
                    // Its own subnet, so the group is the only foreign reference: the group is
                    // resolved in the VPC the launch is placed in, which is the VPC the
                    // sentence names.
                    "another Region's security group",
                    vec![
                        param("SubnetId", &other.subnet_id),
                        param("SecurityGroupId.1", &home.group_id),
                    ],
                    "InvalidGroup.NotFound",
                    format!(
                        "The security group '{}' does not exist in VPC '{}'",
                        home.group_id, other.vpc_id
                    ),
                ),
                (
                    "another Region's key pair",
                    vec![
                        param("SubnetId", &other.subnet_id),
                        param("KeyName", &home.key_name),
                    ],
                    INVALID_KEY_PAIR_NOT_FOUND,
                    format!("The key pair '{}' does not exist", home.key_name),
                ),
            ];

            for (foreign, members, code, message) in cases {
                let case = format!("{foreign} of {} in {}", home.region, other.region);
                let mut params = vec![
                    param("ImageId", AMI),
                    param("MinCount", "1"),
                    param("MaxCount", "1"),
                    param("InstanceType", EVERYWHERE_TYPE),
                ];
                params.extend(members);
                refused(
                    &case,
                    &router,
                    other.region,
                    "RunInstances",
                    &params,
                    code,
                    &message,
                )
                .await;
            }
        }

        // The same launch made entirely of this Region's own resources succeeds, so the
        // refusals above are about the REGION the resources belong to and not about the
        // members themselves.
        let case = format!("the launch of {}'s own resources", home.region);
        let launched = ok(
            &case,
            &router,
            home.region,
            "RunInstances",
            &[
                param("ImageId", AMI),
                param("MinCount", "1"),
                param("MaxCount", "1"),
                param("InstanceType", EVERYWHERE_TYPE),
                param("SubnetId", &home.subnet_id),
                param("SecurityGroupId.1", &home.group_id),
                param("KeyName", &home.key_name),
            ],
        )
        .await;
        let instance_id = only(&case, &launched, "instanceId");

        // Exactly one instance exists in this Region: nothing the refused launches named was
        // stored.
        let described = ok(&case, &router, home.region, "DescribeInstances", &[]).await;
        assert_eq!(
            elements(&described, "instanceId"),
            vec![instance_id.clone()],
            "case {case:?}: expected only the accepted launch's instance {instance_id}, got \
             {described}"
        );
    }
}
