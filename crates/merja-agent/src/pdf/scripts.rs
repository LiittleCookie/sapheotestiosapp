//! Exposants et indices qu'un tableau a perdus à l'extraction : `3.3 · 10` au lieu de `3.3 · 10¹⁸`. Ils
//! sont remis dans leur case d'après leur place sur la page, tous ou aucun.

/// Un morceau de texte posé sur la page, en points, `y` vers le haut.
#[derive(Debug, Default, Clone)]
pub struct Piece {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub size: f32,
}

type Script = (&'static str, String);

/// Un bout de ligne qui tient dans une case, avec ce qui suit son dernier signe.
#[derive(Debug, Default)]
struct Segment {
    text: String,
    end: f32,
    script: Option<Script>,
}

/// `<sup>20</sup> <sup>19</sup>` et rien d'autre.
pub fn alone(line: &str) -> Option<Vec<Script>> {
    let mut rest = line.trim();
    let mut found = Vec::new();
    while !rest.is_empty() {
        let (tag, (inside, after)) = ["sup", "sub"].into_iter().find_map(|tag| {
            let inside = rest.strip_prefix(&format!("<{tag}>"))?;
            Some((tag, inside.split_once(&format!("</{tag}>"))?))
        })?;
        found.push((tag, bare(inside)));
        rest = after.trim_start();
    }
    (!found.is_empty()).then_some(found)
}

fn bare(text: &str) -> String {
    text.split_whitespace().collect()
}

/// Le signe qui suit immédiatement `base`, plus petit, au-dessus ou au-dessous de sa ligne.
fn follows(base: &Piece, piece: &Piece) -> Option<&'static str> {
    let near = (piece.x - base.x - base.width).abs() < base.size * 0.15;
    let raised = (piece.y - base.y) / base.size;
    if !near || piece.size > base.size * 0.85 {
        return None;
    }
    match raised {
        up if (0.1..0.8).contains(&up) => Some("sup"),
        down if (-0.5..-0.05).contains(&down) => Some("sub"),
        _ => None,
    }
}

/// Les lignes de la page qui portent un exposant ou un indice, découpées comme les cases d'un tableau.
fn rows(pieces: &[Piece]) -> Vec<Vec<Segment>> {
    let mut scripts: Vec<Option<&'static str>> = Vec::new();
    for piece in pieces {
        scripts.push(pieces.iter().find_map(|base| follows(base, piece)));
    }
    let mut lines: Vec<(f32, Vec<&Piece>)> = Vec::new();
    for (piece, _) in pieces.iter().zip(&scripts).filter(|(_, script)| script.is_none()) {
        match lines.iter_mut().find(|(y, _)| (y - piece.y).abs() < 1.0) {
            Some((_, line)) => line.push(piece),
            None => lines.push((piece.y, vec![piece])),
        }
    }
    let mut rows = Vec::new();
    for (_, mut line) in lines {
        line.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mut row: Vec<Segment> = Vec::new();
        for base in line {
            let far = |last: &Segment| base.x - last.end > base.size * 0.6;
            if row.last().is_none_or(|last| last.script.is_some() || far(last)) {
                row.push(Segment::default());
            }
            let Some(last) = row.last_mut() else { continue };
            last.text.push_str(&bare(&base.text));
            last.end = base.x + base.width;
            last.script = pieces
                .iter()
                .find_map(|piece| follows(base, piece).map(|tag| (tag, bare(&piece.text))));
        }
        if row.iter().any(|segment| segment.script.is_some()) {
            rows.push(row);
        }
    }
    rows
}

/// Le tableau, avec ces exposants dans leur case. `None` : l'un d'eux n'a pas trouvé la sienne, ou
/// plusieurs cases la lui disputent.
pub fn restore(table: &[&str], lost: &[Script], pieces: &[Piece]) -> Option<Vec<String>> {
    let mut cells: Vec<Vec<String>> =
        table.iter().map(|line| line.split('|').map(str::to_owned).collect()).collect();
    let mut placed = Vec::new();
    let mut used = vec![false; cells.len()];
    for row in rows(pieces) {
        let fits = |line: &Vec<String>| {
            row.iter().all(|segment| {
                let same = |cell: &&String| bare(cell) == segment.text;
                let there = line.iter().filter(same).count();
                // Deux cases de même texte : on ne sait plus laquelle porte l'exposant.
                there == 1 || there > 1 && segment.script.is_none()
            })
        };
        let mut found = (0..cells.len()).filter(|at| !used[*at] && fits(&cells[*at]));
        let Some(at) = found.next() else { continue };
        used[at] = true;
        for segment in &row {
            let Some((tag, text)) = &segment.script else { continue };
            let cell = cells[at].iter_mut().find(|cell| bare(cell) == segment.text)?;
            *cell = format!("{}<{tag}>{text}</{tag}>", cell.trim_end());
            placed.push((*tag, text.clone()));
        }
    }
    // L'extraction en oublie parfois un pour de bon : la page le donne quand même.
    let all = lost.iter().all(|script| {
        let count = |all: &[Script]| all.iter().filter(|one| *one == script).count();
        count(&placed) >= count(lost)
    });
    all.then(|| cells.iter().map(|line| line.join("|")).collect())
}
