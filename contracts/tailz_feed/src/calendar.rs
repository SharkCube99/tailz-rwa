//! Business-day calendar in UTC. Days are counted from 1970-01-01 (`ts / 86400`).

use soroban_sdk::Vec;

pub const DAY_SECS: u64 = 86_400;
const HOUR_SECS: u64 = 3_600;
/// How far to search for a business day. Covers long holiday stretches.
const SEARCH_DAYS: u64 = 14;

pub fn day(ts: u64) -> u32 {
    (ts / DAY_SECS) as u32
}

/// 0 = Sunday ... 6 = Saturday. Day 0 (1970-01-01) was a Thursday.
pub fn weekday(day: u32) -> u32 {
    (day + 4) % 7
}

pub fn is_business_day(day: u32, holidays: &Vec<u32>) -> bool {
    let wd = weekday(day);
    wd != 0 && wd != 6 && !holidays.iter().any(|h| h == day)
}

fn due_on(day: u64, publish_hour_utc: u32) -> u64 {
    day * DAY_SECS + publish_hour_utc as u64 * HOUR_SECS
}

/// The most recent business-day due time `T` that is at least `grace_secs` in
/// the past (`T + grace_secs <= now`). The official price must be at least this
/// recent, give or take `grace_secs`.
pub fn last_due(now: u64, publish_hour_utc: u32, grace_secs: u64, holidays: &Vec<u32>) -> Option<u64> {
    let today = now / DAY_SECS;
    for back in 0..=SEARCH_DAYS {
        let d = today.checked_sub(back)?;
        if !is_business_day(d as u32, holidays) {
            continue;
        }
        let due = due_on(d, publish_hour_utc);
        if due.saturating_add(grace_secs) <= now {
            return Some(due);
        }
    }
    None
}

/// The next business-day due time after `now`, for display.
pub fn next_due(now: u64, publish_hour_utc: u32, holidays: &Vec<u32>) -> Option<u64> {
    let today = now / DAY_SECS;
    for ahead in 0..=SEARCH_DAYS {
        let d = today + ahead;
        if !is_business_day(d as u32, holidays) {
            continue;
        }
        let due = due_on(d, publish_hour_utc);
        if due > now {
            return Some(due);
        }
    }
    None
}
