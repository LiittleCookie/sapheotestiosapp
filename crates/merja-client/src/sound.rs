//! Les sons de l'app : quel moment s'entend, avec quel fichier, et à quelle force. Les fichiers sortent de
//! `scripts/sounds.mjs`, les mêmes que sur l'iPhone. Jouer revient au système hôte.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Du moins pressant au plus pressant : quand plusieurs arrivent ensemble, seul le dernier s'entend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Moment {
    /// Message parti, l'agent s'y met.
    Sent,
    Done,
    Error,
    /// Une question ou une autorisation attend.
    Asks,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    #[default]
    Felt,
    Glass,
    Bell,
    Synth,
    Clockwork,
    Hush,
}

/// Choix d'un moment qui ne suit pas le style général.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pick {
    None,
    #[serde(untagged)]
    Style(Style),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sounds {
    pub on: bool,
    /// De 0 à 100.
    pub volume: u8,
    pub style: Style,
    /// Absent : le style général.
    pub moments: BTreeMap<Moment, Pick>,
}

impl Default for Sounds {
    fn default() -> Self {
        Self { on: true, volume: 60, style: Style::Felt, moments: BTreeMap::new() }
    }
}

/// Un son prêt à jouer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cue {
    pub name: &'static str,
    /// Contenu du fichier WAV.
    pub data: &'static [u8],
    /// De 0 à 1.
    pub gain: f32,
}

fn file(style: Style, moment: Moment) -> (&'static str, &'static [u8]) {
    macro_rules! wav {
        ($style:literal, $moment:literal) => {
            (
                concat!($style, "-", $moment),
                include_bytes!(concat!("../../../sounds/", $style, "-", $moment, ".wav"))
                    .as_slice(),
            )
        };
    }
    macro_rules! of {
        ($style:literal) => {
            match moment {
                Moment::Sent => wav!($style, "sent"),
                Moment::Asks => wav!($style, "asks"),
                Moment::Done => wav!($style, "done"),
                Moment::Error => wav!($style, "error"),
            }
        };
    }
    match style {
        Style::Felt => of!("felt"),
        Style::Glass => of!("glass"),
        Style::Bell => of!("bell"),
        Style::Synth => of!("synth"),
        Style::Clockwork => of!("clockwork"),
        Style::Hush => of!("hush"),
    }
}

impl Sounds {
    /// L'oreille n'entend pas une moitié à mi-course : la courbe suit ce qu'elle perçoit.
    fn gain(&self) -> f32 {
        (f32::from(self.volume.min(100)) / 100.0).powf(1.5)
    }

    /// Ce moment, tel que réglé. Rien s'il doit rester muet.
    #[must_use]
    pub fn cue(&self, moment: Moment) -> Option<Cue> {
        let style = match self.moments.get(&moment) {
            Some(Pick::None) => return None,
            Some(Pick::Style(style)) => *style,
            None => self.style,
        };
        (self.on && self.volume > 0).then(|| self.sample(style, moment))
    }

    /// Écoute depuis les réglages : même sons coupés.
    #[must_use]
    pub fn sample(&self, style: Style, moment: Moment) -> Cue {
        let (name, data) = file(style, moment);
        Cue { name, data, gain: self.gain() }
    }
}

/// Après un son, seul un moment plus pressant se fait entendre avant ce délai.
const GAP: Duration = Duration::from_millis(1200);

#[derive(Debug, Default)]
pub struct Gate {
    last: Option<(Moment, Instant)>,
}

impl Gate {
    pub fn lets(&mut self, moment: Moment, now: Instant) -> bool {
        if self.last.is_some_and(|(last, at)| now.duration_since(at) < GAP && moment <= last) {
            return false;
        }
        self.last = Some((moment, now));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOMENTS: [Moment; 4] = [Moment::Sent, Moment::Asks, Moment::Done, Moment::Error];
    const STYLES: [Style; 6] =
        [Style::Felt, Style::Glass, Style::Bell, Style::Synth, Style::Clockwork, Style::Hush];

    #[test]
    fn each_moment_follows_the_style_unless_told_otherwise() {
        let mut sounds = Sounds { style: Style::Glass, ..Sounds::default() };
        sounds.moments.insert(Moment::Done, Pick::Style(Style::Bell));
        sounds.moments.insert(Moment::Sent, Pick::None);
        let name = |moment| sounds.cue(moment).map(|cue| cue.name);
        assert_eq!(
            MOMENTS.map(name),
            [None, Some("glass-asks"), Some("bell-done"), Some("glass-error")]
        );

        let muted = Sounds { on: false, ..sounds.clone() };
        assert_eq!(MOMENTS.map(|moment| muted.cue(moment)), [None; 4]);
        assert_eq!(muted.sample(Style::Synth, Moment::Asks).name, "synth-asks");
        let silent = Sounds { volume: 0, ..sounds };
        assert_eq!(silent.cue(Moment::Asks), None);
    }

    #[test]
    fn the_volume_never_goes_past_the_file() {
        let gain = |volume| Sounds { volume, ..Sounds::default() }.gain();
        assert!(gain(20) < gain(60) && gain(60) < gain(100));
        assert!((gain(100) - 1.0).abs() < f32::EPSILON && gain(255) <= 1.0);
    }

    /// Règles d'iOS pour une notification : du PCM linéaire, moins de trente secondes.
    #[test]
    fn every_file_is_a_short_sound_of_its_own() {
        let mut seen = std::collections::HashSet::new();
        for (style, moment) in
            STYLES.into_iter().flat_map(|style| MOMENTS.map(|moment| (style, moment)))
        {
            let (name, data) = file(style, moment);
            assert_eq!((&data[..4], &data[8..16]), (b"RIFF".as_slice(), b"WAVEfmt ".as_slice()));
            assert_eq!(data[20..22], [1, 0], "{name}");
            let rate = u32::from_le_bytes(data[28..32].try_into().unwrap()) as usize;
            let seconds = (data.len() - 44) as f64 / rate as f64;
            assert!((0.2..4.0).contains(&seconds), "{name} : {seconds} s");
            assert!(seen.insert(data), "{name} ressemble à un autre");
        }
    }

    #[test]
    fn choices_are_written_in_plain_words() {
        let mut sounds = Sounds::default();
        sounds.moments.insert(Moment::Error, Pick::None);
        sounds.moments.insert(Moment::Asks, Pick::Style(Style::Hush));
        let text = serde_json::to_value(&sounds).unwrap();
        let expected = serde_json::json!({
            "on": true, "volume": 60, "style": "felt", "moments": { "error": "none", "asks": "hush" },
        });
        assert_eq!(text, expected);
        assert_eq!(serde_json::from_value::<Sounds>(text).unwrap(), sounds);
        assert_eq!(serde_json::from_str::<Sounds>("{}").unwrap(), Sounds::default());
    }

    #[test]
    fn a_burst_is_heard_once_and_a_question_still_comes_through() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut gate = Gate::default();
        assert!(gate.lets(Moment::Done, at(0)));
        assert!(!gate.lets(Moment::Done, at(300)) && !gate.lets(Moment::Sent, at(300)));
        assert!(gate.lets(Moment::Asks, at(400)));
        assert!(!gate.lets(Moment::Error, at(900)) && !gate.lets(Moment::Asks, at(1_500)));
        assert!(gate.lets(Moment::Done, at(1_700)));
    }
}
