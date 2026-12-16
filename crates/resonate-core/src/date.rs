use std::time::{SystemTime, UNIX_EPOCH};

use resonate_words::{Brevity, day_and_month, day_month_and_year, month_name};

pub const SECONDS_PER_DAY: i64 = 86_400;
const DAYS_FROM_0000_03_01_TO_THE_EPOCH: i64 = 719_468;
const DAYS_PER_ERA: i64 = 146_097;
const LAST_DAY_OF_AN_ERA: i64 = DAYS_PER_ERA - 1;
const YEARS_PER_ERA: i64 = 400;
const DAYS_PER_COMMON_YEAR: i64 = 365;
const DAYS_PER_FOUR_YEARS: i64 = 1_460;
const DAYS_PER_CENTURY: i64 = 36_524;
const DAYS_PER_FIVE_MONTHS: i64 = 153;
const MARCH: i64 = 3;
const MONTHS_PER_YEAR: i64 = 12;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct CivilDate {
    pub year: i64,
    pub month: i64,
    pub day: i64,
}

impl CivilDate {
    pub fn of_day(days_since_the_epoch: i64) -> Self {
        let shifted = days_since_the_epoch.saturating_add(DAYS_FROM_0000_03_01_TO_THE_EPOCH);
        let era = shifted.div_euclid(DAYS_PER_ERA);
        let day_of_era = shifted.rem_euclid(DAYS_PER_ERA);
        let year_of_era = (day_of_era - day_of_era / DAYS_PER_FOUR_YEARS
            + day_of_era / DAYS_PER_CENTURY
            - day_of_era / LAST_DAY_OF_AN_ERA)
            / DAYS_PER_COMMON_YEAR;

        let day_of_year =
            day_of_era - (DAYS_PER_COMMON_YEAR * year_of_era + year_of_era / 4 - year_of_era / 100);
        let months_from_march = (5 * day_of_year + 2) / DAYS_PER_FIVE_MONTHS;

        let day = day_of_year - (DAYS_PER_FIVE_MONTHS * months_from_march + 2) / 5 + 1;
        let month = months_from_march + MARCH;
        let month = if month > MONTHS_PER_YEAR {
            month - MONTHS_PER_YEAR
        } else {
            month
        };
        let year = year_of_era + era * YEARS_PER_ERA + i64::from(month <= 2);

        Self { year, month, day }
    }

    pub fn day_since_the_epoch(self) -> Option<i64> {
        let year = self.year.checked_sub(i64::from(self.month <= 2))?;
        let era = year.div_euclid(YEARS_PER_ERA);

        let year_of_era = year - era * YEARS_PER_ERA;
        let months_from_march = self
            .month
            .checked_add(MONTHS_PER_YEAR - MARCH)?
            .rem_euclid(MONTHS_PER_YEAR);
        let day_of_year = ((DAYS_PER_FIVE_MONTHS * months_from_march + 2) / 5)
            .checked_add(self.day)?
            .checked_sub(1)?;

        let day_of_era = (year_of_era * DAYS_PER_COMMON_YEAR + year_of_era / 4 - year_of_era / 100)
            .checked_add(day_of_year)?;

        era.checked_mul(DAYS_PER_ERA)?
            .checked_add(day_of_era)?
            .checked_sub(DAYS_FROM_0000_03_01_TO_THE_EPOCH)
    }

    pub fn at(moment: SystemTime) -> Self {
        Self::of_day(seconds_since_the_epoch(moment).div_euclid(SECONDS_PER_DAY))
    }

    pub fn month_named(self) -> String {
        month_name(Brevity::Brief, self.month)
    }

    pub fn month_in_full(self) -> String {
        month_name(Brevity::Full, self.month)
    }

    pub fn day_and_month(self, brevity: Brevity) -> String {
        day_and_month(brevity, self.month, self.day)
    }

    pub fn day_month_and_year(self) -> String {
        day_month_and_year(self.year, self.month, self.day)
    }
}

pub fn seconds_since_the_epoch(at: SystemTime) -> i64 {
    match at.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).unwrap_or(i64::MAX),

        Err(before) => {
            let before = before.duration();
            let whole = i64::try_from(before.as_secs()).unwrap_or(i64::MAX);
            let part_of_a_second = i64::from(before.subsec_nanos() > 0);
            whole.saturating_add(part_of_a_second).saturating_neg()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_day_is_read_as_the_date_the_gregorian_calendar_gives_it() {
        assert_eq!(
            CivilDate::of_day(0),
            CivilDate {
                year: 1970,
                month: 1,
                day: 1
            }
        );
        assert_eq!(
            CivilDate::of_day(19_782),
            CivilDate {
                year: 2024,
                month: 2,
                day: 29
            }
        );
        assert_eq!(
            CivilDate::of_day(-1),
            CivilDate {
                year: 1969,
                month: 12,
                day: 31
            }
        );
        assert_eq!(
            CivilDate::at(UNIX_EPOCH - Duration::from_micros(1)),
            CivilDate {
                year: 1969,
                month: 12,
                day: 31
            }
        );
        assert_eq!(CivilDate::of_day(19_782).month_named(), "Feb");
        assert_eq!(CivilDate::of_day(19_782).month_in_full(), "February");
        assert_eq!(
            CivilDate::of_day(19_782).day_month_and_year(),
            "Feb 29, 2024"
        );
        assert_eq!(
            CivilDate::of_day(19_782).day_and_month(Brevity::Brief),
            "Feb 29"
        );
    }

    #[test]
    fn a_date_is_counted_back_to_the_day_it_was_read_from() {
        for day in [-800_000, -1, 0, 59, 60, 19_782, 2_932_896] {
            assert_eq!(CivilDate::of_day(day).day_since_the_epoch(), Some(day));
        }
    }

    #[test]
    fn a_date_no_day_count_holds_has_no_day() {
        for (year, month, day) in [
            (i64::MAX, 1, 1),
            (i64::MIN, 1, 1),
            (i64::MAX, 12, 31),
            (2024, i64::MAX, 1),
            (2024, 1, i64::MAX),
            (i64::MAX / 2, 6, 1),
        ] {
            assert_eq!(
                CivilDate { year, month, day }.day_since_the_epoch(),
                None,
                "{year}-{month}-{day}"
            );
        }
    }
}
