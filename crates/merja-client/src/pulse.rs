//! Ce que font les agents en ce moment, tous serveurs confondus : l'icône de la barre de menus en vit,
//! fenêtre ouverte ou non.

use std::collections::{BTreeMap, HashMap, HashSet};

use merja_protocol::chat::ToolState;
use merja_protocol::queue::QueueHold;
use merja_protocol::sessions::{Session, SessionState};
use serde::Serialize;

use crate::sound::Moment;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mood {
    #[default]
    Idle,
    /// Un agent a fini depuis la dernière visite.
    Done,
    Working,
    /// Une question ou une autorisation attend : passe avant tout le reste.
    Asking,
}

/// Une session à montrer dans le menu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Line {
    pub server: String,
    pub session: String,
    pub name: String,
    /// Nom du dossier de travail.
    pub folder: String,
    pub mood: Mood,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Pulse {
    pub mood: Mood,
    /// Les plus pressantes d'abord.
    pub lines: Vec<Line>,
}

/// Ce qu'une lecture apprend.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct News {
    /// Un agent vient de finir.
    pub ended: bool,
    /// Le plus pressant de ce qui a changé.
    pub moment: Option<Moment>,
}

/// Une session à la dernière lecture.
#[derive(Debug, Clone, Copy)]
struct Before {
    busy: bool,
    waiting: bool,
    waiting_since_ms: Option<i64>,
    troubled: bool,
}

#[derive(Debug, Default)]
pub struct Watcher {
    servers: BTreeMap<String, Vec<Session>>,
    /// Dernière lecture de chaque serveur, gardée pendant une coupure.
    before: HashMap<String, HashMap<String, Before>>,
    finished: HashSet<(String, String)>,
}

fn works(session: &Session) -> bool {
    session.state == SessionState::Running
        && (session.working == Some(true)
            // Entre deux demandes à la suite, rien n'est fini.
            || (session.queued > 0 && session.queue_hold.is_none())
            || session.waits > 0
            || session.agents.iter().any(|agent| agent.state == ToolState::Running))
}

/// Une question, une autorisation, ou au repos une carte de changement de sujet.
fn asks(session: &Session) -> bool {
    session.state == SessionState::Running
        && (session.waiting || (session.topic && !works(session)))
}

/// Le compte ou l'envoi a été refusé : l'agent s'est arrêté sans avoir fini.
fn refused(session: &Session) -> bool {
    session.limited || session.queue_hold == Some(QueueHold::Failed)
}

impl Before {
    fn of(session: &Session) -> Self {
        Self {
            busy: works(session) || session.waiting || asks(session),
            waiting: asks(session),
            waiting_since_ms: session.waiting_since_ms,
            troubled: refused(session),
        }
    }

    /// Ce qui mérite un son entre deux lectures de la même session.
    fn moment(self, session: &Session) -> Option<Moment> {
        // Celle qui la mène rend compte du travail.
        if session.lead.is_some() {
            return None;
        }
        let now = Self::of(session);
        let asked_again = now.waiting_since_ms.is_some()
            && self.waiting_since_ms.is_some()
            && now.waiting_since_ms != self.waiting_since_ms;
        let lost = session.tool_left || session.state != SessionState::Running;
        if now.waiting && (!self.waiting || asked_again) {
            Some(Moment::Asks)
        } else if (now.troubled && !self.troubled) || (self.busy && lost) {
            Some(Moment::Error)
        } else if self.busy && !now.busy {
            Some(if now.troubled { Moment::Error } else { Moment::Done })
        } else {
            None
        }
    }
}

impl Watcher {
    /// Nouvelle liste d'un serveur. Une première liste n'apprend rien, une session neuve non plus.
    pub fn read(&mut self, server: &str, sessions: Vec<Session>) -> News {
        let now = sessions.iter().map(|session| (session.id.clone(), Before::of(session)));
        let before = self.before.insert(server.to_owned(), now.collect()).unwrap_or_default();
        let mut news = News::default();
        for session in &sessions {
            let key = (server.to_owned(), session.id.clone());
            let known = before.get(&session.id);
            news.moment = news.moment.max(known.and_then(|before| before.moment(session)));
            if works(session)
                || session.waiting
                || asks(session)
                || session.state != SessionState::Running
            {
                self.finished.remove(&key);
            } else if known.is_some_and(|before| before.busy) {
                news.ended |= self.finished.insert(key);
            }
        }
        // Une session fermée n'a plus rien à annoncer.
        self.finished
            .retain(|(on, id)| on != server || sessions.iter().any(|session| session.id == *id));
        self.servers.insert(server.to_owned(), sessions);
        news
    }

    /// Serveur injoignable : on ne sait plus ce qu'il fait. Ce qui y travaillait n'a pas fini pour autant.
    pub fn lose(&mut self, server: &str) {
        self.servers.remove(server);
    }

    pub fn forget(&mut self, server: &str) {
        self.lose(server);
        self.before.remove(server);
        self.finished.retain(|(on, _)| on != server);
    }

    /// L'utilisateur est revenu : ce qui a fini est vu.
    pub fn seen(&mut self) {
        self.finished.clear();
    }

    #[must_use]
    pub fn pulse(&self) -> Pulse {
        let mut lines: Vec<Line> = Vec::new();
        for (server, sessions) in &self.servers {
            for session in sessions {
                let key = (server.clone(), session.id.clone());
                let mood = if asks(session) {
                    Mood::Asking
                } else if works(session) {
                    Mood::Working
                } else if self.finished.contains(&key) {
                    Mood::Done
                } else {
                    continue;
                };
                let folder = session.cwd.rsplit('/').find(|part| !part.is_empty());
                lines.push(Line {
                    server: server.clone(),
                    session: session.id.clone(),
                    name: session.title.clone().unwrap_or_else(|| session.name.clone()),
                    folder: folder.unwrap_or("/").to_owned(),
                    mood,
                });
            }
        }
        lines.sort_by_key(|line| std::cmp::Reverse(line.mood));
        Pulse { mood: lines.first().map(|line| line.mood).unwrap_or_default(), lines }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn session(id: &str, working: bool, waiting: bool) -> Session {
        serde_json::from_value(json!({
            "id": id, "name": id, "kind": "claude", "state": "running", "cwd": "/home/camille/atelier",
            "working": working, "waiting": waiting, "cols": 80, "rows": 24, "viewers": 0,
            "created_at_ms": 0,
        }))
        .unwrap()
    }

    fn moods(watcher: &Watcher) -> Vec<(String, Mood)> {
        watcher.pulse().lines.into_iter().map(|line| (line.session, line.mood)).collect()
    }

    #[test]
    fn a_question_comes_first_and_the_end_stays_until_seen() {
        let mut watcher = Watcher::default();
        assert!(
            !watcher
                .read("a", vec![session("un", true, false), session("deux", false, false)])
                .ended
        );
        assert_eq!(watcher.pulse().mood, Mood::Working);
        assert_eq!(watcher.pulse().lines[0].folder, "atelier");

        assert!(
            !watcher.read("a", vec![session("un", true, false), session("deux", true, true)]).ended
        );
        assert_eq!(moods(&watcher), [("deux".into(), Mood::Asking), ("un".into(), Mood::Working)]);

        assert!(
            watcher
                .read("a", vec![session("un", false, false), session("deux", true, false)])
                .ended
        );
        assert_eq!(moods(&watcher), [("deux".into(), Mood::Working), ("un".into(), Mood::Done)]);
        // Relire la même liste n'annonce pas la fin une seconde fois.
        assert!(
            !watcher
                .read("a", vec![session("un", false, false), session("deux", true, false)])
                .ended
        );
        assert!(
            watcher
                .read("a", vec![session("un", false, false), session("deux", false, false)])
                .ended
        );
        assert_eq!(watcher.pulse().mood, Mood::Done);
        watcher.seen();
        assert_eq!(watcher.pulse(), Pulse::default());
    }

    #[test]
    fn a_lost_or_closed_session_never_counts_as_finished() {
        let mut watcher = Watcher::default();
        watcher.read("a", vec![session("un", true, false)]);
        watcher.lose("a");
        assert_eq!(watcher.pulse(), Pulse::default());
        // Le travail a continué pendant la coupure, ou s'est terminé : on le dit au retour.
        assert!(watcher.read("a", vec![session("un", false, false)]).ended);
        assert!(!watcher.read("a", vec![]).ended);
        assert_eq!(watcher.pulse(), Pulse::default());

        let mut interrupted = session("deux", true, false);
        watcher.read("b", vec![interrupted.clone()]);
        interrupted.state = SessionState::Interrupted;
        assert!(!watcher.read("b", vec![interrupted]).ended);
        assert_eq!(watcher.pulse(), Pulse::default());
    }

    /// La carte d'un changement de sujet attend l'utilisateur, une fois l'outil au repos.
    #[test]
    fn a_topic_card_waits_for_the_user_once_the_tool_rests() {
        let carded = |working| {
            let mut one = session("un", working, false);
            one.topic = true;
            vec![one]
        };
        let mut watcher = Watcher::default();
        heard(&mut watcher, vec![session("un", true, false)]);
        assert_eq!(heard(&mut watcher, carded(true)), None);
        assert_eq!(watcher.pulse().mood, Mood::Working);
        let news = watcher.read("a", carded(false));
        assert_eq!((news.moment, news.ended), (Some(Moment::Asks), false));
        assert_eq!(watcher.pulse().mood, Mood::Asking);
    }

    #[test]
    fn a_sub_agent_at_work_is_work() {
        let mut one = session("un", false, false);
        one.agents =
            vec![serde_json::from_value(json!({ "id": "x", "state": "running" })).unwrap()];
        let mut watcher = Watcher::default();
        watcher.read("a", vec![one]);
        assert_eq!(watcher.pulse().mood, Mood::Working);
    }

    fn heard(watcher: &mut Watcher, sessions: Vec<Session>) -> Option<Moment> {
        watcher.read("a", sessions).moment
    }

    #[test]
    fn only_a_change_is_heard() {
        let mut watcher = Watcher::default();
        // Premier chargement : une question attend, un travail tourne, rien ne sonne.
        let first = vec![session("un", false, true), session("deux", true, false)];
        assert_eq!(heard(&mut watcher, first.clone()), None);
        assert_eq!(heard(&mut watcher, first), None);
        // Une session neuve n'annonce rien, même si elle pose déjà une question.
        let more =
            |two: Session| vec![session("un", false, true), two, session("neuve", false, true)];
        assert_eq!(heard(&mut watcher, more(session("deux", true, false))), None);
        assert_eq!(heard(&mut watcher, more(session("deux", false, false))), Some(Moment::Done));
        assert_eq!(heard(&mut watcher, more(session("deux", false, false))), None);
        // Se mettre au travail ne sonne pas : c'est l'envoi qui s'entend, une fois.
        assert_eq!(heard(&mut watcher, more(session("deux", true, false))), None);
    }

    #[test]
    fn a_question_covers_everything_that_changes_with_it() {
        let mut watcher = Watcher::default();
        let names = ["un", "deux", "trois"];
        heard(&mut watcher, names.map(|id| session(id, true, false)).to_vec());
        let mut limited = session("trois", false, false);
        limited.limited = true;
        let all = vec![session("un", false, false), session("deux", false, true), limited.clone()];
        assert_eq!(heard(&mut watcher, all), Some(Moment::Asks));
        // Déjà dite, la limite ne se répète pas tant que rien ne repart.
        let after =
            vec![session("un", false, false), session("deux", true, false), limited.clone()];
        assert_eq!(heard(&mut watcher, after), None);

        let mut watcher = Watcher::default();
        heard(&mut watcher, vec![session("un", true, false), session("trois", true, false)]);
        let both = vec![session("un", false, false), limited];
        assert_eq!(heard(&mut watcher, both), Some(Moment::Error));
    }

    #[test]
    fn two_questions_in_a_row_are_two_questions() {
        let asking = |since| {
            let mut one = session("un", true, true);
            one.waiting_since_ms = Some(since);
            vec![one]
        };
        let mut watcher = Watcher::default();
        heard(&mut watcher, asking(1));
        assert_eq!(heard(&mut watcher, asking(1)), None);
        assert_eq!(heard(&mut watcher, asking(2)), Some(Moment::Asks));
    }

    #[test]
    fn a_sub_agent_is_never_heard() {
        let led = |working, waiting| {
            let mut one = session("un", working, waiting);
            one.lead = Some("chef".into());
            vec![one]
        };
        let mut watcher = Watcher::default();
        heard(&mut watcher, led(true, false));
        assert_eq!(heard(&mut watcher, led(false, true)), None);
        assert_eq!(heard(&mut watcher, led(false, false)), None);

        // Celui qu'un outil lance lui-même ne compte que par sa session, qui travaille encore.
        let mut one = session("deux", true, false);
        let agent = |state| serde_json::from_value(json!({ "id": "x", "state": state })).unwrap();
        one.agents = vec![agent("running")];
        heard(&mut watcher, vec![one.clone()]);
        one.agents = vec![agent("done")];
        assert_eq!(heard(&mut watcher, vec![one]), None);
    }

    #[test]
    fn a_tool_lost_at_work_is_an_error_and_a_closed_one_is_not() {
        let mut gone = session("un", false, false);
        gone.tool_left = true;
        let mut watcher = Watcher::default();
        heard(&mut watcher, vec![session("un", true, false)]);
        assert_eq!(heard(&mut watcher, vec![gone.clone()]), Some(Moment::Error));
        let mut watcher = Watcher::default();
        heard(&mut watcher, vec![session("un", false, false)]);
        assert_eq!(heard(&mut watcher, vec![gone]), None);
    }
}
