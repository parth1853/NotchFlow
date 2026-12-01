// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::color_tools::{self, Rgb};
use crate::http;
use crate::services::package_identity;
use crate::settings::AppSettings;
use chrono::{
    DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc,
    Weekday,
};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::ApplicationModel::Appointments::{
    AppointmentManager, AppointmentProperties, AppointmentStoreAccessType, FindAppointmentsOptions,
};
use windows::core::HSTRING;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_CALENDAR_UPDATED: u32 = WM_APP + 31;
pub const DAYS_AHEAD: i64 = 7;

#[derive(Debug, Clone)]
pub struct CalendarItem {
    pub title: String,
    pub start: DateTime<Local>,
    pub end: DateTime<Local>,
    pub all_day: bool,
    pub location: Option<String>,
    pub join_url: Option<String>,
    pub color: Option<Rgb>,
}

impl CalendarItem {
    pub fn is_now(&self, now: DateTime<Local>) -> bool {
        !self.all_day && self.start <= now && now < self.end
    }
}

pub struct CalendarService {
    hwnd: HWND,
    running: bool,
    pub items: Vec<CalendarItem>,
    pub problem: Option<String>,
    reminded: HashSet<String>,
    last_fetch: Option<Instant>,
    generation: u64,
    pending: Arc<Mutex<Option<(u64, Vec<CalendarItem>, Option<String>)>>>,
    dirty: Arc<AtomicBool>,
}

impl CalendarService {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            running: false,
            items: Vec::new(),
            problem: None,
            reminded: HashSet::new(),
            last_fetch: None,
            generation: 0,
            pending: Arc::new(Mutex::new(None)),
            dirty: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn has_sources(settings: &AppSettings) -> bool {
        !settings.calendar_ics_urls.is_empty()
            || (settings.windows_calendar && package_identity::has_identity())
    }

    pub fn start(&mut self, settings: &AppSettings) {
        if self.running {
            return;
        }
        self.running = true;
        self.refresh(settings);
    }

    pub fn stop(&mut self) {
        self.running = false;
        self.generation += 1;
    }

    pub fn refresh(&mut self, settings: &AppSettings) {
        if !self.running {
            return;
        }
        self.generation += 1;
        let gen = self.generation;
        self.last_fetch = Some(Instant::now());

        let urls = settings.calendar_ics_urls.clone();
        let win_cal = settings.windows_calendar && package_identity::has_identity();
        let pending = self.pending.clone();
        let dirty = self.dirty.clone();
        let hwnd_raw = self.hwnd.0 as isize;

        std::thread::Builder::new()
            .name("calendar-fetch".into())
            .spawn(move || {
                let today = Local::now().date_naive();
                let from_date = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
                let next_month = if today.month() == 12 {
                    NaiveDate::from_ymd_opt(today.year() + 1, 1, 1)
                } else {
                    NaiveDate::from_ymd_opt(today.year(), today.month() + 1, 1)
                }
                .unwrap_or(today + Duration::days(31));
                let week_end = today + Duration::days(DAYS_AHEAD);
                let to_date = next_month.max(week_end);

                let from = Local
                    .from_local_datetime(&from_date.and_hms_opt(0, 0, 0).unwrap())
                    .earliest()
                    .unwrap_or_else(Local::now);
                let to = Local
                    .from_local_datetime(&to_date.and_hms_opt(0, 0, 0).unwrap())
                    .earliest()
                    .unwrap_or_else(Local::now);

                let mut all_items = Vec::new();
                let mut problems = Vec::new();

                for url in urls {
                    match load_ics(&url, from, to) {
                        Ok(list) => all_items.extend(list),
                        Err(_) => problems.push(format!("Couldn't load {}", short_name(&url))),
                    }
                }

                if win_cal {
                    match load_windows_calendar(from, to) {
                        Ok(list) => all_items.extend(list),
                        Err(_) => problems.push(
                            "Couldn't read the Windows calendar (Settings > Privacy & security > Calendar)".into(),
                        ),
                    }
                }

                let mut seen = HashSet::new();
                all_items.retain(|i| seen.insert((i.title.clone(), i.start.timestamp())));
                all_items.sort_by(|a, b| {
                    let ak = (a.start.timestamp(), !a.all_day);
                    let bk = (b.start.timestamp(), !b.all_day);
                    ak.cmp(&bk)
                });

                let problem = if problems.is_empty() {
                    None
                } else {
                    Some(problems.join("\n"))
                };

                if let Ok(mut g) = pending.lock() {
                    *g = Some((gen, all_items, problem));
                }
                dirty.store(true, Ordering::SeqCst);
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_CALENDAR_UPDATED,
                        Default::default(),
                        Default::default(),
                    );
                }
            })
            .ok();
    }

    /// Returns `(list_changed, reminder_due)`.
    pub fn poll(&mut self, now_inst: Instant, settings: &AppSettings) -> (bool, Option<CalendarItem>) {
        if !self.running {
            return (false, None);
        }
        let mut changed = false;
        if self.dirty.swap(false, Ordering::SeqCst) {
            if let Ok(mut g) = self.pending.lock() {
                if let Some((gen, items, problem)) = g.take() {
                    if gen == self.generation {
                        self.items = items;
                        self.problem = problem;
                        changed = true;
                    }
                }
            }
        }
        if let Some(last) = self.last_fetch {
            if now_inst.duration_since(last) >= std::time::Duration::from_secs(10 * 60) {
                self.refresh(settings);
            }
        }

        let mut reminder = None;
        if settings.calendar_reminder_minutes > 0 {
            let lead = Duration::minutes(settings.calendar_reminder_minutes as i64);
            let now = Local::now();
            for item in &self.items {
                if !item.all_day && item.start > now && item.start - lead <= now {
                    let key = format!("{}|{}", item.title, item.start.to_rfc3339());
                    if self.reminded.insert(key) {
                        reminder = Some(item.clone());
                        break;
                    }
                }
            }
        }

        (changed, reminder)
    }
}

fn short_name(url: &str) -> String {
    http::parse_url(url)
        .map(|(_, host, _, _)| host)
        .unwrap_or_else(|| "a calendar".into())
}

fn load_ics(
    url: &str,
    from: DateTime<Local>,
    to: DateTime<Local>,
) -> Result<Vec<CalendarItem>, String> {
    let normalized = if url.to_ascii_lowercase().starts_with("webcal://") {
        format!("https://{}", &url[9..])
    } else {
        url.to_string()
    };
    let text = http::get_string(&normalized, "DislandRust/1.2.1", 20_000)?;
    Ok(parse_ics_occurrences(&text, from, to))
}

fn load_windows_calendar(
    from: DateTime<Local>,
    to: DateTime<Local>,
) -> Result<Vec<CalendarItem>, String> {
    let store = AppointmentManager::RequestStoreAsync(AppointmentStoreAccessType::AllCalendarsReadOnly)
        .map_err(|e| format!("{e}"))?
        .join()
        .map_err(|e| format!("{e}"))?;

    let options = FindAppointmentsOptions::new().map_err(|e| format!("{e}"))?;
    if let Ok(props) = options.FetchProperties() {
        for name in [
            AppointmentProperties::Subject().ok(),
            AppointmentProperties::StartTime().ok(),
            AppointmentProperties::Duration().ok(),
            AppointmentProperties::AllDay().ok(),
            AppointmentProperties::Location().ok(),
            AppointmentProperties::OnlineMeetingLink().ok(),
            AppointmentProperties::Details().ok(),
            AppointmentProperties::IsCanceledMeeting().ok(),
        ]
        .into_iter()
        .flatten()
        {
            let _ = props.Append(&name);
        }
    }

    // Windows FILETIME epoch: 1601-01-01T00:00:00Z, 100ns ticks
    let epoch_diff_secs: i64 = 11_644_473_600;
    let start_ft = (from.timestamp() + epoch_diff_secs) * 10_000_000;
    let dur_ticks = ((to - from).num_seconds().max(0)) * 10_000_000;
    let appointments = store
        .FindAppointmentsAsync(
            windows::Foundation::DateTime {
                UniversalTime: start_ft,
            },
            windows::Foundation::TimeSpan {
                Duration: dur_ticks,
            },
        )
        .map_err(|e| format!("{e}"))?
        .join()
        .map_err(|e| format!("{e}"))?;

    let mut cal_colors: HashMap<String, Option<Rgb>> = HashMap::new();
    let mut items = Vec::new();

    for a in appointments {
        if a.IsCanceledMeeting().unwrap_or(false) {
            continue;
        }
        let cal_id = a.CalendarId().map(|s| s.to_string()).unwrap_or_default();
        let color = if let Some(c) = cal_colors.get(&cal_id) {
            *c
        } else {
            let c = store
                .GetAppointmentCalendarAsync(&HSTRING::from(&cal_id))
                .ok()
                .and_then(|op| op.join().ok())
                .and_then(|cal| cal.DisplayColor().ok())
                .map(|wc| Rgb::new(wc.R, wc.G, wc.B));
            cal_colors.insert(cal_id, c);
            c
        };

        let ut = a.StartTime().map(|d| d.UniversalTime).unwrap_or(0);
        let unix_secs = (ut / 10_000_000) - epoch_diff_secs;
        let utc_dt = Utc.timestamp_opt(unix_secs, 0).single().unwrap_or_else(Utc::now);
        let all_day = a.AllDay().unwrap_or(false);
        let start = if all_day {
            let d = utc_dt.with_timezone(&Local).date_naive();
            Local
                .from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
                .earliest()
                .unwrap_or_else(Local::now)
        } else {
            utc_dt.with_timezone(&Local)
        };
        let dur_secs = a.Duration().map(|d| d.Duration / 10_000_000).unwrap_or(0);
        let end = start + Duration::seconds(dur_secs);
        let subj = a.Subject().map(|s| s.to_string()).unwrap_or_default();
        let title = if subj.trim().is_empty() {
            "(No title)".to_string()
        } else {
            subj.trim().to_string()
        };
        let location = a
            .Location()
            .ok()
            .map(|s| s.to_string().trim().to_string())
            .filter(|s| !s.is_empty());
        let details = a.Details().ok().map(|s| s.to_string());
        let meeting = a
            .OnlineMeetingLink()
            .ok()
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                find_join_link(&[
                    location.as_deref(),
                    details.as_deref(),
                ])
            });

        items.push(CalendarItem {
            title,
            start,
            end,
            all_day,
            location,
            join_url: meeting,
            color,
        });
    }
    Ok(items)
}

pub fn find_join_link(texts: &[Option<&str>]) -> Option<String> {
    const PREFIXES: [&str; 5] = [
        "teams.microsoft.com/l/meetup-join",
        "teams.live.com/meet",
        "zoom.us/j/",
        "zoom.us/w/",
        "meet.google.com/",
    ];
    for t in texts.iter().flatten() {
        let lower = t.to_ascii_lowercase();
        let mut search_from = 0;
        while let Some(rel) = lower[search_from..].find("https://") {
            let idx = search_from + rel;
            let rest = &t[idx..];
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '"' || c == '<' || c == '>' || c == ')')
                .unwrap_or(rest.len());
            let candidate = &rest[..end];
            let cand_l = candidate.to_ascii_lowercase();
            if PREFIXES.iter().any(|p| cand_l.contains(p)) || cand_l.contains(".webex.com/") {
                return Some(candidate.to_string());
            }
            search_from = idx + 8;
        }
    }
    None
}

// ---- RFC 5545 iCalendar parser & RRULE expander

pub fn parse_ics_occurrences(
    raw: &str,
    from: DateTime<Local>,
    to: DateTime<Local>,
) -> Vec<CalendarItem> {
    // Unfold RFC 5545 lines (CRLF + space/tab)
    let mut lines: Vec<String> = Vec::new();
    for line in raw.replace("\r\n", "\n").lines() {
        if (line.starts_with(' ') || line.starts_with('\t')) && !lines.is_empty() {
            if let Some(last) = lines.last_mut() {
                last.push_str(&line[1..]);
            }
        } else {
            lines.push(line.to_string());
        }
    }

    let mut cal_color: Option<Rgb> = None;
    let mut in_event = false;
    let mut ev = RawEvent::default();
    let mut out = Vec::new();

    for line in lines {
        if line == "BEGIN:VEVENT" {
            in_event = true;
            ev = RawEvent::default();
            continue;
        }
        if line == "END:VEVENT" {
            if in_event {
                expand_event(&ev, cal_color, from, to, &mut out);
                in_event = false;
            }
            continue;
        }
        let Some((key_part, val)) = line.split_once(':') else {
            continue;
        };
        let prop_name = key_part.split(';').next().unwrap_or("").to_ascii_uppercase();
        if !in_event {
            if prop_name == "X-APPLE-CALENDAR-COLOR" {
                cal_color = color_tools::parse_hex_color(val.trim());
            }
            continue;
        }
        match prop_name.as_str() {
            "SUMMARY" => ev.summary = Some(unescape_ics(val)),
            "LOCATION" => ev.location = Some(unescape_ics(val)),
            "DESCRIPTION" => ev.description = Some(unescape_ics(val)),
            "URL" => ev.url = Some(val.trim().to_string()),
            "STATUS" => ev.cancelled = val.trim().eq_ignore_ascii_case("CANCELLED"),
            "DTSTART" => ev.dtstart = parse_ics_dt(key_part, val),
            "DTEND" => ev.dtend = parse_ics_dt(key_part, val),
            "DURATION" => ev.duration = parse_ics_duration(val.trim()),
            "RRULE" => ev.rrule = Some(val.trim().to_string()),
            "EXDATE" => {
                for part in val.split(',') {
                    if let Some((dt, _)) = parse_ics_dt(key_part, part.trim()) {
                        ev.exdates.insert(dt.date_naive());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[derive(Default)]
struct RawEvent {
    summary: Option<String>,
    location: Option<String>,
    description: Option<String>,
    url: Option<String>,
    cancelled: bool,
    dtstart: Option<(DateTime<Local>, bool)>,
    dtend: Option<(DateTime<Local>, bool)>,
    duration: Option<Duration>,
    rrule: Option<String>,
    exdates: HashSet<NaiveDate>,
}

fn expand_event(
    ev: &RawEvent,
    color: Option<Rgb>,
    from: DateTime<Local>,
    to: DateTime<Local>,
    out: &mut Vec<CalendarItem>,
) {
    if ev.cancelled {
        return;
    }
    let Some((start0, all_day)) = ev.dtstart else {
        return;
    };
    let dur = if let Some((end0, _)) = ev.dtend {
        (end0 - start0).max(Duration::zero())
    } else if let Some(d) = ev.duration {
        d
    } else if all_day {
        Duration::days(1)
    } else {
        Duration::zero()
    };

    let title = ev
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("(No title)")
        .to_string();
    let location = ev
        .location
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let join_url = find_join_link(&[
        location.as_deref(),
        ev.description.as_deref(),
        ev.url.as_deref(),
    ]);

    let mut push_occ = |occ_start: DateTime<Local>| {
        if ev.exdates.contains(&occ_start.date_naive()) {
            return;
        }
        let occ_end = occ_start + dur;
        if occ_start < to && (occ_end > from || occ_start >= from) {
            out.push(CalendarItem {
                title: title.clone(),
                start: occ_start,
                end: occ_end,
                all_day,
                location: location.clone(),
                join_url: join_url.clone(),
                color,
            });
        }
    };

    let Some(ref rrule) = ev.rrule else {
        push_occ(start0);
        return;
    };

    // Expand basic RFC 5545 RRULEs (DAILY/WEEKLY/MONTHLY/YEARLY, INTERVAL, COUNT, UNTIL, BYDAY)
    let mut freq = "";
    let mut interval: i64 = 1;
    let mut count: Option<usize> = None;
    let mut until: Option<DateTime<Local>> = None;
    let mut byday: Vec<Weekday> = Vec::new();
    for part in rrule.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            match k.to_ascii_uppercase().as_str() {
                "FREQ" => freq = v,
                "INTERVAL" => interval = v.parse::<i64>().unwrap_or(1).max(1),
                "COUNT" => count = v.parse::<usize>().ok(),
                "UNTIL" => until = parse_ics_dt("", v).map(|x| x.0),
                "BYDAY" => {
                    for d in v.split(',') {
                        let code = d.trim_start_matches(|c: char| c.is_ascii_digit() || c == '+' || c == '-');
                        if let Some(wd) = match code {
                            "MO" => Some(Weekday::Mon),
                            "TU" => Some(Weekday::Tue),
                            "WE" => Some(Weekday::Wed),
                            "TH" => Some(Weekday::Thu),
                            "FR" => Some(Weekday::Fri),
                            "SA" => Some(Weekday::Sat),
                            "SU" => Some(Weekday::Sun),
                            _ => None,
                        } {
                            byday.push(wd);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let mut produced = 0usize;
    let time = start0.time();
    let mut cur_date = start0.date_naive();
    let to_date = to.date_naive();

    for step in 0..4000 {
        if cur_date > to_date {
            break;
        }
        if let Some(max_c) = count {
            if produced >= max_c {
                break;
            }
        }
        let occ_dt = Local
            .from_local_datetime(&cur_date.and_time(time))
            .earliest()
            .unwrap_or(start0);
        if let Some(u) = until {
            if occ_dt > u {
                break;
            }
        }
        if freq.eq_ignore_ascii_case("WEEKLY") && !byday.is_empty() {
            for offset in 0..7 {
                let d = cur_date + Duration::days(offset);
                if d < start0.date_naive() || d > to_date {
                    continue;
                }
                if byday.contains(&d.weekday()) {
                    let dt = Local
                        .from_local_datetime(&d.and_time(time))
                        .earliest()
                        .unwrap_or(start0);
                    if let Some(u) = until {
                        if dt > u {
                            break;
                        }
                    }
                    if let Some(max_c) = count {
                        if produced >= max_c {
                            break;
                        }
                    }
                    produced += 1;
                    push_occ(dt);
                }
            }
            cur_date += Duration::weeks(interval);
        } else {
            produced += 1;
            push_occ(occ_dt);
            cur_date = match freq.to_ascii_uppercase().as_str() {
                "DAILY" => cur_date + Duration::days(interval),
                "WEEKLY" => cur_date + Duration::weeks(interval),
                "MONTHLY" => add_months(cur_date, interval as i32),
                "YEARLY" => add_months(cur_date, (interval * 12) as i32),
                _ => break,
            };
        }
        if step == 3999 {
            break;
        }
    }
}

fn add_months(date: NaiveDate, months: i32) -> NaiveDate {
    let total = date.year() * 12 + (date.month0() as i32) + months;
    let y = total.div_euclid(12);
    let m0 = total.rem_euclid(12) as u32;
    let mut d = date.day();
    loop {
        if let Some(nd) = NaiveDate::from_ymd_opt(y, m0 + 1, d) {
            return nd;
        }
        if d <= 1 {
            return date;
        }
        d -= 1;
    }
}

fn parse_ics_dt(key_part: &str, val: &str) -> Option<(DateTime<Local>, bool)> {
    let v = val.trim();
    let is_date = key_part.to_ascii_uppercase().contains("VALUE=DATE") && !v.contains('T');
    if v.len() == 8 && !v.contains('T') {
        let d = NaiveDate::parse_from_str(v, "%Y%m%d").ok()?;
        let dt = Local
            .from_local_datetime(&d.and_hms_opt(0, 0, 0)?)
            .earliest()?;
        return Some((dt, true));
    }
    let clean = v.trim_end_matches('Z');
    let ndt = NaiveDateTime::parse_from_str(clean, "%Y%m%dT%H%M%S").ok()?;
    if v.ends_with('Z') {
        let utc_dt = Utc.from_utc_datetime(&ndt);
        return Some((utc_dt.with_timezone(&Local), is_date));
    }
    let tzid = key_part
        .split(';')
        .find_map(|p| p.strip_prefix("TZID=").or_else(|| p.strip_prefix("tzid=")));
    if let Some(tz) = tzid {
        if let Some(offset_mins) = windows_or_iana_offset_minutes(tz) {
            let utc_dt = Utc.from_utc_datetime(&(ndt - Duration::minutes(offset_mins)));
            return Some((utc_dt.with_timezone(&Local), is_date));
        }
    }
    let dt = Local.from_local_datetime(&ndt).earliest()?;
    Some((dt, is_date))
}

fn windows_or_iana_offset_minutes(tz: &str) -> Option<i64> {
    let l = tz.to_ascii_lowercase();
    if l == "utc" || l == "gmt" || l == "etc/utc" {
        return Some(0);
    }
    if l.contains("new_york") || l.contains("eastern") {
        return Some(-5 * 60);
    }
    if l.contains("chicago") || l.contains("central") {
        return Some(-6 * 60);
    }
    if l.contains("denver") || l.contains("mountain") {
        return Some(-7 * 60);
    }
    if l.contains("los_angeles") || l.contains("pacific") {
        return Some(-8 * 60);
    }
    if l.contains("kolkata") || l.contains("calcutta") || l.contains("india") {
        return Some(5 * 60 + 30);
    }
    if l.contains("london") {
        return Some(0);
    }
    if l.contains("berlin") || l.contains("paris") {
        return Some(60);
    }
    if l.contains("tokyo") {
        return Some(9 * 60);
    }
    None
}

fn parse_ics_duration(val: &str) -> Option<Duration> {
    let s = val.strip_prefix('P')?;
    let mut mins = 0i64;
    let mut days = 0i64;
    let mut num = String::new();
    let mut in_time = false;
    for ch in s.chars() {
        if ch == 'T' {
            in_time = true;
            continue;
        }
        if ch.is_ascii_digit() {
            num.push(ch);
            continue;
        }
        let n = num.parse::<i64>().unwrap_or(0);
        num.clear();
        match (in_time, ch) {
            (false, 'D') => days += n,
            (false, 'W') => days += n * 7,
            (true, 'H') => mins += n * 60,
            (true, 'M') => mins += n,
            (true, 'S') => mins += n / 60,
            _ => {}
        }
    }
    Some(Duration::days(days) + Duration::minutes(mins))
}

fn unescape_ics(s: &str) -> String {
    s.replace("\\n", "\n")
        .replace("\\N", "\n")
        .replace("\\,", ",")
        .replace("\\;", ";")
        .replace("\\\\", "\\")
}

const _: fn() = || {
    let _ = NaiveTime::from_hms_opt(0, 0, 0);
};
