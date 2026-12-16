// SPDX-License-Identifier: CC0-1.0

//! Both organization-level lists put the modelled `affectedAccountId` filter
//! into a cursor's scope through the ONE owner that states that filter
//! (`service_com_amazonaws_trustedadvisor_trustedadvisor::state::AffectedAccountFilter`),
//! driven over HTTP through the same `MultiServiceRouter` the emulator serves
//! with.
//!
//! The rule: a filter two reads share has ONE home that states both halves of it
//! — the test it makes on a row and the (name, value) pair it contributes to the
//! cursor scope — so the two reads cannot name one filter differently, and a
//! token issued by either read under one account filter resumes only that read
//! under that very filter.
//!
//! `affectedAccountId` is modelled identically on
//! `ListOrganizationRecommendationAccounts` and
//! `ListOrganizationRecommendationResources` (`AccountId`,
//! `length 12..12, pattern ^\d+$`:
//! `smithy_query(query="operation",operation="ListOrganizationRecommendationAccounts,ListOrganizationRecommendationResources",
//! model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")`),
//! and each read puts it in a position of its own: it is the accounts list's
//! whole filter set, and the LAST of the resources list's, whose other three
//! pairs `ResourceFilters` states. The reads below span both lists, several
//! 12-digit account values and the resource filters the pair sits behind, and
//! each one's issued cursor is unsealed with the issuing store's key and
//! compared against the scope that one owner builds — so a handler spelling the
//! pair itself, under another name or in another position, has nothing that
//! matches.
//!
//! The behavioural half is pinned beside it: the cursor resumes the read that
//! issued it, and the SAME read under another `affectedAccountId` — or under
//! none — refuses it with 400 `ValidationException`.
//!
//! Which rows each list keeps under that filter is pinned in
//! `tests/all/affected_account_filter.rs`; the injectivity of the scope encoding
//! in `tests/all/cursor_scope_encoding.rs`.
//!
//! Every call is made as an account whose support plan includes the Trusted
//! Advisor API; the gate ahead of every handler is pinned in
//! `tests/all/support_level_gate.rs`.

use service_com_amazonaws_trustedadvisor_trustedadvisor::state::{
    list_scope, scope_digest, service_state, AffectedAccountFilter, PageTokenKey, ResourceFilters,
    SupportPlan,
};
use service_common::page_tokens::sealed_page_cursor;
use smithy_server_runtime::MultiServiceRouter;

use crate::organization_recommendation_lifecycle::organization_recommendation_arn;
use crate::owning_account_from_arn::{enrol_member_account, member_recommendation_arn};
use crate::recommendation_loop::{call, emulator_on_plan, error_code, label};

/// The check both lists are read for: its recommendation is `priority`, the only
/// type with an organization recommendation, and it has three seeded resources
/// per member account — two of them `warning` and one `ok`. Source: the `SEED`
/// table in `src/state.rs`.
const CHECK: &str = "low-utilization-ec2-instances";

/// What separates a cursor's scope from the key it points at. Written out here
/// rather than shared with `src/state.rs`: this suite reads the halves of a
/// cursor the issuing store unseals for it, not a second copy of the crate's
/// encoding.
const CURSOR_SEPARATOR: char = '\u{1f}';

/// The member accounts whose rows the reads below page: the emulator's own (the
/// seeded member) and two enrolled ones, differing along the account value
/// itself — an unrelated id and one with leading zeros, each a 12-digit
/// `AccountId`.
fn member_accounts() -> Vec<&'static str> {
    vec![engine::EMULATOR_ACCOUNT_ID, "111122223333", "000000000012"]
}

/// Which organization-level list a read is taken of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    Accounts,
    Resources,
}

impl List {
    /// The modelled URI's last segment for this list.
    fn suffix(self) -> &'static str {
        match self {
            List::Accounts => "accounts",
            List::Resources => "resources",
        }
    }

    /// The list half of this read's cursor scope: the list's name and the
    /// organization recommendation it was taken under.
    fn scope_list(self, organization_arn: &str) -> String {
        match self {
            List::Accounts => format!("organizationRecommendationAccounts/{organization_arn}"),
            List::Resources => format!("organizationRecommendationResources/{organization_arn}"),
        }
    }
}

/// One read: the list, the resource filters the request names (none of them on
/// the accounts list, which models none), and the `affectedAccountId` it names.
struct Read {
    name: &'static str,
    list: List,
    status: Option<&'static str>,
    exclusion_status: Option<&'static str>,
    region_code: Option<&'static str>,
    account: Option<&'static str>,
}

impl Read {
    /// This read's query string, with `maxResults=1` so the read truncates and
    /// hands back a cursor, under `account` in place of the one the row names.
    fn query(&self, account: Option<&str>) -> String {
        let mut query = "?maxResults=1".to_string();
        for (name, value) in [
            ("status", self.status),
            ("exclusionStatus", self.exclusion_status),
            ("regionCode", self.region_code),
        ] {
            if let Some(value) = value {
                query.push_str(&format!("&{name}={value}"));
            }
        }
        if let Some(account) = account {
            query.push_str(&format!("&affectedAccountId={account}"));
        }
        query
    }

    /// The cursor scope this read is taken under, built from the ONE owner of
    /// the `affectedAccountId` filter — spliced into the position each list puts
    /// it in, which is the whole of the accounts list's scope and the last pair
    /// of the resources list's — as the fixed-width stand-in a token carries a
    /// scope as.
    fn expected_scope(&self, organization_arn: &str) -> String {
        let affected_account = AffectedAccountFilter {
            affected_account_id: self.account,
        };
        let list = self.list.scope_list(organization_arn);
        let scope = match self.list {
            List::Accounts => list_scope(&list, &affected_account.scope()),
            List::Resources => {
                let filters = ResourceFilters {
                    status: self.status,
                    exclusion_status: self.exclusion_status,
                    region_code: self.region_code,
                };
                let mut pairs = filters.scope();
                pairs.extend(affected_account.scope());
                list_scope(&list, &pairs)
            }
        };
        scope_digest(&scope)
    }
}

/// The reads driven below: each list under each member account (so the pair's
/// VALUE is spanned), each list with no account at all (so the absent filter
/// contributes nothing), and the resources list with the filters the pair sits
/// behind in force (so its POSITION is spanned too).
fn reads() -> Vec<Read> {
    let plain = |name, list, account| Read {
        name,
        list,
        status: None,
        exclusion_status: None,
        region_code: None,
        account,
    };
    let mut reads = vec![
        plain(
            "the accounts list with no affectedAccountId",
            List::Accounts,
            None,
        ),
        plain(
            "the resources list with no affectedAccountId",
            List::Resources,
            None,
        ),
    ];
    for account in member_accounts() {
        reads.push(plain(
            "the accounts list under one account",
            List::Accounts,
            Some(account),
        ));
        reads.push(plain(
            "the resources list under one account",
            List::Resources,
            Some(account),
        ));
    }
    // The resources list's own filters, in force behind the shared pair: the two
    // `warning` resources each member account holds, and all three of them under
    // the exclusion status they carry. Source: the `SEED` table in
    // `src/state.rs`.
    reads.push(Read {
        name: "the resources list under a status filter and one account",
        list: List::Resources,
        status: Some("warning"),
        exclusion_status: None,
        region_code: None,
        account: Some("111122223333"),
    });
    reads.push(Read {
        name: "the resources list under an exclusionStatus filter and one account",
        list: List::Resources,
        status: None,
        exclusion_status: Some("included"),
        region_code: None,
        account: Some("000000000012"),
    });
    reads
}

/// The `affectedAccountId` values that make a DIFFERENT read of the same list:
/// the filter dropped, and another member account in its place.
fn contrasting_accounts(account: Option<&str>) -> Vec<Option<&'static str>> {
    match account {
        None => vec![Some("111122223333")],
        Some("111122223333") => vec![None, Some("000000000012")],
        Some(_) => vec![None, Some("111122223333")],
    }
}

/// A mounted emulator holding TWO member recommendations for each account of
/// [`member_accounts`] under [`CHECK`]'s organization recommendation, so the
/// accounts list truncates at `maxResults=1` under every account filter below
/// and hands back a cursor of its own — together with the secret that store
/// seals its cursors under.
///
/// Written straight into the store: Trusted Advisor models no operation that
/// enrols a member account or produces a check result, exactly as the sibling
/// suites write one.
fn emulator_with_two_members_per_account() -> (MultiServiceRouter, PageTokenKey) {
    let (router, engine) = emulator_on_plan(SupportPlan::Business);
    for account in member_accounts()
        .into_iter()
        .filter(|account| *account != engine::EMULATOR_ACCOUNT_ID)
    {
        enrol_member_account(&engine, CHECK, account);
    }

    let state = service_state(&*engine).expect("the in-memory engine carries this service's state");
    let mut state = state.lock();
    let mut seconds = Vec::new();
    for account in member_accounts() {
        let member_arn = member_recommendation_arn(account, CHECK);
        let mut second = state
            .recommendations
            .get(&member_arn)
            .cloned()
            .unwrap_or_else(|| panic!("case setup: no member recommendation for {account}"));
        second.id = format!("{}-second", second.id);
        second.arn = format!("{member_arn}-second");
        seconds.push(second.arn.clone());
        state.recommendations.insert(second.arn.clone(), second);
    }
    state
        .organization_recommendations
        .get_mut(&organization_recommendation_arn(CHECK))
        .expect("the seeded store holds this check's organization recommendation")
        .member_recommendation_arns
        .extend(seconds);
    let store_key = state.page_token_key();
    drop(state);
    (router, store_key)
}

#[tokio::test]
async fn both_organization_lists_scope_their_cursors_through_the_one_affected_account_filter() {
    let (router, store_key) = emulator_with_two_members_per_account();
    let organization = organization_recommendation_arn(CHECK);
    let base = format!("/v1/organization-recommendations/{}", label(&organization));

    for read in reads() {
        let case = format!("{} ({:?})", read.name, read.account);
        let path = format!("{base}/{}{}", read.list.suffix(), read.query(read.account));

        // The read's own first page, truncated to one row so it hands back a
        // cursor of its own.
        let (status, page) = call(&router, "GET", &path, None).await;
        assert_eq!(
            status, 200,
            "case {case}: expected 200 from the issuing read, got {status} with {page}"
        );
        let issued = page["nextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case}: expected a nextToken on a truncated page, got {page}")
            })
            .to_string();

        // The scope that cursor was sealed under, read back with the issuing
        // store's key: the one the shared owner builds for this read, pair for
        // pair and in this list's own order.
        let cursor = sealed_page_cursor(&store_key, &issued).unwrap_or_else(|| {
            panic!("case {case}: expected the issuing store's key to unseal {issued:?}")
        });
        let (scope, _key) = cursor.split_once(CURSOR_SEPARATOR).unwrap_or_else(|| {
            panic!("case {case}: expected a cursor of a scope and a key, got {cursor:?}")
        });
        let expected = read.expected_scope(&organization);
        assert_eq!(
            scope, expected,
            "case {case}: expected the cursor scope the shared affectedAccountId filter builds, \
             {expected:?}, got {scope:?}"
        );

        // The cursor resumes the read that issued it.
        let (status, resumed) = call(
            &router,
            "GET",
            &format!("{path}&nextToken={}", label(&issued)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: expected the issued cursor to resume the read, got {status} with \
             {resumed}"
        );

        // And the SAME read under another account filter refuses it: the pair
        // the owner contributes is part of what the token is authenticated
        // against.
        for other in contrasting_accounts(read.account) {
            let other_path = format!(
                "{base}/{}{}&nextToken={}",
                read.list.suffix(),
                read.query(other),
                label(&issued)
            );
            let (status, refused) = call(&router, "GET", &other_path, None).await;
            assert_eq!(
                status, 400,
                "case {case} replayed under affectedAccountId {other:?}: expected 400, got \
                 {status} with {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ValidationException",
                "case {case} replayed under affectedAccountId {other:?}: expected a \
                 ValidationException, got {refused}"
            );
        }
    }
}
