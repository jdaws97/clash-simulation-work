//! Dense video observations keyed by portrait identity, with conservative event admission.
//!
//! Reviewed portrait references are inputs, never action times. Missing cards and grey
//! portraits are not zero counts. Grey heroes remain ambiguous ability/death transitions.

use crate::action_icons::option;
use crate::actions_cards::CardTracker;
use crate::icons::{self, Library};
use crate::identity::{self, Levels};
use crate::image::{Image, Rect};
use crate::json::Value;
use crate::ocr::Reader;
use crate::video;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::time::Instant;

pub(crate) fn object(entries: &[(&str, Value)]) -> Value {
    identity::object(entries)
}

fn read(path: &Path) -> io::Result<Value> {
    Value::parse(&fs::read_to_string(path)?)
}

fn optional_number(value: Option<u32>) -> Value {
    value.map(|n| (n as f64).into()).unwrap_or(Value::Null)
}

fn rectangle(value: &Value) -> io::Result<Rect> {
    let numbers = value
        .array()
        .iter()
        .map(|v| {
            v.number()
                .filter(|n| *n >= 0.0 && n.fract() == 0.0)
                .map(|n| n as usize)
                .ok_or_else(|| io::Error::other("invalid rectangle coordinate"))
        })
        .collect::<io::Result<Vec<_>>>()?;
    if numbers.len() != 4 || numbers[2] == 0 || numbers[3] == 0 {
        return Err(io::Error::other("rectangle requires x,y,width,height"));
    }
    Ok(Rect::new(numbers[0], numbers[1], numbers[2], numbers[3]))
}

struct Reference {
    name: String,
    kind: String,
    feature: Vec<u8>,
}

struct Portraits {
    references: Vec<Reference>,
    slots: Library,
    army: Library,
    original: Library,
}

impl Portraits {
    fn load(video: &Path, templates: &Path, profile: Option<&Path>) -> io::Result<Self> {
        let mut references = Vec::new();
        if let Some(profile) = profile {
            let profile = read(profile)?;
            let metadata = video::metadata(video)?;
            if profile.get("width").number() != Some(metadata.width as f64)
                || profile.get("height").number() != Some(metadata.height as f64)
            {
                return Err(io::Error::other(
                    "portrait profile dimensions do not match video",
                ));
            }
            let mut frames = BTreeMap::new();
            for reference in profile.get("references").array() {
                let time = reference
                    .get("video_t")
                    .number()
                    .filter(|t| *t >= 0.0 && *t < metadata.duration)
                    .ok_or_else(|| io::Error::other("invalid portrait reference time"))?;
                let rect = rectangle(reference.get("rect"))?;
                if rect.x + rect.w > metadata.width || rect.y + rect.h > metadata.height {
                    return Err(io::Error::other("portrait reference outside source frame"));
                }
                if let std::collections::btree_map::Entry::Vacant(entry) =
                    frames.entry(time.to_bits())
                {
                    entry.insert(video::frame(video, time)?);
                }
                let name = reference
                    .get("card")
                    .string()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| io::Error::other("portrait reference requires card"))?;
                let kind = reference
                    .get("kind")
                    .string()
                    .filter(|s| matches!(*s, "troop" | "spell" | "siege" | "hero"))
                    .ok_or_else(|| io::Error::other("invalid reference kind"))?;
                let feature = icons::feature(&frames[&time.to_bits()].crop(rect));
                references.push(Reference {
                    name: name.to_owned(),
                    kind: kind.to_owned(),
                    feature: feature.clone(),
                });
                // Empty cards are desaturated and dimmed. These are declared
                // appearance variants of a reviewed portrait, not zero labels.
                for brightness in [0.45, 0.60, 0.80, 1.0] {
                    let grey = feature
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(|pixel| {
                            let luminance = pixel[0] as f64 * 0.299
                                + pixel[1] as f64 * 0.587
                                + pixel[2] as f64 * 0.114;
                            [((luminance * brightness).round() as u8); 3]
                        })
                        .collect();
                    references.push(Reference {
                        name: name.to_owned(),
                        kind: kind.to_owned(),
                        feature: grey,
                    });
                }
            }
        }
        Ok(Self {
            references,
            slots: Library::load_dir(&templates.join("icons/va1-slots"))?,
            army: Library::load_dir(&templates.join("icons/va1-army"))?,
            original: Library::load(templates)?,
        })
    }

    fn identify(&self, image: &Image) -> (Option<String>, String, f64) {
        let feature = icons::feature(image);
        let mut scores = BTreeMap::<(&str, &str), f64>::new();
        for reference in &self.references {
            let distance = icons::distance(&feature, &reference.feature);
            scores
                .entry((&reference.name, &reference.kind))
                .and_modify(|old| *old = old.min(distance))
                .or_insert(distance);
        }
        let mut ranked: Vec<_> = scores.into_iter().collect();
        ranked.sort_by(|a, b| a.1.total_cmp(&b.1));
        if let Some(((name, kind), distance)) = ranked.first() {
            let margin = ranked.get(1).map_or(1.0, |other| other.1 - distance);
            if *distance <= 0.13 && margin >= 0.012 {
                return (
                    Some(name.to_string()),
                    kind.to_string(),
                    1.0 - distance / 0.25,
                );
            }
        }
        // An explicit reviewed profile is a closed identity set. Do not silently
        // replace its abstentions with conflicting historical semantic labels.
        if !self.references.is_empty() {
            return (None, "unknown".to_owned(), 0.0);
        }
        let mut candidates = Vec::new();
        for library in [&self.army, &self.slots, &self.original] {
            let (name, confidence) = library.identify(image);
            if let Some(name) =
                name.filter(|name| !matches!(name.as_str(), "Unknown" | "Blank" | "Mixed shifted"))
            {
                candidates.push((name, confidence));
            }
        }
        candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
        let Some((name, confidence)) = candidates.first() else {
            return (None, "unknown".to_owned(), 0.0);
        };
        if candidates
            .iter()
            .any(|(other, score)| other != name && confidence - score < 0.03)
        {
            return (None, "unknown".to_owned(), *confidence);
        }
        let kind = if name.ends_with(" Spell") {
            "spell"
        } else if [
            "Barbarian King",
            "Archer Queen",
            "Grand Warden",
            "Royal Champion",
            "Dragon Duke",
            "Minion Prince",
        ]
        .contains(&name.as_str())
        {
            "hero"
        } else if [
            "Log Launcher",
            "Troop Launcher",
            "Siege Barracks",
            "Flame Flinger",
            "Battle Blimp",
            "Battle Drill",
            "Stone Slammer",
            "Wall Wrecker",
        ]
        .contains(&name.as_str())
        {
            "siege"
        } else {
            "troop"
        };
        (Some(name.clone()), kind.to_owned(), *confidence)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Observation {
    pub t: f64,
    pub card: Option<String>,
    pub kind: String,
    pub rect: Rect,
    pub count: Option<u32>,
    pub confidence: f64,
    pub identity_confidence: f64,
    pub state: String,
    pub raw: String,
}

impl Observation {
    fn json(&self) -> Value {
        object(&[
            (
                "card",
                self.card.as_deref().map(Value::from).unwrap_or(Value::Null),
            ),
            ("kind", self.kind.as_str().into()),
            ("rect", identity::rect_value(self.rect)),
            ("count", optional_number(self.count)),
            ("count_confidence", self.confidence.into()),
            ("identity_confidence", self.identity_confidence.into()),
            ("card_state", self.state.as_str().into()),
            ("raw", self.raw.as_str().into()),
        ])
    }
}

fn card_state(image: &Image, rect: Rect) -> String {
    let crop = image.crop(rect);
    let mut chroma = 0.0;
    let mut count = 0;
    for y in crop.h / 4..crop.h * 3 / 4 {
        for x in crop.w / 5..crop.w * 4 / 5 {
            let pixel = crop.pixel(x, y);
            chroma += (pixel.iter().max().unwrap() - pixel.iter().min().unwrap()) as f64;
            count += 1;
        }
    }
    if chroma / (count.max(1) as f64) < 13.0 {
        return "grey_ability_or_death".to_owned();
    }
    let mut green = 0;
    for y in rect.y.saturating_sub(10)..rect.y {
        for x in rect.x + rect.w / 5..rect.x + rect.w * 4 / 5 {
            let p = image.pixel(x, y);
            green += usize::from(p[1] > 130 && p[1] > p[0].saturating_add(25) && p[2] < 150);
        }
    }
    if green > rect.w / 2 {
        "active_health_strip".to_owned()
    } else {
        "coloured_no_health_strip".to_owned()
    }
}

fn observe(
    image: &Image,
    t: f64,
    levels: &Levels,
    reader: &Reader,
    portraits: &Portraits,
    tracker: &mut CardTracker,
) -> Vec<Observation> {
    tracker
        .rectangles(image, levels)
        .into_iter()
        .map(|rect| {
            let crop = image.crop(rect);
            let (card, kind, identity_confidence) = portraits.identify(&crop);
            let count_rect = Rect::new(
                rect.x + rect.w.saturating_sub(42),
                rect.y.saturating_sub(7),
                42.min(image.w - rect.x - rect.w.saturating_sub(42)),
                28,
            );
            let reading = reader.dense_count(&image.crop(count_rect));
            Observation {
                t,
                card,
                kind,
                rect,
                count: reading.value,
                confidence: reading.confidence,
                identity_confidence,
                state: card_state(image, rect),
                raw: reading.raw,
            }
        })
        .collect()
}

#[derive(Clone, Debug)]
pub(crate) struct Event {
    pub card: String,
    pub kind: String,
    pub count: u32,
    pub earliest: f64,
    pub latest: f64,
    pub before: u32,
    pub after: u32,
    pub refined: bool,
}

impl Event {
    pub(crate) fn json(&self, origin: f64) -> Value {
        object(&[
            ("card", self.card.as_str().into()),
            ("kind", self.kind.as_str().into()),
            ("count", (self.count as f64).into()),
            ("video_t", self.latest.into()),
            ("t", (self.latest - origin).into()),
            (
                "video_interval",
                Value::Array(vec![self.earliest.into(), self.latest.into()]),
            ),
            ("count_before", (self.before as f64).into()),
            ("count_after", (self.after as f64).into()),
            ("refined_60fps", self.refined.into()),
            ("screen", Value::Null),
            ("tile", Value::Null),
        ])
    }
}

/// Identity-keyed count plateaus. A brief rebound invalidates a lower OCR run.
/// Offscreen observations do not decrement inventory; long gaps remain censored.
pub(crate) fn reduce(observations: &[Observation], refined: bool) -> (Vec<Event>, usize) {
    let mut by_card = BTreeMap::<&str, Vec<&Observation>>::new();
    for observation in observations {
        if let Some(card) = observation.card.as_deref().filter(|_| {
            observation.count.is_some() && matches!(observation.kind.as_str(), "troop" | "spell")
        }) {
            by_card.entry(card).or_default().push(observation);
        }
    }
    let mut events = Vec::new();
    let mut conflicts = 0;
    for (card, mut samples) in by_card {
        samples.sort_by(|a, b| a.t.total_cmp(&b.t));
        let mut unique: Vec<&Observation> = Vec::new();
        for sample in samples {
            if let Some(previous) = unique.last().filter(|old| old.t == sample.t) {
                // Two simultaneous same-name cards cannot share one count track.
                if previous.count != sample.count {
                    conflicts += 1;
                    unique.pop();
                }
                continue;
            }
            unique.push(sample);
        }
        let mut runs: Vec<(&Observation, &Observation, usize)> = Vec::new();
        for sample in unique {
            if let Some((_, last, sightings)) = runs.last_mut() {
                if last.count == sample.count && sample.t - last.t <= 0.31 {
                    *last = sample;
                    *sightings += 1;
                    continue;
                }
            }
            runs.push((sample, sample, 1));
        }
        let stable: Vec<_> = runs.into_iter().filter(|(_, _, n)| *n >= 2).collect();
        let mut previous: Option<&Observation> = None;
        let mut remaining = None;
        for (index, (first, last, _)) in stable.iter().enumerate() {
            let value = first.count.unwrap();
            let old = *remaining.get_or_insert(value);
            if value > old {
                conflicts += 1;
                continue;
            }
            let rebound = stable
                .iter()
                .skip(index + 1)
                .take_while(|(next, _, _)| next.t - last.t <= 0.35)
                .any(|(next, _, _)| next.count.unwrap() > value);
            if value < old && rebound {
                conflicts += 1;
                continue;
            }
            if value < old {
                if let Some(prior) = previous {
                    events.push(Event {
                        card: card.to_owned(),
                        kind: first.kind.clone(),
                        count: old - value,
                        earliest: prior.t,
                        latest: first.t,
                        before: old,
                        after: value,
                        refined,
                    });
                }
                remaining = Some(value);
            }
            previous = Some(last);
        }
    }
    events.sort_by(|a, b| a.latest.total_cmp(&b.latest).then(a.card.cmp(&b.card)));
    (events, conflicts)
}

fn hero_transitions(observations: &[Observation], origin: f64) -> Vec<Value> {
    let mut result = Vec::new();
    let mut prior = BTreeMap::<&str, (&str, usize, f64)>::new();
    for observation in observations.iter().filter(|s| s.kind == "hero") {
        let Some(card) = observation.card.as_deref() else {
            continue;
        };
        let entry = prior.entry(card).or_insert(("unknown", 0, observation.t));
        if entry.0 == observation.state {
            entry.1 += 1;
        } else {
            *entry = (&observation.state, 1, observation.t);
        }
        if entry.1 == 3 {
            result.push(object(&[
                ("card", card.into()),
                ("video_t", entry.2.into()),
                ("t", (entry.2 - origin).into()),
                ("state", entry.0.into()),
                ("kind", "unverified_hero_transition".into()),
                ("accepted_as_action", false.into()),
            ]));
        }
    }
    result
}

struct Segment {
    attack: usize,
    start: f64,
    end: f64,
}

fn segments(root: &Path, selected: Option<usize>) -> io::Result<Vec<Segment>> {
    let mut result = Vec::new();
    for path in icons::attack_paths(root)? {
        let value = read(&path)?;
        let attack = value.get("attack").number().unwrap_or(0.0) as usize;
        if selected.is_some_and(|selected| selected != attack) {
            continue;
        }
        let start = value
            .get("video_t_start")
            .number()
            .ok_or_else(|| io::Error::other("attack missing video_t_start"))?;
        let end = value
            .get("video_t_end")
            .number()
            .ok_or_else(|| io::Error::other("attack missing video_t_end"))?;
        result.push(Segment {
            attack,
            start: (start - 10.0).max(0.0),
            end,
        });
    }
    if result.is_empty() {
        return Err(io::Error::other(
            "no selected attack intervals; supply --in DIR",
        ));
    }
    Ok(result)
}

fn scan(
    video: &Path,
    segment: &Segment,
    fps: u32,
    levels: &Levels,
    reader: &Reader,
    portraits: &Portraits,
    output: &mut dyn Write,
) -> io::Result<(Vec<Observation>, Vec<Value>, Vec<f64>)> {
    let mut stream =
        video::Stream::range(video, &format!("fps={fps}"), segment.start, segment.end)?;
    let mut observations = Vec::new();
    let mut hud = Vec::new();
    let mut anchors = Vec::new();
    let mut previous_clock: Option<(u32, f64)> = None;
    let mut index = 0;
    let mut tracker = CardTracker::default();
    while let Some(image) = stream.next()? {
        // fps places output PTS at the beginning of a sampling cell. Its input
        // choice has an additional half-cell uncertainty, retained in metadata.
        let t = segment.start + index as f64 / fps as f64;
        let cards = observe(&image, t, levels, reader, portraits, &mut tracker);
        let scale = image.w as f64 / 1280.0;
        let crop = |x: f64, y: f64, w: f64, h: f64| {
            image.crop(Rect::new(
                (x * scale) as usize,
                (y * scale) as usize,
                (w * scale) as usize,
                (h * scale) as usize,
            ))
        };
        let clock = reader.clock(&crop(578.0, 31.0, 128.0, 25.0));
        let damage = reader.percent(&crop(1140.0, 423.0, 81.0, 22.0), false);
        let stars = crate::extract::star_reading(&crop(1061.0, 420.0, 80.0, 30.0));
        if let Some(clock) = clock.value {
            if (120..180).contains(&clock)
                && previous_clock
                    .is_some_and(|(previous, last)| previous == clock + 1 && t - last <= 0.21)
            {
                anchors.push(t + clock as f64 - 180.0);
            }
            previous_clock = Some((clock, t));
        }
        if index % (fps as usize * 2) == 0 {
            hud.push(object(&[
                ("video_t", t.into()),
                ("clock", optional_number(clock.value)),
                ("pct", optional_number(damage.value)),
                ("stars", optional_number(stars.0)),
                ("pct_confidence", damage.confidence.into()),
            ]));
        }
        writeln!(
            output,
            "{}",
            object(&[
                ("attack", (segment.attack as f64).into()),
                ("video_t", t.into()),
                (
                    "cards",
                    Value::Array(cards.iter().map(Observation::json).collect())
                ),
                ("clock", optional_number(clock.value)),
                ("pct", optional_number(damage.value)),
            ])
            .encode()
            .replace('\n', "")
        )?;
        observations.extend(cards);
        index += 1;
    }
    Ok((observations, hud, anchors))
}

pub fn command(args: &[String], templates: &Path) -> io::Result<()> {
    let video = Path::new(args.first().ok_or_else(|| {
        io::Error::other("actions VIDEO --out DIR [--in MINED_DIR] [--profile JSON] [--attack N]")
    })?);
    let out = Path::new(option(args, "--out")?);
    let optional = |name: &str| {
        args.windows(2)
            .find(|pair| pair[0] == name)
            .map(|pair| pair[1].as_str())
    };
    for (index, argument) in args.iter().enumerate().skip(1) {
        if index % 2 == 1
            && !matches!(
                argument.as_str(),
                "--out" | "--in" | "--profile" | "--attack"
            )
        {
            return Err(io::Error::other(format!(
                "unknown actions option {argument}"
            )));
        }
    }
    if args.len().is_multiple_of(2) {
        return Err(io::Error::other("actions options require values"));
    }
    if !out.starts_with("local") && !out.is_absolute() {
        return Err(io::Error::other(
            "actions evidence requires a local/ or absolute output directory",
        ));
    }
    let id = video
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| io::Error::other("invalid video filename"))?;
    let default_input = format!("local/web-videos/{id}");
    let input = Path::new(optional("--in").unwrap_or(&default_input));
    if input == out {
        return Err(io::Error::other(
            "actions output must differ from saved VA1 inputs",
        ));
    }
    let selected = optional("--attack")
        .map(|s| s.parse::<usize>().map_err(io::Error::other))
        .transpose()?;
    let metadata = video::metadata(video)?;
    if metadata.width != 1280 || metadata.height != 576 {
        return Err(io::Error::other(
            "actions HUD geometry currently supports 1280x576 phone recordings only",
        ));
    }
    let started = Instant::now();
    let profile = optional("--profile").map(Path::new);
    let portraits = Portraits::load(video, templates, profile)?;
    let mut reader = Reader::load(templates)?;
    if let Some(profile) = profile {
        for reference in read(profile)?.get("count_references").array() {
            let t = reference
                .get("video_t")
                .number()
                .filter(|t| *t >= 0.0 && *t < metadata.duration)
                .ok_or_else(|| io::Error::other("invalid count reference time"))?;
            let rect = rectangle(reference.get("rect"))?;
            if rect.x + rect.w > metadata.width || rect.y + rect.h > metadata.height {
                return Err(io::Error::other("count reference outside image"));
            }
            let value = reference
                .get("value")
                .number()
                .filter(|n| n.fract() == 0.0 && *n >= 0.0 && *n <= 99.0)
                .ok_or_else(|| io::Error::other("invalid reviewed count value"))?
                as u32;
            let added = reader.count_reference(&video::frame(video, t)?.crop(rect), value);
            if added == 0 {
                return Err(io::Error::other(format!(
                    "count reference at {t} has no complete word"
                )));
            }
            eprintln!("reviewed count {value} at {t}: {added} glyph variants");
        }
    }
    let levels = Levels::load(templates)?;
    fs::create_dir_all(out)?;
    let mut reports = Vec::new();
    for segment in segments(input, selected)? {
        let attack_started = Instant::now();
        let mut raw = BufWriter::new(fs::File::create(
            out.join(format!("attack-{:02}-samples.jsonl", segment.attack)),
        )?);
        let (samples, hud, mut anchors) =
            scan(video, &segment, 10, &levels, &reader, &portraits, &mut raw)?;
        raw.flush()?;
        anchors.sort_by(f64::total_cmp);
        let origin = anchors.get(anchors.len() / 2).copied();
        let (mut events, conflicts) = reduce(&samples, false);
        let mut refined = 0;
        let mut dense = BufWriter::new(fs::File::create(
            out.join(format!("attack-{:02}-refinement.jsonl", segment.attack)),
        )?);
        let mut replacement = Vec::new();
        for event in events.drain(..) {
            if event.latest - event.earliest <= 1.5 {
                let burst = Segment {
                    attack: segment.attack,
                    start: (event.earliest - 0.25).max(segment.start),
                    end: (event.latest + 0.35).min(segment.end),
                };
                let (observations, _, _) =
                    scan(video, &burst, 60, &levels, &reader, &portraits, &mut dense)?;
                let (fine, _) = reduce(&observations, true);
                let fine: Vec<_> = fine
                    .into_iter()
                    .filter(|fine| {
                        fine.card == event.card
                            && fine.before <= event.before
                            && fine.after >= event.after
                    })
                    .collect();
                if fine.iter().map(|event| event.count).sum::<u32>() == event.count {
                    refined += fine.len();
                    replacement.extend(fine);
                    continue;
                }
            }
            replacement.push(event);
        }
        dense.flush()?;
        replacement.sort_by(|a, b| a.latest.total_cmp(&b.latest).then(a.card.cmp(&b.card)));
        let origin_number = origin.unwrap_or(segment.start);
        let report = object(&[
            ("attack", (segment.attack as f64).into()),
            ("video_t_start", segment.start.into()),
            ("video_t_end", segment.end.into()),
            (
                "origin_video_t",
                origin.map(Value::from).unwrap_or(Value::Null),
            ),
            (
                "time_status",
                "median of unit-speed countdown transition intercepts; not validated across edits or speed changes"
                    .into(),
            ),
            (
                "actions",
                Value::Array(
                    replacement
                        .iter()
                        .map(|event| event.json(origin_number))
                        .collect(),
                ),
            ),
            (
                "hero_transitions",
                Value::Array(hero_transitions(&samples, origin_number)),
            ),
            ("hud_every_2s", Value::Array(hud)),
            ("count_conflicts", (conflicts as f64).into()),
            ("refined_events", (refined as f64).into()),
            ("inventory_is_complete", false.into()),
            ("hero_actions_available", false.into()),
            ("positions_available", false.into()),
            (
                "wall_seconds",
                attack_started.elapsed().as_secs_f64().into(),
            ),
        ]);
        fs::write(
            out.join(format!("attack-{:02}.json", segment.attack)),
            report.encode() + "\n",
        )?;
        eprintln!(
            "attack {}: {} count groups, {} refined, {:.1}s",
            segment.attack,
            replacement.len(),
            refined,
            attack_started.elapsed().as_secs_f64()
        );
        reports.push(report);
    }
    let report = object(&[
        ("schema_version", 1.0.into()),
        ("video", video.display().to_string().as_str().into()),
        ("video_bytes", (fs::metadata(video)?.len() as f64).into()),
        ("fps", 10.0.into()),
        ("refinement_fps", 60.0.into()),
        ("sampling_cell_uncertainty_seconds", 0.05.into()),
        (
            "profile",
            profile
                .map(|p| Value::from(p.display().to_string().as_str()))
                .unwrap_or(Value::Null),
        ),
        (
            "status",
            "partial_observations_requires_manual_review".into(),
        ),
        ("wall_seconds", started.elapsed().as_secs_f64().into()),
        ("attacks", Value::Array(reports)),
    ]);
    fs::write(out.join("actions.json"), report.encode() + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(t: f64, card: &str, x: usize, count: Option<u32>) -> Observation {
        Observation {
            t,
            card: Some(card.to_owned()),
            kind: "troop".to_owned(),
            rect: Rect::new(x, 475, 72, 90),
            count,
            confidence: 0.9,
            identity_confidence: 0.9,
            state: "coloured_no_health_strip".to_owned(),
            raw: String::new(),
        }
    }

    #[test]
    fn synthetic_identity_tracks_follow_scroll_and_keep_nulls() {
        let samples = vec![
            sample(0.0, "Archer", 50, Some(3)),
            sample(0.1, "Archer", 50, Some(3)),
            sample(0.2, "Archer", 200, None),
            sample(0.3, "Archer", 200, Some(1)),
            sample(0.4, "Archer", 200, Some(1)),
            sample(0.5, "Archer", 200, None),
        ];
        let (events, _) = reduce(&samples, false);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].count, 2);
        assert_eq!(events[0].earliest, 0.1);
        assert_eq!(events[0].latest, 0.3);
    }

    #[test]
    fn synthetic_rebound_and_same_name_conflict_do_not_refill() {
        let samples = vec![
            sample(0.0, "Archer", 0, Some(6)),
            sample(0.1, "Archer", 0, Some(6)),
            sample(0.2, "Archer", 0, Some(1)),
            sample(0.3, "Archer", 0, Some(1)),
            sample(0.4, "Archer", 0, Some(6)),
            sample(0.5, "Archer", 0, Some(6)),
        ];
        assert!(reduce(&samples, false).0.is_empty());
        let duplicate = vec![
            sample(0.0, "Archer", 0, Some(3)),
            sample(0.0, "Archer", 100, Some(1)),
        ];
        assert!(reduce(&duplicate, false).0.is_empty());
        assert_eq!(reduce(&duplicate, false).1, 1);
    }
}
