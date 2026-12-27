//! Limites d'un compte Claude demandées à sa CLI par `/usage` : sans session ouverte depuis Relay,
//! la ligne d'état n'apporte rien.

use std::path::Path;
use std::time::{Duration, Instant};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use relay_protocol::tools::ToolId;
use serde::Deserialize;

use super::{Reading, UsageIndex};
use crate::accounts::AccountRef;
use crate::{run, tools, util};

/// Dossier de travail du relevé, sous l'état de l'agent : aucun projet n'y est chargé.
const FOLDER: &str = "usage-cwd";
const LIMIT: Duration = Duration::from_secs(30);
/// Âge en deçà duquel un relevé réussi n'est pas refait.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// Attente minimale après un échec, ou quand une limite atteinte presse.
const RETRY: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Survey {
    /// Dernier relevé réussi.
    pub(super) readings: Vec<Reading>,
    running: bool,
    failed: bool,
    started: Option<Instant>,
    started_at_ms: i64,
}

impl Survey {
    fn due(&self, reached: bool, now: Instant) -> bool {
        let wait = if reached || self.failed { RETRY } else { FRESH };
        !self.running && self.started.is_none_or(|at| now.saturating_duration_since(at) >= wait)
    }

    #[cfg(test)]
    pub(super) fn forget_delay(&mut self) {
        self.started = None;
    }
}

impl UsageIndex {
    /// Réserve le relevé d'un compte. `false` s'il est en cours, ou trop récent.
    pub fn begin_reading(&self, account: &AccountRef, reached: bool) -> bool {
        let mut state = self.inner.lock();
        let survey = state.surveys.entry(account.config_dir.clone()).or_default();
        let now = Instant::now();
        if !survey.due(reached, now) {
            return false;
        }
        (survey.running, survey.started) = (true, Some(now));
        survey.started_at_ms = util::now_ms();
        true
    }

    /// Range le résultat ; un échec garde les chiffres d'avant. `true` s'il y en a de nouveaux.
    pub fn end_reading(&self, account: &AccountRef, readings: Option<Vec<Reading>>) -> bool {
        let mut state = self.inner.lock();
        let survey = state.surveys.entry(account.config_dir.clone()).or_default();
        (survey.running, survey.failed) = (false, readings.is_none());
        let Some(mut readings) = readings else { return false };
        // Daté du départ : une ligne d'état écrite pendant le relevé reste plus récente.
        for reading in &mut readings {
            reading.observed_at_ms = survey.started_at_ms;
        }
        survey.readings = readings;
        true
    }
}

/// Interroge la CLI. `None` si elle échoue ou ne donne aucune limite lisible.
pub async fn read(account: &AccountRef, home: &Path, state_dir: &Path) -> Option<Vec<Reading>> {
    let found = tools::find(ToolId::Claude, home)?;
    let folder = state_dir.join(FOLDER);
    util::create_private_dir(&folder).ok()?;
    let mut command = run::command(&found.path);
    run::forget_ai_session(&mut command);
    command.envs(account.environment()).current_dir(&folder).args([
        "-p",
        "/usage",
        "--output-format",
        "json",
        "--no-session-persistence",
    ]);
    // La sortie n'est jamais journalisée.
    let readings = match run::capture(&mut command, LIMIT).await {
        Ok(output) if output.success => parse(&output.stdout, util::now_ms()),
        _ => None,
    };
    if readings.is_none() {
        tracing::debug!("the limits of an account could not be read");
    }
    readings
}

fn parse(json: &[u8], now: i64) -> Option<Vec<Reading>> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        is_error: bool,
        result: String,
    }
    let answer: Answer = serde_json::from_slice(json).ok()?;
    if answer.is_error {
        return None;
    }
    let mut readings: Vec<Reading> = Vec::new();
    for reading in answer.result.lines().filter_map(|line| window(line, now)) {
        let same = |known: &Reading| {
            known.window_minutes == reading.window_minutes && known.model == reading.model
        };
        if !readings.iter().any(same) {
            readings.push(reading);
        }
    }
    (!readings.is_empty()).then_some(readings)
}

/// `Current week (Opus): 8% used · day 5 of 7 · resets Dec 24, 6pm (Europe/Paris)`. Les comptes
/// d'équipe ajoutent l'avancement de la fenêtre : tout segment inconnu est ignoré.
fn window(line: &str, now: i64) -> Option<Reading> {
    let (name, rest) = line.trim().strip_prefix("Current ")?.split_once(':')?;
    let (window_minutes, model) = match name.trim() {
        "session" => (300, None),
        "week" | "week (all models)" => (10_080, None),
        other => {
            let model = other.strip_prefix("week (")?.strip_suffix(')')?;
            (10_080, Some(model.chars().filter(|c| !c.is_control()).take(40).collect()))
        }
    };
    let mut segments = rest.split(['·', '•', '|']).map(str::trim);
    let percent = segments.next()?.strip_suffix("% used")?;
    let used_percent =
        percent.parse::<f64>().ok().filter(|used| used.is_finite() && *used >= 0.0)?;
    let resets_at_ms = segments
        .find_map(|segment| segment.strip_prefix("resets "))
        .and_then(|text| reset(text, now));
    Some(Reading { window_minutes, model, used_percent, resets_at_ms, observed_at_ms: now })
}

/// `4:20pm`, `Dec 27, 4:20pm` ou `Jan 1, 2027, 2am`, suivis du fuseau entre parenthèses. Sans
/// année ni jour, l'échéance est la prochaine à venir.
fn reset(text: &str, now: i64) -> Option<i64> {
    let (moment, zone) = match text.split_once('(') {
        Some((moment, zone)) => (moment, TimeZone::get(zone.trim().strip_suffix(')')?).ok()?),
        None => (text, TimeZone::system()),
    };
    let parts: Vec<&str> = moment.split(',').map(str::trim).collect();
    let (day, year, time) = match parts.as_slice() {
        [time] => (None, None, *time),
        [day, time] => (Some(*day), None, *time),
        [day, year, time] => (Some(*day), Some(year.parse::<i16>().ok()?), *time),
        _ => return None,
    };
    let (clock, afternoon) = match time.strip_suffix("am") {
        Some(clock) => (clock, false),
        None => (time.strip_suffix("pm")?, true),
    };
    let (hour, minute) = clock.split_once(':').unwrap_or((clock, "0"));
    let hour = hour.parse::<i8>().ok().filter(|hour| (1..=12).contains(hour))?;
    let hour = hour % 12 + if afternoon { 12 } else { 0 };
    let minute = minute.parse::<i8>().ok()?;
    let at = |date: Date| {
        let moment = date.to_datetime(jiff::civil::Time::new(hour, minute, 0, 0).ok()?);
        Some(moment.to_zoned_datetime(zone.clone()).ok()?.timestamp().as_millisecond())
    };
    let today = Timestamp::from_millisecond(now).ok()?.to_zoned_datetime(zone.clone()).date();
    let Some(day) = day else {
        let same_day = at(today)?;
        let past = same_day < now - 3_600_000;
        return if past { at(today.checked_add(1.day()).ok()?) } else { Some(same_day) };
    };
    const MONTHS: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (month, day) = day.split_once(' ')?;
    let month = MONTHS.iter().position(|known| *known == month)?;
    let month = i8::try_from(month + 1).ok()?;
    let day = day.trim().parse::<i8>().ok()?;
    let in_year = |year: i16| at(Date::new(year, month, day).ok()?);
    if let Some(year) = year {
        return in_year(year);
    }
    let this_year = in_year(today.year())?;
    if this_year < now - 86_400_000 { in_year(today.year() + 1) } else { Some(this_year) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(text: &str) -> i64 {
        text.parse::<Timestamp>().unwrap().as_millisecond()
    }

    fn answer(result: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({ "is_error": false, "result": result })).unwrap()
    }

    type Shown = (u32, Option<String>, f64, Option<i64>);

    fn shown(readings: Vec<Reading>) -> Vec<Shown> {
        let shown = |r: Reading| (r.window_minutes, r.model, r.used_percent, r.resets_at_ms);
        readings.into_iter().map(shown).collect()
    }

    #[test]
    fn a_personal_account() {
        let text = "You are currently using your subscription to power your Claude Code usage\n\n\
            Current session: 14% used · resets Dec 27, 4:20pm (Europe/Paris)\n\
            Current week (all models): 60% used · resets Jan 1, 2027, 2am (Europe/Paris)\n\n\
            What's contributing to your usage?\n  82%  Start fresh · run /clear";
        let read = parse(&answer(text), ms("2026-12-27T10:00:00Z")).unwrap();
        assert_eq!(
            shown(read),
            [
                (300, None, 14.0, Some(ms("2026-12-27T15:20:00Z"))),
                (10_080, None, 60.0, Some(ms("2027-01-01T01:00:00Z"))),
            ]
        );
    }

    #[test]
    fn a_team_account() {
        let text = "Current session: 34% used · 3h 15m of 5h · resets Dec 22, 2:10pm (Europe/Paris)\n\
            Current week (all models): 22% used · day 5 of 7 · resets Dec 24, 6pm (Europe/Paris)\n\
            Current week (Opus): 8.5% used · resets Dec 24, 6pm (Europe/Paris) · inconnu\n\
            Current week (Sonnet): 3% used · day 5 of 7";
        let read = parse(&answer(text), ms("2026-12-22T11:25:00Z")).unwrap();
        let week = Some(ms("2026-12-24T17:00:00Z"));
        assert_eq!(
            shown(read),
            [
                (300, None, 34.0, Some(ms("2026-12-22T13:10:00Z"))),
                (10_080, None, 22.0, week),
                (10_080, Some("Opus".into()), 8.5, week),
                (10_080, Some("Sonnet".into()), 3.0, None),
            ]
        );
    }

    #[test]
    fn dates_without_year_or_day_and_unreadable_ones() {
        let now = ms("2026-12-30T12:00:00Z");
        assert_eq!(reset("Jan 2, 3am (UTC)", now), Some(ms("2027-01-02T03:00:00Z")));
        assert_eq!(reset("1pm (UTC)", now), Some(ms("2026-12-30T13:00:00Z")));
        assert_eq!(reset("8am (UTC)", now), Some(ms("2026-12-31T08:00:00Z")));
        assert_eq!(reset("12am (UTC)", now), Some(ms("2026-12-31T00:00:00Z")));
        for bad in ["soon", "13pm (UTC)", "Oct 40, 1pm (UTC)", "1pm (Mars/Olympus)", "1:99pm"] {
            assert_eq!(reset(bad, now), None, "{bad}");
        }
    }

    #[test]
    fn nothing_readable_gives_nothing() {
        for bad in [
            answer(""),
            answer("Current session: 5% used up quickly"),
            answer("Current session: unknown"),
            answer("Current month: 5% used"),
            br#"{"is_error":true,"result":"Current session: 5% used"}"#.to_vec(),
            br#"{"is_error":false}"#.to_vec(),
            b"Not logged in".to_vec(),
            Vec::new(),
        ] {
            assert_eq!(parse(&bad, 0), None, "{}", String::from_utf8_lossy(&bad));
        }
    }

    #[test]
    fn one_reading_at_a_time_then_a_delay() {
        let now = Instant::now();
        let after = |seconds| now + Duration::from_secs(seconds);
        let mut survey = Survey { started: Some(now), running: true, ..Survey::default() };
        assert!(!survey.due(true, after(3600)));
        survey.running = false;
        assert!(!survey.due(false, after(299)) && survey.due(false, after(300)));
        assert!(!survey.due(true, after(59)) && survey.due(true, after(60)));
        survey.failed = true;
        assert!(!survey.due(false, after(59)) && survey.due(false, after(60)));
    }
}
