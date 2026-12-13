// SPDX-License-Identifier: CC0-1.0

//! Phone numbers: the record one lease leaves behind, and the lifecycle that record goes
//! through.
//!
//! A leased number is not usable the instant it is asked for: `RequestPhoneNumber` answers
//! it in the non-terminal [`NUMBER_PENDING`] status and it reaches [`NUMBER_ACTIVE`]
//! [`NUMBER_PROVISIONING_SPAN`] later, without anybody asking. What it costs
//! ([`monthly_leasing_price`]) and how fast it may send ([`PhoneNumberRecord::messaging_limits`])
//! follow from the kind of number it is, not from the request that asked for it. While it is
//! an origination identity of a pool it carries that pool's id, and it cannot be released
//! until it is taken back out; a release reports it in the terminal [`NUMBER_DELETED`]
//! status.

use std::time::Duration;

use super::*;
use crate::ops::types::MessagingLimits;

/// The `NumberStatus` a number this emulator leases is handed back in: provisioning is a
/// span, not an instant, so a fresh lease is reported as still coming up and a client that
/// waits for a usable number has something to wait for.
pub const NUMBER_PENDING: &str = "PENDING";

/// The `NumberStatus` a provisioned number is in: it is reached
/// [`NUMBER_PROVISIONING_SPAN`] after the request, whether or not anybody asks.
pub const NUMBER_ACTIVE: &str = "ACTIVE";

/// The terminal `NumberStatus` a released number is reported in, which is also why a
/// released record is no longer one the account holds.
pub const NUMBER_DELETED: &str = "DELETED";

/// How long after `RequestPhoneNumber` a number is reported as [`NUMBER_ACTIVE`].
///
/// The transition is the clock's, owed this long after the request whether or not anybody
/// asks, so the instant it falls due is derived from the record's
/// [`PhoneNumberRecord::created_timestamp`] and a read materialises what is already owed
/// ([`ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State::settle_phone_number_provisioning`]).
/// Nothing sleeps for it: the span is this emulator's own and is short enough that a caller
/// polling the number sees both statuses.
pub const NUMBER_PROVISIONING_SPAN: Duration = Duration::from_secs(3);

/// The monthly lease price, in US dollars, of one kind of phone number in one country.
///
/// `MonthlyLeasingPrice` is "the price, in US dollars, to lease the phone number"
/// (`PhoneNumberInformation$MonthlyLeasingPrice`), which AWS publishes per number type per
/// country rather than per leased number — so the figure a lease reports is looked up here
/// from the `NumberType` and the ISO country code it was leased for. The rows are the
/// published United States prices of the five `NumberType` values
/// (`smithy_query(query="shape",shape="NumberType")`), from the AWS End User Messaging SMS
/// price list; a short code is the one number type `RequestPhoneNumber` cannot ask for
/// (`RequestableNumberType` omits it) but `PhoneNumberInformation` can report.
const MONTHLY_LEASE_PRICES: &[(&str, &str, &str)] = &[
    ("LONG_CODE", "US", "1.00"),
    ("SIMULATOR", "US", "1.00"),
    ("TEN_DLC", "US", "2.00"),
    ("TOLL_FREE", "US", "2.00"),
    ("SHORT_CODE", "US", "995.00"),
];

/// The country whose published prices [`MONTHLY_LEASE_PRICES`] carries, and the fallback a
/// lease in another country is priced at: AWS publishes a lease price per country it sells
/// each number type in, and this emulator carries one country's price list, so a number
/// leased elsewhere reports that type's price rather than a figure nothing published.
const PRICED_COUNTRY: &str = "US";

/// What a number type the price list carries no row for costs. Every `NumberType` has a
/// row, so this is reached only by a type the model does not declare.
const UNPRICED: &str = "0.00";

/// The monthly lease price of a number of `number_type` leased for `iso_country_code`, as
/// the US-dollar amount `MonthlyLeasingPrice` is documented to carry.
///
/// The exact country's published price when the price list carries one, otherwise that
/// type's price in [`PRICED_COUNTRY`].
pub fn monthly_leasing_price(number_type: &str, iso_country_code: &str) -> String {
    let price = |country: &str| {
        MONTHLY_LEASE_PRICES
            .iter()
            .find(|(priced_type, priced_country, _)| {
                *priced_type == number_type && *priced_country == country
            })
            .map(|(_, _, price)| *price)
    };
    price(iso_country_code)
        .or_else(|| price(PRICED_COUNTRY))
        .unwrap_or(UNPRICED)
        .to_string()
}

/// The send rate, in messages per second, a number of one type is allowed.
///
/// `MessagingLimits$RateLimits` is "the maximum send rate for each supported capability, in
/// messages per second", and that rate is a property of the route the number is on: AWS
/// publishes one message throughput per number type, which every capability of that number
/// sends over. The rows are the published United States throughputs of the five `NumberType`
/// values; a 10DLC number's throughput is raised by the campaign registration behind it,
/// which this emulator records nothing for, so its unregistered rate is reported.
const SEND_RATES_PER_SECOND: &[(&str, i64)] = &[
    ("LONG_CODE", 1),
    ("SIMULATOR", 1),
    ("TEN_DLC", 1),
    ("TOLL_FREE", 3),
    ("SHORT_CODE", 100),
];

/// The rate a number type the table carries no row for sends at. Every `NumberType` has a
/// row, so this is reached only by a type the model does not declare.
const DEFAULT_SEND_RATE_PER_SECOND: i64 = 1;

/// The send rate, in messages per second, of a number of `number_type`.
pub fn send_rate_per_second(number_type: &str) -> i64 {
    SEND_RATES_PER_SECOND
        .iter()
        .find(|(rated_type, _)| *rated_type == number_type)
        .map_or(DEFAULT_SEND_RATE_PER_SECOND, |(_, rate)| *rate)
}

/// A stored origination phone number.
#[derive(Debug, Clone)]
pub struct PhoneNumberRecord {
    pub id: String,
    pub arn: String,
    /// E.164, as `PhoneNumber` (`^\+?[1-9][0-9]{1,18}$`) requires.
    pub phone_number: String,
    pub status: String,
    pub iso_country_code: String,
    pub message_type: String,
    pub number_capabilities: Vec<String>,
    pub number_type: String,
    pub monthly_leasing_price: String,
    pub two_way_enabled: bool,
    pub two_way_channel_arn: Option<String>,
    pub two_way_channel_role: Option<String>,
    pub self_managed_opt_outs_enabled: bool,
    pub opt_out_list_name: String,
    pub international_sending_enabled: bool,
    pub deletion_protection_enabled: bool,
    pub pool_id: Option<String>,
    pub registration_id: Option<String>,
    pub tags: Vec<Tag>,
    /// The keyword configurations this number holds, keyed by [`keyword_key`] so one
    /// keyword is held once however it is spelled, and a `BTreeMap` so a read walks them
    /// in a stable order a page boundary can be taken in.
    ///
    /// A keyword belongs to the origination identity it was put on, so it is held ON the
    /// record: releasing the number takes its keywords with it. Bounded by
    /// [`MAX_KEYWORDS_PER_ORIGINATION_IDENTITY`], enforced by `PutKeyword`.
    pub keywords: BTreeMap<String, KeywordRecord>,
    pub created_timestamp: SystemTime,
    /// Which lease this is, from the store's monotonic counter: the order the account
    /// leased its numbers in, which the minted `PhoneNumberId` deliberately says
    /// nothing about. Read by [`ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State::default_origination_identity`],
    /// the one answer that depends on which number came first.
    pub lease_sequence: u64,
}

impl PhoneNumberRecord {
    /// The record's value for one `PhoneNumberFilterName`, or `None` when the record
    /// carries no value for that attribute (so no filter value can match it).
    ///
    /// The names are exactly the model's `PhoneNumberFilterName` enum, re-exported as
    /// [`crate::ops::types::PHONE_NUMBER_FILTER_NAME_VALUES`]; `number-capability` is
    /// multi-valued, which is why this answers a list.
    pub fn filterable(&self, name: &str) -> Option<Vec<String>> {
        let single = |value: String| Some(vec![value]);
        match name {
            "status" => single(self.status.clone()),
            "iso-country-code" => single(self.iso_country_code.clone()),
            "message-type" => single(self.message_type.clone()),
            "number-capability" => Some(self.number_capabilities.clone()),
            "number-type" => single(self.number_type.clone()),
            "two-way-enabled" => single(self.two_way_enabled.to_string()),
            "self-managed-opt-outs-enabled" => single(self.self_managed_opt_outs_enabled.to_string()),
            "opt-out-list-name" => single(self.opt_out_list_name.clone()),
            "deletion-protection-enabled" => single(self.deletion_protection_enabled.to_string()),
            "two-way-channel-arn" => self.two_way_channel_arn.clone().map(|arn| vec![arn]),
            _ => None,
        }
    }

    /// When this lease's provisioning falls due, so a read can materialise the transition
    /// to [`NUMBER_ACTIVE`] the clock already owes.
    pub fn active_at(&self) -> SystemTime {
        self.created_timestamp + NUMBER_PROVISIONING_SPAN
    }

    /// The messaging limits this number sends under: one rate limit per capability it
    /// holds, each the number type's send rate ([`send_rate_per_second`]).
    ///
    /// `MessagingLimits$DailyMessageCaps` is an advisory per-provider cap that "is omitted
    /// when no daily cap applies"; this emulator applies none, so no cap is reported rather
    /// than a figure nothing enforces.
    pub fn messaging_limits(&self) -> MessagingLimits {
        let rate = send_rate_per_second(&self.number_type);
        let rate_limits: HashMap<String, i64> = self
            .number_capabilities
            .iter()
            .map(|capability| (capability.clone(), rate))
            .collect();
        MessagingLimits {
            rate_limits: Some(rate_limits),
            daily_message_caps: None,
        }
    }
}

impl ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State {
    /// Lease one phone number into the store and answer its `PhoneNumberId`.
    ///
    /// The ONE place a lease is minted: the `PhoneNumberId` is drawn through
    /// [`unused_minted_id`] and the ARN is built from it, while the synthetic E.164
    /// number comes from the monotonic [`Self::next_sequence`], so no two leases collide on
    /// either; and every member a fresh lease does not get from its request starts at
    /// the value the model declares as that member's default. A caller-driven lease
    /// overwrites the optional members on the stored record afterwards.
    pub fn lease_phone_number(
        &mut self,
        region: &str,
        iso_country_code: String,
        message_type: String,
        number_capabilities: Vec<String>,
        number_type: String,
        now: SystemTime,
    ) -> String {
        let sequence = self.next_sequence();
        let id = unused_minted_id(PHONE_NUMBER_ID_PREFIX, |candidate| {
            self.phone_numbers.contains_key(candidate)
        });
        let record = PhoneNumberRecord {
            arn: ::emulator_server::emulator_arn(
                SIGNING_NAME,
                region,
                &format!("phone-number/{id}"),
            ),
            id: id.clone(),
            // A synthetic number from one reserved range, minted from the monotonic
            // sequence so no two leases collide. It satisfies `PhoneNumber`
            // (`^\+?[1-9][0-9]{1,18}$`); the emulator does not claim country-correct
            // numbering, because no numbering plan is available to it.
            phone_number: format!("+1555{sequence:07}"),
            // Provisioning is a span: the lease is handed back still coming up and reaches
            // `ACTIVE` `NUMBER_PROVISIONING_SPAN` after this request.
            status: NUMBER_PENDING.to_string(),
            monthly_leasing_price: monthly_leasing_price(&number_type, &iso_country_code),
            iso_country_code,
            message_type,
            number_capabilities,
            number_type,
            // Two-way messaging and self-managed opt-outs are off on a fresh lease; the
            // model declares `false` as the default of each.
            two_way_enabled: false,
            two_way_channel_arn: None,
            two_way_channel_role: None,
            self_managed_opt_outs_enabled: false,
            opt_out_list_name: DEFAULT_OPT_OUT_LIST_NAME.to_string(),
            international_sending_enabled: false,
            deletion_protection_enabled: false,
            pool_id: None,
            registration_id: None,
            tags: Vec::new(),
            // A fresh lease holds no keyword configuration of its own: a keyword exists
            // once a caller puts one on the number.
            keywords: BTreeMap::new(),
            created_timestamp: now,
            lease_sequence: sequence,
        };
        self.phone_numbers.insert(id.clone(), record);
        id
    }

    /// Move every number whose provisioning is already DUE to [`NUMBER_ACTIVE`], and answer
    /// nothing: the transition is the clock's, owed [`NUMBER_PROVISIONING_SPAN`] after the
    /// request whether or not anybody asks, so a read materialises what is already owed
    /// rather than deciding anything.
    pub fn settle_phone_number_provisioning(&mut self, now: SystemTime) {
        for number in self.phone_numbers.values_mut() {
            if number.status == NUMBER_PENDING && now >= number.active_at() {
                number.status = NUMBER_ACTIVE.to_string();
            }
        }
    }

    /// Make the number `id` names an origination identity of the pool `pool_id`, answering
    /// the record as it reads afterwards.
    ///
    /// A number belongs to at most one pool, and it is the POOL that owns the keyword
    /// configuration addressed through it from then on — exactly the membership
    /// [`Self::open_pool`] records for the identity a pool is created around.
    ///
    /// `None` when the store holds no number under that id, so nothing is written.
    pub fn associate_phone_number(&mut self, id: &str, pool_id: &str) -> Option<PhoneNumberRecord> {
        let number = self.phone_numbers.get_mut(id)?;
        number.pool_id = Some(pool_id.to_string());
        Some(number.clone())
    }

    /// How many phone numbers the pool `pool_id` holds as origination identities.
    ///
    /// A pool is a container of origination identities, so what it holds is read off the
    /// numbers that point at it rather than kept a second time on the pool.
    pub fn pooled_phone_number_count(&self, pool_id: &str) -> usize {
        self.phone_numbers
            .values()
            .filter(|number| number.pool_id.as_deref() == Some(pool_id))
            .count()
    }

    /// Take the number `id` names back out of the pool it belongs to, answering the record
    /// as it reads afterwards.
    ///
    /// Only the pool linkage is cleared: the number itself survives as a standalone
    /// origination identity of the account, keeping its own status, configuration and
    /// keyword set, which is what a later read and a later release see.
    ///
    /// `None` when the store holds no number under that id, so nothing is written.
    pub fn disassociate_phone_number(&mut self, id: &str) -> Option<PhoneNumberRecord> {
        let number = self.phone_numbers.get_mut(id)?;
        number.pool_id = None;
        Some(number.clone())
    }

    /// Release the number `id` names, answering the record it removed in the terminal
    /// [`NUMBER_DELETED`] status.
    ///
    /// The lease is gone, so the idempotency entry that points at it is dead bookkeeping:
    /// it is dropped with the resource rather than retained forever.
    ///
    /// `None` when the store holds no number under that id, so nothing is written.
    pub fn release_phone_number(&mut self, id: &str) -> Option<PhoneNumberRecord> {
        let mut released = self.phone_numbers.remove(id)?;
        self.forget_client_tokens_for(REQUEST_PHONE_NUMBER, &released.id);
        released.status = NUMBER_DELETED.to_string();
        Some(released)
    }
}

#[cfg(test)]
mod tests {
    //! The two catalogs a lease reads its reported figures out of: what the number costs
    //! and how fast it may send. Both are keyed by the kind of number, so every
    //! `NumberType` the model declares has a row, including the one
    //! `RequestPhoneNumber` cannot ask for.

    use super::*;
    use crate::ops::types::{NUMBER_CAPABILITY_VALUES, NUMBER_TYPE_VALUES};

    /// Every `NumberType` is priced, and the price is the published one for the type and
    /// country rather than one figure for all of them.
    #[test]
    fn every_number_type_reports_its_published_lease_price() {
        let cases: &[(&str, &str, &str)] = &[
            ("a long code", "LONG_CODE", "1.00"),
            ("a simulator number", "SIMULATOR", "1.00"),
            ("a 10DLC number", "TEN_DLC", "2.00"),
            ("a toll-free number", "TOLL_FREE", "2.00"),
            ("a short code", "SHORT_CODE", "995.00"),
        ];
        for (case, number_type, expected) in cases {
            let priced = monthly_leasing_price(number_type, "US");
            assert_eq!(
                priced, *expected,
                "case {case:?}: expected MonthlyLeasingPrice {expected:?}, got {priced:?}"
            );
        }
        // Every declared type is covered, so no lease can report the unpriced fallback.
        for number_type in NUMBER_TYPE_VALUES {
            let priced = monthly_leasing_price(number_type, "US");
            assert_ne!(
                priced, UNPRICED,
                "case {number_type:?}: every declared NumberType is priced, got {priced:?}"
            );
        }
        // A country the price list carries no row for is priced at the type's price, not
        // at nothing.
        let abroad = monthly_leasing_price("TOLL_FREE", "GB");
        assert_eq!(
            abroad,
            monthly_leasing_price("TOLL_FREE", PRICED_COUNTRY),
            "case \"a country the list does not carry\": expected the type's price, got \
             {abroad:?}"
        );
    }

    /// The reported rate limits are keyed by exactly the capabilities the number holds,
    /// each carrying the number type's send rate.
    #[test]
    fn rate_limits_are_keyed_by_the_capabilities_the_number_holds() {
        let cases: &[(&str, &str, &[&str], i64)] = &[
            ("one capability on a simulator number", "SIMULATOR", &["SMS"], 1),
            ("two capabilities on a long code", "LONG_CODE", &["SMS", "VOICE"], 1),
            ("a toll-free number", "TOLL_FREE", &["SMS"], 3),
            (
                "every capability on a short code",
                "SHORT_CODE",
                NUMBER_CAPABILITY_VALUES,
                100,
            ),
        ];
        for (case, number_type, capabilities, rate) in cases {
            let record = record_of(number_type, capabilities);
            let limits = record.messaging_limits();
            let reported = limits
                .rate_limits
                .unwrap_or_else(|| panic!("case {case:?}: expected RateLimits"));
            let expected: HashMap<String, i64> = capabilities
                .iter()
                .map(|capability| ((*capability).to_string(), *rate))
                .collect();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected RateLimits {expected:?}, got {reported:?}"
            );
            assert!(
                limits.daily_message_caps.is_none(),
                "case {case:?}: no daily cap applies, got {:?}",
                limits.daily_message_caps
            );
        }
    }

    /// One stored number of `number_type` holding `capabilities`, enough to read the
    /// figures that follow from the kind of number it is.
    fn record_of(number_type: &str, capabilities: &[&str]) -> PhoneNumberRecord {
        PhoneNumberRecord {
            id: "pn-test".to_string(),
            arn: "arn:aws:sms-voice:us-east-1:000000000000:phone-number/pn-test".to_string(),
            phone_number: "+15550000001".to_string(),
            status: NUMBER_PENDING.to_string(),
            iso_country_code: "US".to_string(),
            message_type: "TRANSACTIONAL".to_string(),
            number_capabilities: capabilities
                .iter()
                .map(|capability| (*capability).to_string())
                .collect(),
            number_type: number_type.to_string(),
            monthly_leasing_price: monthly_leasing_price(number_type, "US"),
            two_way_enabled: false,
            two_way_channel_arn: None,
            two_way_channel_role: None,
            self_managed_opt_outs_enabled: false,
            opt_out_list_name: DEFAULT_OPT_OUT_LIST_NAME.to_string(),
            international_sending_enabled: false,
            deletion_protection_enabled: false,
            pool_id: None,
            registration_id: None,
            tags: Vec::new(),
            keywords: BTreeMap::new(),
            created_timestamp: SystemTime::UNIX_EPOCH,
            lease_sequence: 1,
        }
    }
}
