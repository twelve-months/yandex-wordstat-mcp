// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Date parsing, relative offsets, and Wordstat `dynamics` period alignment.

use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};

use crate::error::WordstatError;
use crate::types::Period;

/// Maximum lookback supported by Wordstat daily dynamics.
pub const MAX_DAILY_LOOKBACK_DAYS: i64 = 60;

/// Resolved and validated date boundaries formatted in RFC3339 UTC.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedDateRange {
    /// Start timestamp (`00:00:00Z`).
    pub from_date: String,
    /// End timestamp (`23:59:59Z`).
    pub to_date: String,
    /// True when `auto_align` snapped either boundary to a period edge.
    pub adjusted: bool,
}

/// Parses an input date in RFC3339, calendar `YYYY-MM-DD`, or relative `-Nd/-Nw/-Nm/-Ny` form.
pub fn parse_date_input(raw: &str, now: Timestamp) -> Result<Timestamp, WordstatError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(WordstatError::Validation("Пустая дата".to_owned()));
    }
    if trimmed.eq_ignore_ascii_case("today") {
        return Ok(start_of_day_utc(utc_date(now)));
    }
    if let Some(rest) = trimmed.strip_prefix('-')
        && let Some((num_str, unit)) = split_relative(rest)
    {
        let amount: i64 = num_str.parse().map_err(|_| {
            WordstatError::Validation(format!("Некорректная относительная дата '{raw}'"))
        })?;
        let base = utc_date(now);
        let target = match unit {
            'd' => base.checked_sub(amount.days()),
            'w' => base.checked_sub(amount.weeks()),
            'm' => base.checked_sub(amount.months()),
            'y' => base.checked_sub(amount.years()),
            _ => {
                return Err(WordstatError::Validation(format!(
                    "Неизвестная единица относительной даты '{raw}' (используйте d, w, m, y)"
                )));
            }
        }
        .map_err(|_| WordstatError::Validation(format!("Дата вне диапазона: '{raw}'")))?;
        return Ok(start_of_day_utc(target));
    }

    if trimmed.len() == 10 && !trimmed.contains('T') {
        let date: Date = trimmed.parse().map_err(|_| {
            WordstatError::Validation(format!(
                "Некорректная дата '{raw}': ожидается YYYY-MM-DD, RFC3339 или -Nd/-Nw/-Nm"
            ))
        })?;
        return Ok(start_of_day_utc(date));
    }

    trimmed.parse::<Timestamp>().map_err(|_| {
        WordstatError::Validation(format!(
            "Некорректная дата '{raw}': ожидается RFC3339 (2026-01-01T00:00:00Z), YYYY-MM-DD или -Nd/-Nw/-Nm"
        ))
    })
}

fn split_relative(s: &str) -> Option<(&str, char)> {
    let unit = s.chars().last()?;
    if !matches!(unit, 'd' | 'w' | 'm' | 'y') {
        return None;
    }
    let digits = &s[..s.len() - unit.len_utf8()];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((digits, unit))
}

/// Resolves optional `from`/`to` inputs into a Wordstat-compatible UTC date range.
///
/// ```
/// use jiff::Timestamp;
/// use yandex_wordstat_mcp::dates::resolve_dynamics_dates;
/// use yandex_wordstat_mcp::types::Period;
///
/// let now: Timestamp = "2026-06-15T12:00:00Z".parse().unwrap();
/// let range = resolve_dynamics_dates(Period::Monthly, None, None, true, now).unwrap();
/// assert_eq!(range.from_date, "2025-06-01T00:00:00Z");
/// assert_eq!(range.to_date, "2026-05-31T23:59:59Z");
/// ```
pub fn resolve_dynamics_dates(
    period: Period,
    from_raw: Option<&str>,
    to_raw: Option<&str>,
    auto_align: bool,
    now: Timestamp,
) -> Result<ResolvedDateRange, WordstatError> {
    let today = utc_date(now);

    let (parsed_to, to_was_provided) = match to_raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => (parse_date_input(raw, now)?, true),
        None => (default_to_date(period, today), false),
    };

    let (parsed_from, from_was_provided) = match from_raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => (parse_date_input(raw, now)?, true),
        None => (default_from_date(period, utc_date(parsed_to)), false),
    };

    let mut from_date = utc_date(parsed_from);
    let mut to_date = utc_date(parsed_to);

    if from_date > to_date {
        return Err(WordstatError::Validation(
            "fromDate должен быть <= toDate".to_owned(),
        ));
    }

    let original_from = from_date;
    let original_to = to_date;

    if auto_align {
        match period {
            Period::Monthly => {
                from_date = first_day_of_month(from_date);
                to_date = last_day_of_month(to_date);
            }
            Period::Weekly => {
                from_date = monday_of_week(from_date);
                to_date = sunday_of_week(to_date);
            }
            Period::Daily => {}
        }
    } else {
        match period {
            Period::Monthly => {
                if from_date.day() != 1 || to_date != last_day_of_month(to_date) {
                    return Err(WordstatError::Validation(
                        "Для monthly без autoAlignDates: fromDate должен быть 1-м числом месяца, toDate — последним днём месяца".to_owned(),
                    ));
                }
            }
            Period::Weekly => {
                if from_date.weekday() != Weekday::Monday || to_date.weekday() != Weekday::Sunday {
                    return Err(WordstatError::Validation(
                        "Для weekly без autoAlignDates: fromDate должен быть понедельником, toDate — воскресеньем".to_owned(),
                    ));
                }
            }
            Period::Daily => {}
        }
    }

    if period == Period::Daily {
        let min_daily = today
            .checked_sub(MAX_DAILY_LOOKBACK_DAYS.days())
            .unwrap_or(today);
        if from_date < min_daily {
            return Err(WordstatError::Validation(format!(
                "Для daily Вордстат хранит данные максимум за {MAX_DAILY_LOOKBACK_DAYS} дней (не ранее {min_daily})"
            )));
        }
    }

    let adjusted = (from_was_provided && from_date != original_from)
        || (to_was_provided && to_date != original_to);

    Ok(ResolvedDateRange {
        from_date: format!("{from_date}T00:00:00Z"),
        to_date: format!("{to_date}T23:59:59Z"),
        adjusted,
    })
}

fn default_to_date(period: Period, today: Date) -> Timestamp {
    let date = match period {
        Period::Monthly => first_day_of_month(today)
            .checked_sub(1.days())
            .unwrap_or(today),
        Period::Weekly => {
            let days_from_mon = i64::from(today.weekday().to_monday_zero_offset());
            if days_from_mon == 6 {
                today.checked_sub(7.days()).unwrap_or(today)
            } else {
                today
                    .checked_sub((days_from_mon + 1).days())
                    .unwrap_or(today)
            }
        }
        Period::Daily => today,
    };
    end_of_day_utc(date)
}

fn default_from_date(period: Period, to_date: Date) -> Timestamp {
    let date = match period {
        Period::Monthly => {
            let to_first = first_day_of_month(to_date);
            to_first.checked_sub(11.months()).unwrap_or(to_first)
        }
        Period::Weekly => sunday_of_week(to_date)
            .checked_sub((52 * 7 - 1).days())
            .unwrap_or(to_date),
        Period::Daily => to_date.checked_sub(29.days()).unwrap_or(to_date),
    };
    start_of_day_utc(date)
}

fn first_day_of_month(date: Date) -> Date {
    date.with().day(1).build().unwrap_or(date)
}

fn last_day_of_month(date: Date) -> Date {
    date.with()
        .day(date.days_in_month())
        .build()
        .unwrap_or(date)
}

fn monday_of_week(date: Date) -> Date {
    let offset = i64::from(date.weekday().to_monday_zero_offset());
    date.checked_sub(offset.days()).unwrap_or(date)
}

fn sunday_of_week(date: Date) -> Date {
    monday_of_week(date).checked_add(6.days()).unwrap_or(date)
}

fn utc_date(ts: Timestamp) -> Date {
    TimeZone::UTC.to_datetime(ts).date()
}

fn start_of_day_utc(date: Date) -> Timestamp {
    TimeZone::UTC
        .to_timestamp(date.at(0, 0, 0, 0))
        .unwrap_or(Timestamp::UNIX_EPOCH)
}

fn end_of_day_utc(date: Date) -> Timestamp {
    TimeZone::UTC
        .to_timestamp(date.at(23, 59, 59, 0))
        .unwrap_or(Timestamp::UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed_now() -> Timestamp {
        "2026-06-17T15:00:00Z".parse().expect("valid timestamp")
    }

    #[test]
    fn parses_rfc3339_calendar_and_relative_dates() {
        let now = fixed_now();
        assert_eq!(
            utc_date(parse_date_input("2026-05-01", now).expect("ymd")).to_string(),
            "2026-05-01"
        );
        assert_eq!(
            utc_date(parse_date_input("-30d", now).expect("-30d")).to_string(),
            "2026-05-18"
        );
        assert_eq!(
            utc_date(parse_date_input("-2w", now).expect("-2w")).to_string(),
            "2026-06-03"
        );
        assert_eq!(
            utc_date(parse_date_input("-24m", now).expect("-24m")).to_string(),
            "2024-06-17"
        );
        assert_eq!(
            utc_date(parse_date_input("-1y", now).expect("-1y")).to_string(),
            "2025-06-17"
        );
        assert_eq!(
            utc_date(parse_date_input("today", now).expect("today")).to_string(),
            "2026-06-17"
        );
        let sunday: Timestamp = "2026-06-21T10:00:00Z".parse().expect("sun");
        let w_sun = resolve_dynamics_dates(Period::Weekly, None, None, true, sunday).expect("ws");
        assert_eq!(w_sun.to_date, "2026-06-14T23:59:59Z");
        assert!(parse_date_input("", now).is_err());
        assert!(parse_date_input("-5q", now).is_err());
        assert!(parse_date_input("not-a-date", now).is_err());
    }

    #[test]
    fn aligns_weekly_and_monthly_ranges_and_computes_defaults() {
        let now = fixed_now(); // Wed 2026-06-17
        let m_def = resolve_dynamics_dates(Period::Monthly, None, None, true, now).expect("m");
        assert_eq!(m_def.from_date, "2025-06-01T00:00:00Z");
        assert_eq!(m_def.to_date, "2026-05-31T23:59:59Z");
        assert!(!m_def.adjusted);

        let w_def = resolve_dynamics_dates(Period::Weekly, None, None, true, now).expect("w");
        assert_eq!(w_def.to_date, "2026-06-14T23:59:59Z");
        assert_eq!(w_def.from_date, "2025-06-16T00:00:00Z");

        let d_def = resolve_dynamics_dates(Period::Daily, None, None, true, now).expect("d");
        assert_eq!(d_def.from_date, "2026-05-19T00:00:00Z");
        assert_eq!(d_def.to_date, "2026-06-17T23:59:59Z");

        let aligned = resolve_dynamics_dates(
            Period::Monthly,
            Some("2026-02-14"),
            Some("2026-02-20"),
            true,
            now,
        )
        .expect("leap feb");
        assert_eq!(aligned.from_date, "2026-02-01T00:00:00Z");
        assert_eq!(aligned.to_date, "2026-02-28T23:59:59Z");
        assert!(aligned.adjusted);
    }

    #[test]
    fn rejects_unaligned_strict_ranges_and_expired_daily_lookback() {
        let now = fixed_now();
        assert!(
            resolve_dynamics_dates(
                Period::Monthly,
                Some("2026-01-02"),
                Some("2026-01-31"),
                false,
                now
            )
            .is_err()
        );
        assert!(
            resolve_dynamics_dates(
                Period::Weekly,
                Some("2026-06-02"),
                Some("2026-06-07"),
                false,
                now
            )
            .is_err()
        );
        assert!(
            resolve_dynamics_dates(Period::Daily, Some("-90d"), Some("today"), true, now).is_err()
        );
        assert!(
            resolve_dynamics_dates(
                Period::Daily,
                Some("2026-06-10"),
                Some("2026-06-05"),
                true,
                now
            )
            .is_err()
        );
    }
}
