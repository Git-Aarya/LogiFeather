use crate::types::DateTimeAction;
use windows::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
pub(super) fn now(action: DateTimeAction) -> String {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format_time(action, unsafe { GetLocalTime() }, stamp)
}
fn leap(y: u16) -> bool {
    y.is_multiple_of(400) || y.is_multiple_of(4) && !y.is_multiple_of(100)
}
fn ordinal(t: SYSTEMTIME) -> u16 {
    let months = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    months[t.wMonth as usize - 1] + t.wDay + u16::from(t.wMonth > 2 && leap(t.wYear))
}
fn week(t: SYSTEMTIME) -> u16 {
    let weekday = (t.wDayOfWeek + 6) % 7 + 1;
    let thursday = ordinal(t) as i32 + 4 - weekday as i32;
    let days = |year| 365 + i32::from(leap(year));
    let day = if thursday < 1 {
        thursday + days(t.wYear - 1)
    } else if thursday > days(t.wYear) {
        thursday - days(t.wYear)
    } else {
        thursday
    };
    ((day - 1) / 7 + 1) as u16
}
fn moon(stamp: u64) -> String {
    // Mean synodic month since 2000-01-06 18:14 UTC.
    let phase = ((stamp as f64 - 947182440.) / (86400. * 29.530588853)).rem_euclid(1.);
    let label = [
        "New Moon",
        "Waxing Crescent",
        "First Quarter",
        "Waxing Gibbous",
        "Full Moon",
        "Waning Gibbous",
        "Last Quarter",
        "Waning Crescent",
    ][(phase * 8.).round() as usize % 8];
    format!(
        "{label} ({:.0}%)",
        50. * (1. - (std::f64::consts::TAU * phase).cos())
    )
}
fn format_time(action: DateTimeAction, t: SYSTEMTIME, stamp: u64) -> String {
    use DateTimeAction::*;
    let date = format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay);
    let time = format!("{:02}:{:02}", t.wHour, t.wMinute);
    match action {
        InsertDate => date,
        InsertTime => time,
        InsertDateTime => format!("{date} {time}"),
        InsertIsoDate => format!("{date}T{time}:{:02}", t.wSecond),
        InsertDayOfYear => ordinal(t).to_string(),
        InsertWeekNumber => format!("W{:02}", week(t)),
        InsertMoonPhase => moon(stamp),
        InsertUnixTimestamp => stamp.to_string(),
    }
}
#[test]
fn iso_boundaries() {
    use DateTimeAction::*;
    let mut t = SYSTEMTIME {
        wYear: 2021,
        wMonth: 1,
        wDay: 1,
        wDayOfWeek: 5,
        wHour: 3,
        wMinute: 8,
        wSecond: 9,
        ..Default::default()
    };
    assert_eq!(format_time(InsertWeekNumber, t, 0), "W53");
    assert_eq!(format_time(InsertIsoDate, t, 0), "2021-01-01T03:08:09");
    t.wYear = 2024;
    t.wMonth = 12;
    t.wDay = 31;
    t.wDayOfWeek = 2;
    assert_eq!(week(t), 1);
    assert_eq!(ordinal(t), 366);
    assert_eq!(moon(947182440), "New Moon (0%)");
    assert_eq!(moon(947182440 + 1275721), "Full Moon (100%)");
}
