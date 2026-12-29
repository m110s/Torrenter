//! Local date and time from a Unix time (std has only UTC): the time a download finishes and
//! the days of the transfer history.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Local {
    pub year: i32,
    /// 1–12
    pub month: u32,
    /// 1–31
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn local(unix: i64) -> Local {
    let time = unix as libc::time_t;
    // SAFETY: both functions only read `time` and write the `tm` they are given
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        #[cfg(unix)]
        libc::localtime_r(&time, &mut tm);
        #[cfg(windows)]
        libc::localtime_s(&mut tm, &time);
        tm
    };
    Local {
        year: tm.tm_year + 1900,
        month: tm.tm_mon as u32 + 1,
        day: tm.tm_mday as u32,
        hour: tm.tm_hour as u32,
        minute: tm.tm_min as u32,
    }
}

impl Local {
    /// "18:42"
    pub fn time(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    /// "Dec 31"
    pub fn date(&self) -> String {
        format!("{} {}", MONTHS[(self.month as usize - 1).min(11)], self.day)
    }

    /// Number of the day since 1 January 1970, for counting days
    pub fn day_number(&self) -> i64 {
        // Howard Hinnant, "days from civil"
        let year = self.year as i64 - (self.month <= 2) as i64;
        let era = year.div_euclid(400);
        let year_of_era = year.rem_euclid(400);
        let month = (self.month as i64 + 9) % 12;
        let day_of_year = (153 * month + 2) / 5 + self.day as i64 - 1;
        era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year - 719_468
    }
}

/// "Mon" for a day number
pub fn weekday(day_number: i64) -> &'static str {
    WEEKDAYS[(day_number + 3).rem_euclid(7) as usize]
}

/// When something that takes `seconds` more ends: "18:42", or "Dec 31" when it is over a day away
pub fn finish(now: i64, seconds: i64) -> String {
    let end = local(now + seconds);
    if seconds < 24 * 3600 { end.time() } else { end.date() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_numbers() {
        let day = |year, month, day| Local { year, month, day, ..Default::default() }.day_number();
        assert_eq!(day(1970, 1, 1), 0);
        assert_eq!(day(2000, 3, 1), 11_017);
        assert_eq!(day(2026, 12, 31) - day(2026, 1, 1), 364);
        assert_eq!(day(2028, 3, 1) - day(2028, 2, 28), 2);
        assert_eq!(weekday(0), "Thu");
        assert_eq!(weekday(day(2026, 12, 29)), "Tue");
    }

    #[test]
    fn local_time_is_within_a_day_of_utc() {
        let unix = 1_798_500_000;
        let hours = local(unix).day_number() * 24 + local(unix).hour as i64;
        assert!((hours - unix / 3600).abs() <= 14, "{hours}");
    }

    #[test]
    fn finish_is_a_time_today_and_a_date_later() {
        let now = 1_798_500_000;
        assert_eq!(finish(now, 600), local(now + 600).time());
        assert_eq!(finish(now, 3 * 86_400), local(now + 3 * 86_400).date());
    }
}
