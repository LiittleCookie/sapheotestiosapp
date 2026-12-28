//! Quoi envoyer, et quand. Aucune horloge ni réseau ici : tout se teste.
//!
//! Une seule activité par iPhone, pour tous les agents du serveur. iOS n'accorde qu'un petit nombre
//! d'envois pressés : ils sont réservés à ce qui change vraiment, le reste attend quinze secondes.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use merja_protocol::live::{Live, LiveMood};
use merja_protocol::push::{PushPreferences, PushWhen};

use crate::live::Reading;

/// Une demande réglée aussitôt sur le Mac ne fait pas vibrer le téléphone.
pub const ASK_GRACE_MS: i64 = 3_000;
/// Un travail plus court ne mérite pas d'activité, ni qu'on annonce sa fin.
const WORTH_MS: i64 = 20_000;
const PROGRESS_EVERY_MS: i64 = 15_000;
/// Le relais sert tout le monde : ce qui n'est qu'un avancement y passe quatre fois moins souvent.
const RELAYED_EVERY_MS: i64 = 60_000;
/// Sans nouvelle depuis ce délai, iOS grise l'activité : on l'entretient avant.
const HEARTBEAT_MS: i64 = 8 * 60_000;
pub const STALE_MS: i64 = 20 * 60_000;
/// Après la dernière fin, l'île reste un moment : souvent, une autre demande suit.
const LINGER_MS: i64 = 2 * 60_000;
pub const DISMISS_MS: i64 = 30 * 60_000;
/// iOS arrête toute activité après huit heures.
const OLD_MS: i64 = 7 * 3_600_000 + 45 * 60_000;
/// L'app, réveillée, a ce délai pour rendre le jeton de l'activité lancée.
const START_ANSWER_MS: i64 = 60_000;
/// Un lancement resté sans réponse n'est pas retenté tout de suite : les activités s'empileraient.
const START_RETRY_MS: i64 = 30 * 60_000;
/// iOS réveille une app quand il le veut bien, mais rarement plus tard.
const WAKE_ANSWER_MS: i64 = 5 * 60_000;
/// Un appareil qui parle à l'agent n'est noté qu'une fois par intervalle.
const SEEN_EVERY_MS: i64 = crate::auth::SEEN_INTERVAL_MS;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    Asks,
    Done(String),
    Limited(String),
    /// Lancement discret, sans son.
    Working,
}

/// Une nouvelle à montrer. Sans bruit quand elle vient d'une session menée par une autre, ou qu'une vraie
/// notification sonne déjà pour elle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    pub note: Note,
    pub silent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Start(News),
    Update {
        urgent: bool,
        note: Option<News>,
    },
    End {
        dismiss_at_ms: i64,
    },
    Alert(News),
    /// Réveille l'app, qui montre elle-même la nouvelle.
    Wake(News),
    /// Retire du téléphone les notifications de demandes réglées ailleurs.
    Withdraw(Vec<String>),
}

/// Ce que l'appareil peut recevoir.
#[derive(Debug, Clone, Copy)]
pub struct Reach {
    pub preferences: PushPreferences,
    pub alerts: bool,
    pub start: bool,
    /// Début de l'activité dont le jeton est connu.
    pub activity: Option<i64>,
    /// Dernier signe de vie de l'appareil.
    pub seen_ms: Option<i64>,
    /// Joint par le relais de l'éditeur, faute de clé sur ce serveur.
    pub relayed: bool,
}

/// Ce qui a déjà été dit à un appareil.
#[derive(Debug, Default)]
pub struct Memory {
    primed: bool,
    asked: HashSet<String>,
    /// Demandes montrées par une notification ordinaire, à retirer une fois réglées.
    posted: HashSet<String>,
    ended: HashSet<(String, i64)>,
    pressing: Option<u64>,
    detail: Option<u64>,
    sent_at_ms: i64,
    quiet_since_ms: Option<i64>,
    started_at_ms: Option<i64>,
    /// Premier réveil resté sans vérification.
    woken_at_ms: Option<i64>,
}

fn digest(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Ce qui mérite d'arriver tout de suite.
fn pressing(live: &Live) -> u64 {
    let moods: Vec<_> = live.lines.iter().map(|line| (&line.session, line.mood)).collect();
    let ask = live.ask.as_ref().map(|ask| (&ask.request, ask.others));
    digest((live.working, live.waiting, moods, ask))
}

/// Tout ce qui se voit, hormis l'heure du relevé.
fn detail(live: &Live) -> u64 {
    digest(serde_json::to_string(&Live { at_ms: 0, ..live.clone() }).unwrap_or_default())
}

impl Memory {
    /// L'activité est finie ou perdue : la suivante repart de rien.
    pub fn forget_activity(&mut self) {
        (self.pressing, self.detail, self.quiet_since_ms) = (None, None, None);
    }

    /// L'app vient de rendre le jeton attendu, ou en montre une nouvelle.
    pub fn activity_known(&mut self) {
        self.started_at_ms = None;
        self.forget_activity();
    }

    fn news(&mut self, reading: &Reading, wants: PushPreferences, now: i64) -> Option<News> {
        let fresh = |asked: &HashSet<String>, id: &String, at: i64| {
            !asked.contains(id) && now - at >= ASK_GRACE_MS
        };
        let asks: Vec<String> = reading
            .asks
            .iter()
            .filter(|ask| fresh(&self.asked, &ask.request, ask.at_ms))
            .map(|ask| ask.request.clone())
            .collect();
        let news = !asks.is_empty();
        let by_led = |session: &String| reading.led.contains(session);
        let led_asks = reading
            .asks
            .iter()
            .filter(|ask| asks.contains(&ask.request))
            .all(|ask| by_led(&ask.session));
        self.asked.extend(asks);
        self.asked.retain(|id| reading.asks.iter().any(|ask| ask.request == *id));

        let mut ends = Vec::new();
        for line in &reading.live.lines {
            if !matches!(line.mood, LiveMood::Done | LiveMood::Limited) {
                continue;
            }
            let new = self.ended.insert((line.session.clone(), line.since_ms));
            let note = match line.mood {
                LiveMood::Limited if wants.limits => Note::Limited(line.name.clone()),
                LiveMood::Done if wants.done && line.worked_ms.is_some_and(|ms| ms >= WORTH_MS) => {
                    Note::Done(line.name.clone())
                }
                _ => continue,
            };
            if new && self.primed {
                ends.push(News { note, silent: by_led(&line.session) });
            }
        }
        let shown = |(id, since): &(String, i64)| {
            reading.live.lines.iter().any(|line| line.session == *id && line.since_ms == *since)
        };
        self.ended.retain(shown);
        self.primed = true;
        if news && wants.asks {
            return Some(News { note: Note::Asks, silent: led_asks });
        }
        // Plusieurs fins au même instant : une seule nouvelle, celle qui a le droit de s'entendre.
        ends.sort_by_key(|end| end.silent);
        ends.into_iter().next()
    }

    /// Prochains envois. Les considérer comme faits : un envoi perdu se rattrape au suivant.
    pub fn next(&mut self, reading: &Reading, reach: Reach, now: i64) -> Vec<Step> {
        let live = &reading.live;
        let mut steps = Vec::new();
        let settled: Vec<String> = self
            .posted
            .extract_if(|id| !reading.asks.iter().any(|ask| ask.request == *id))
            .collect();
        if !settled.is_empty() && reach.alerts {
            steps.push(Step::Withdraw(settled));
        }
        let note = self.news(reading, reach.preferences, now);
        if reach.preferences.when == PushWhen::Running {
            steps.extend(self.through_the_app(note, reading, reach, now));
            return steps;
        }
        let asks = note.as_ref().is_some_and(|news| news.note == Note::Asks);
        // Une demande passe toujours par une vraie notification : elle seule se montre malgré « Ne pas
        // déranger », et elle porte les boutons de réponse. L'activité la montre alors sans bruit.
        let rings = asks && reach.alerts;
        let quiet =
            |note: Option<News>| note.map(|news| News { silent: news.silent || rings, ..news });
        let active = live.working + live.waiting > 0;

        let Some(started_at) = reach.activity.filter(|_| reach.preferences.activity) else {
            let waiting = self.started_at_ms.map(|at| now - at);
            let awaited = waiting.is_some_and(|ms| ms < START_ANSWER_MS);
            let may_start = reach.start
                && reach.preferences.activity
                && waiting.is_none_or(|ms| ms >= START_RETRY_MS);
            let long = live
                .lines
                .iter()
                .any(|line| line.mood == LiveMood::Working && now - line.since_ms >= WORTH_MS);
            let starts = may_start && active && (asks || long);
            if starts {
                self.started_at_ms = Some(now);
                let working = News { note: Note::Working, silent: true };
                steps.push(Step::Start(quiet(note.clone()).unwrap_or(working)));
            }
            // L'activité lancée à l'instant montre déjà l'état du moment.
            let settled = awaited && asks && live.waiting == 0;
            if let Some(note) = note.filter(|_| reach.alerts && (asks || !starts) && !settled) {
                steps.push(self.alert(note, reading));
            }
            return steps;
        };
        let alert = note.clone().filter(|_| rings).map(|news| self.alert(news, reading));

        if now - started_at >= OLD_MS {
            self.forget_activity();
            steps.push(Step::End { dismiss_at_ms: now });
            steps.extend(alert);
            return steps;
        }
        let (press, all) = (Some(pressing(live)), Some(detail(live)));
        if active {
            self.quiet_since_ms = None;
        } else {
            let since = *self.quiet_since_ms.get_or_insert(now);
            if now - since >= LINGER_MS && note.is_none() {
                self.forget_activity();
                steps.push(Step::End { dismiss_at_ms: now + DISMISS_MS });
                return steps;
            }
        }
        let urgent = note.is_some() || press != self.pressing;
        let elapsed = now - self.sent_at_ms;
        let every = if reach.relayed { RELAYED_EVERY_MS } else { PROGRESS_EVERY_MS };
        let progress = all != self.detail && elapsed >= every;
        if urgent || progress || (active && elapsed >= HEARTBEAT_MS) {
            (self.pressing, self.detail, self.sent_at_ms) = (press, all, now);
            steps.push(Step::Update { urgent, note: note.filter(|_| !rings) });
        }
        steps.extend(alert);
        steps
    }

    /// L'app ouverte montre tout elle-même. Restée muette après un réveil, elle a été fermée : son activité, que
    /// plus rien ne tient à jour, quitte l'écran.
    fn through_the_app(
        &mut self,
        note: Option<News>,
        reading: &Reading,
        reach: Reach,
        now: i64,
    ) -> Vec<Step> {
        let mut steps = Vec::new();
        if let Some(woken) = self.woken_at_ms.filter(|at| now - at >= WAKE_ANSWER_MS) {
            self.woken_at_ms = None;
            let silent = reach.seen_ms.is_none_or(|seen| seen < woken - SEEN_EVERY_MS);
            if silent && reach.activity.is_some() {
                self.forget_activity();
                steps.push(Step::End { dismiss_at_ms: now });
            }
        }
        if let Some(note) = note.filter(|_| reach.alerts) {
            self.woken_at_ms.get_or_insert(now);
            self.remember(&note, reading);
            steps.push(Step::Wake(note));
        }
        steps
    }

    /// Une demande affichée se retire quand elle est réglée ailleurs.
    fn remember(&mut self, news: &News, reading: &Reading) {
        if news.note == Note::Asks {
            self.posted.extend(reading.asks.iter().map(|ask| ask.request.clone()));
        }
    }

    fn alert(&mut self, news: News, reading: &Reading) -> Step {
        self.remember(&news, reading);
        Step::Alert(news)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use merja_protocol::live::{LiveAsk, LiveAskContent, LiveLine, LiveTasks};
    use merja_protocol::sessions::SessionKind;

    const REACH: Reach = Reach {
        preferences: PushPreferences {
            activity: true,
            asks: true,
            done: true,
            limits: true,
            when: PushWhen::Always,
        },
        alerts: true,
        start: true,
        activity: None,
        seen_ms: None,
        relayed: false,
    };

    fn line(id: &str, mood: LiveMood, since_ms: i64, worked_ms: Option<i64>) -> LiveLine {
        LiveLine {
            session: id.into(),
            name: id.into(),
            folder: None,
            kind: SessionKind::Claude,
            assistant: None,
            mood,
            since_ms,
            step: None,
            tasks: None,
            agents: 0,
            worked_ms,
        }
    }

    fn reading(lines: Vec<LiveLine>, asks: &[(&str, i64)]) -> Reading {
        let of =
            |mood| u32::try_from(lines.iter().filter(|line| line.mood == mood).count()).unwrap();
        let ask = |(id, at_ms): &(&str, i64)| LiveAsk {
            session: "a".into(),
            request: (*id).into(),
            at_ms: *at_ms,
            content: LiveAskContent::Folder { path: "/x".into(), choices: Vec::new() },
            others: 0,
        };
        let asks: Vec<LiveAsk> = asks.iter().map(ask).collect();
        let live = Live {
            at_ms: 0,
            server: "vps".into(),
            working: of(LiveMood::Working),
            waiting: of(LiveMood::Asking),
            lines,
            more: 0,
            ask: asks.first().cloned(),
        };
        Reading { live, asks, led: HashSet::new() }
    }

    fn own(note: Note) -> News {
        News { note, silent: false }
    }

    fn hushed(note: Note) -> News {
        News { note, silent: true }
    }

    fn working(since: i64) -> Reading {
        reading(vec![line("a", LiveMood::Working, since, None)], &[])
    }

    fn asking(at: i64) -> Reading {
        reading(vec![line("a", LiveMood::Asking, at, None)], &[("r", at)])
    }

    fn done(at: i64, worked: i64) -> Reading {
        reading(vec![line("a", LiveMood::Done, at, Some(worked))], &[])
    }

    #[test]
    fn a_short_work_starts_nothing_and_a_long_one_starts_once() {
        let mut memory = Memory::default();
        assert_eq!(memory.next(&working(0), REACH, 5_000), []);
        assert_eq!(memory.next(&working(0), REACH, 20_000), [Step::Start(hushed(Note::Working))]);
        assert_eq!(memory.next(&working(0), REACH, 40_000), []);
    }

    #[test]
    fn a_question_starts_the_activity_after_the_grace() {
        let mut memory = Memory::default();
        assert_eq!(memory.next(&asking(0), REACH, 1_000), []);
        assert_eq!(
            memory.next(&asking(0), REACH, 3_000),
            [Step::Start(hushed(Note::Asks)), Step::Alert(own(Note::Asks))]
        );
        // Réglée sur le Mac pendant le délai : rien ne sonne.
        let mut memory = Memory::default();
        assert_eq!(memory.next(&asking(0), REACH, 1_000), []);
        assert_eq!(memory.next(&working(0), REACH, 4_000), []);
    }

    #[test]
    fn a_lost_start_falls_back_to_plain_notifications_then_withdraws_them() {
        let mut memory = Memory::default();
        memory.next(&working(0), REACH, 20_000);
        let steps = memory.next(&asking(100_000), REACH, 104_000);
        assert_eq!(steps, [Step::Alert(own(Note::Asks))]);
        assert_eq!(memory.next(&asking(100_000), REACH, 105_000), []);
        let steps = memory.next(&working(100_000), REACH, 106_000);
        assert_eq!(steps, [Step::Withdraw(vec!["r".into()])]);
    }

    #[test]
    fn the_activity_is_told_at_once_what_matters_and_the_rest_in_time() {
        let reach = Reach { activity: Some(0), ..REACH };
        let mut memory = Memory::default();
        let update = |urgent, note| Step::Update { urgent, note };
        assert_eq!(memory.next(&working(0), reach, 1_000), [update(true, None)]);
        assert_eq!(memory.next(&working(0), reach, 2_000), []);
        let mut moved = working(0);
        moved.live.lines[0].tasks = Some(LiveTasks { done: 1, total: 3, current: None });
        assert_eq!(memory.next(&moved, reach, 5_000), []);
        assert_eq!(memory.next(&moved, reach, 16_000), [update(false, None)]);
        assert_eq!(memory.next(&asking(20_000), reach, 20_500), [update(true, None)]);
        assert_eq!(
            memory.next(&asking(20_000), reach, 23_000),
            [update(true, None), Step::Alert(own(Note::Asks))]
        );
        let steps = memory.next(&working(0), reach, 23_000 + 1_000);
        assert_eq!(steps, [Step::Withdraw(vec!["r".into()]), update(true, None)]);
        assert_eq!(memory.next(&working(0), reach, 24_000 + HEARTBEAT_MS), [update(false, None)]);
    }

    #[test]
    fn through_the_relay_progress_waits_longer_and_a_question_does_not() {
        let reach = Reach { activity: Some(0), relayed: true, ..REACH };
        let mut memory = Memory::default();
        let update = |urgent, note| Step::Update { urgent, note };
        assert_eq!(memory.next(&working(0), reach, 1_000), [update(true, None)]);
        let mut moved = working(0);
        moved.live.lines[0].tasks = Some(LiveTasks { done: 1, total: 3, current: None });
        assert_eq!(memory.next(&moved, reach, 60_000), []);
        assert_eq!(memory.next(&moved, reach, 61_000), [update(false, None)]);
        assert_eq!(memory.next(&asking(61_500), reach, 62_000), [update(true, None)]);
    }

    #[test]
    fn an_end_is_announced_then_the_activity_leaves() {
        let reach = Reach { activity: Some(0), ..REACH };
        let mut memory = Memory::default();
        memory.next(&working(0), reach, 1_000);
        let note = Some(own(Note::Done("a".into())));
        let steps = memory.next(&done(60_000, 59_000), reach, 60_000);
        assert_eq!(steps, [Step::Update { urgent: true, note }]);
        assert_eq!(memory.next(&done(60_000, 59_000), reach, 100_000), []);
        let at = 60_000 + LINGER_MS;
        let steps = memory.next(&done(60_000, 59_000), reach, at);
        assert_eq!(steps, [Step::End { dismiss_at_ms: at + DISMISS_MS }]);
    }

    #[test]
    fn old_news_and_short_works_stay_silent() {
        let quiet = Reach { start: false, ..REACH };
        // Fin déjà là quand l'agent démarre.
        assert_eq!(Memory::default().next(&done(0, 90_000), quiet, 1_000), []);
        let mut memory = Memory::default();
        memory.next(&working(0), quiet, 0);
        assert_eq!(memory.next(&done(9_000, 9_000), quiet, 9_000), []);
        memory.next(&working(10_000), quiet, 10_000);
        let steps = memory.next(&done(90_000, 80_000), quiet, 90_000);
        assert_eq!(steps, [Step::Alert(own(Note::Done("a".into())))]);
    }

    #[test]
    fn a_led_session_gives_way_and_is_marked() {
        let quiet = Reach { start: false, ..REACH };
        let both = |mut reading: Reading| {
            // La session menée passe la première dans la liste.
            let mut led = reading.live.lines[0].clone();
            led.session = "led".into();
            led.name = "led".into();
            reading.live.lines.insert(0, led);
            reading.led = HashSet::from(["led".to_owned()]);
            reading
        };
        let mut memory = Memory::default();
        memory.next(&both(working(0)), quiet, 0);
        let steps = memory.next(&both(done(90_000, 80_000)), quiet, 90_000);
        assert_eq!(steps, [Step::Alert(own(Note::Done("a".into())))]);

        let mut asked = asking(0);
        asked.led = asked.asks.iter().map(|ask| ask.session.clone()).collect();
        let steps = Memory::default().next(&asked, quiet, 9_000);
        assert_eq!(steps, [Step::Alert(News { note: Note::Asks, silent: true })]);
    }

    #[test]
    fn a_question_is_never_lost_and_rings_once() {
        // Notifications refusées dans iOS : l'activité est seule à pouvoir sonner.
        let activity = Reach { activity: Some(0), alerts: false, ..REACH };
        let steps = Memory::default().next(&asking(0), activity, 3_000);
        assert_eq!(steps, [Step::Update { urgent: true, note: Some(own(Note::Asks)) }]);
        // L'activité se referme au même instant : la question part quand même.
        let steps = Memory::default().next(
            &asking(OLD_MS - 3_000),
            Reach { alerts: true, ..activity },
            OLD_MS,
        );
        assert_eq!(steps, [Step::End { dismiss_at_ms: OLD_MS }, Step::Alert(own(Note::Asks))]);
    }

    #[test]
    fn an_app_that_shows_by_itself_is_only_woken() {
        let preferences = PushPreferences { when: PushWhen::Running, ..REACH.preferences };
        let reach = Reach { preferences, activity: Some(0), seen_ms: Some(0), ..REACH };
        let mut memory = Memory::default();
        assert_eq!(memory.next(&working(0), reach, 60_000), []);
        let asked = 1_000_000;
        assert_eq!(
            memory.next(&asking(asked - 5_000), reach, asked),
            [Step::Wake(own(Note::Asks))]
        );
        let later = asked + WAKE_ANSWER_MS;
        assert_eq!(memory.next(&asking(asked - 5_000), reach, later - 1), []);
        // Aucun signe de vie : l'app est fermée, son activité s'en va, une seule fois.
        let end = [Step::End { dismiss_at_ms: later }];
        assert_eq!(memory.next(&asking(asked - 5_000), reach, later), end);
        assert_eq!(memory.next(&asking(asked - 5_000), reach, later + 1), []);

        // Réveillée, elle a répondu : son activité reste.
        let alive = Reach { seen_ms: Some(asked), ..reach };
        let mut memory = Memory::default();
        memory.next(&asking(asked - 5_000), alive, asked);
        assert_eq!(memory.next(&asking(asked - 5_000), alive, later), []);
        // Réglée ailleurs, sa notification se retire aussi.
        let steps = memory.next(&working(0), alive, later + 1_000);
        assert_eq!(steps, [Step::Withdraw(vec!["r".into()])]);
        // Rien n'est lancé à sa place, même sans activité.
        let none = Reach { activity: None, ..reach };
        assert_eq!(Memory::default().next(&working(0), none, 900_000), []);
    }

    #[test]
    fn an_activity_near_eight_hours_is_replaced() {
        let mut memory = Memory::default();
        let reach = Reach { activity: Some(0), ..REACH };
        assert_eq!(memory.next(&working(0), reach, OLD_MS), [Step::End { dismiss_at_ms: OLD_MS }]);
        assert_eq!(
            memory.next(&working(0), REACH, OLD_MS + 1),
            [Step::Start(hushed(Note::Working))]
        );
    }

    #[test]
    fn refused_kinds_are_never_sent() {
        let nothing = PushPreferences {
            activity: false,
            asks: false,
            done: false,
            limits: false,
            when: PushWhen::Always,
        };
        let reach = Reach { preferences: nothing, activity: Some(0), ..REACH };
        let mut memory = Memory::default();
        for (reading, now) in
            [(asking(0), 9_000), (working(0), 60_000), (done(61_000, 60_000), 61_000)]
        {
            assert_eq!(memory.next(&reading, reach, now), []);
        }
    }
}
