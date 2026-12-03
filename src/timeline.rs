use std::{
    mem::MaybeUninit,
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(unix)]
use libc::mktime;
#[cfg(windows)]
unsafe extern "C" {
    #[link_name = "_mktime64"]
    fn mktime(date: *mut libc::tm) -> i64;
}

fn local_date(seconds: i64) -> Option<libc::tm> {
    let seconds = libc::time_t::try_from(seconds).ok()?;
    let mut local = MaybeUninit::uninit();
    // Both platform functions write the caller's buffer on success.
    #[cfg(unix)]
    let ok = unsafe { !libc::localtime_r(&seconds, local.as_mut_ptr()).is_null() };
    #[cfg(windows)]
    let ok = unsafe { libc::localtime_s(local.as_mut_ptr(), &seconds) == 0 };
    ok.then(|| unsafe { local.assume_init() })
}

pub fn cutoffs(now: SystemTime) -> Vec<(i64, String)> {
    let elapsed = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = elapsed.as_secs() as i64;
    // Commit timestamps are whole seconds. A cutoff between seconds includes the earlier one.
    let rolling = seconds + i64::from(elapsed.subsec_nanos() != 0);
    let mut periods = Vec::new();
    for (unit, count, length) in [("hour", 23, 3600), ("day", 6, 86400), ("week", 4, 604800)] {
        for n in 1..=count {
            let label = match (n, unit) {
                (1, "hour") => "1 hour ago".into(),
                (1, "day") => "yesterday".into(),
                (1, "week") => "a week ago".into(),
                _ => format!("{n} {unit}s ago"),
            };
            periods.push((rolling - n * length, label));
        }
    }
    let Some(today) = local_date(seconds) else {
        return periods;
    };
    for (unit, count) in [("month", 11), ("year", 6)] {
        let mut day = today;
        for n in 1..=count {
            if unit == "month" {
                day.tm_mon -= 1;
            } else {
                day.tm_year -= 1;
            }
            day.tm_hour = 0;
            day.tm_min = 0;
            day.tm_sec = 0;
            day.tm_isdst = -1;
            // mktime normalizes short months and resolves midnight in the local time zone.
            let midnight = unsafe { mktime(&mut day) } as i64;
            if midnight == -1 {
                break;
            }
            let label = match (unit, n) {
                ("year", 6) => "6+ years ago".into(),
                (_, 1) => format!("a {unit} ago"),
                _ => format!("{n} {unit}s ago"),
            };
            periods.push((midnight, label));
        }
    }
    periods
}

pub fn history_date(timestamp: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let age = now.saturating_sub(timestamp);
    if (0..30 * 86400).contains(&age) {
        for (seconds, unit) in [(86400, "day"), (3600, "hour"), (60, "minute")] {
            let count = age / seconds;
            if count > 0 {
                return format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" });
            }
        }
        return "just now".into();
    }
    local_date(timestamp).map_or_else(
        || timestamp.to_string(),
        |d| format!("{:02}/{:02}/{}", d.tm_mon + 1, d.tm_mday, d.tm_year + 1900),
    )
}

#[cfg(test)]
#[test]
fn calendar_cutoffs_follow_short_months_and_local_midnight() {
    let mut day = libc::tm {
        tm_year: 2025 - 1900,
        tm_mon: 2,
        tm_mday: 31,
        tm_hour: 12,
        tm_min: 0,
        tm_sec: 0,
        tm_isdst: -1,
        ..local_date(0).unwrap()
    };
    let now = unsafe { mktime(&mut day) } as u64;
    let periods = cutoffs(UNIX_EPOCH + std::time::Duration::from_secs(now));
    let before = |name| periods.iter().find(|(_, label)| label == name).unwrap().0;
    assert_eq!(before("1 hour ago"), now as i64 - 3600);
    assert_eq!(before("yesterday"), now as i64 - 86400);
    assert_eq!(before("4 weeks ago"), now as i64 - 28 * 86400);
    for (label, date) in [
        ("a month ago", (2025, 3, 3)),
        ("2 months ago", (2025, 2, 3)),
        ("a year ago", (2024, 3, 31)),
        ("6+ years ago", (2019, 3, 31)),
    ] {
        let t = local_date(before(label)).unwrap();
        assert_eq!((t.tm_year + 1900, t.tm_mon + 1, t.tm_mday), date);
        assert_eq!((t.tm_hour, t.tm_min, t.tm_sec), (0, 0, 0));
    }
}
