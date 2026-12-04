use std::{
    mem::MaybeUninit,
    time::{SystemTime, UNIX_EPOCH},
};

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
