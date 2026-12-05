//! Native evaluate.py scoring. Ordered vectors mirror Python 3.10 dictionaries
//! and sums; plans are supplied separately so M2 can replace prepared JSON.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use crate::catalog::Catalog;
use crate::geom;
use crate::json::{self, Json};
use crate::runner::{Job, JobResult, PreparedInputs, Runner};

pub const SCOUT: usize = 2;
pub const MAX_SIDES: usize = 64;
pub const SKILL_ORDER: [i64; 5] = [1, 3, 2, 0, 4];
pub const BATTLE_TIME_LIMIT_S: f64 = 180.0;
const Z_95: f64 = 1.959_963_984_540_054;

/// Explicit attacker skill tiers replacing legacy HP/DPS stat-fudging.
/// Every tier uses exact `1.0` game stats (`stat_multiplier == 1.0`); skill
/// differences are modeled exclusively through scouting depth and execution
/// parameters (`reaction_delay_s`, `spell_aim_jitter_tiles`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SkillTier {
    Casual,
    #[default]
    Legends,
    WarPro,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExecutionProfile {
    pub tier: SkillTier,
    /// Strictly `1.0` across all v2 tiers (zero HP/DPS stat-fudging).
    pub stat_multiplier: f64,
    pub scout_sides: usize,
    pub hidden_samples: usize,
    pub reaction_delay_s: f64,
    pub spell_aim_jitter_tiles: f64,
    pub full_scout: bool,
}

impl SkillTier {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "casual" => Ok(Self::Casual),
            "legends" | "legend" => Ok(Self::Legends),
            "war-pro" | "warpro" | "war_pro" | "pro" => Ok(Self::WarPro),
            _ => Err("skill_tier must be casual, legends, or war-pro".to_owned()),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Casual => "casual",
            Self::Legends => "legends",
            Self::WarPro => "war-pro",
        }
    }

    pub const fn stat_multiplier(self) -> f64 {
        1.0
    }

    pub const fn profile(self) -> ExecutionProfile {
        match self {
            Self::Casual => ExecutionProfile {
                tier: self,
                stat_multiplier: 1.0,
                scout_sides: 4,
                hidden_samples: 1,
                reaction_delay_s: 1.4,
                spell_aim_jitter_tiles: 1.2,
                full_scout: false,
            },
            Self::Legends => ExecutionProfile {
                tier: self,
                stat_multiplier: 1.0,
                scout_sides: 8,
                hidden_samples: 3,
                reaction_delay_s: 0.6,
                spell_aim_jitter_tiles: 0.5,
                full_scout: true,
            },
            Self::WarPro => ExecutionProfile {
                tier: self,
                stat_multiplier: 1.0,
                scout_sides: 12,
                hidden_samples: 5,
                reaction_delay_s: 0.25,
                spell_aim_jitter_tiles: 0.15,
                full_scout: true,
            },
        }
    }
}

impl ExecutionProfile {
    pub fn to_json(&self) -> Json {
        object(vec![
            ("skill_tier", Json::Str(self.tier.name().to_owned())),
            ("stat_multiplier", Json::Num(self.stat_multiplier)),
            ("scout_sides", Json::Num(self.scout_sides as f64)),
            ("hidden_samples", Json::Num(self.hidden_samples as f64)),
            ("reaction_delay_s", Json::Num(self.reaction_delay_s)),
            (
                "spell_aim_jitter_tiles",
                Json::Num(self.spell_aim_jitter_tiles),
            ),
            ("full_scout", Json::Bool(self.full_scout)),
        ])
    }
}

/// Raw unscaled unit strength for v2 scoring modes (zero HP/DPS stat-fudging).
pub const fn v2_strength() -> f64 {
    1.0
}

pub(crate) fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut total = 0.0;
    for value in values {
        total += value;
    }
    total
}

pub fn number(value: &Json, key: &str, default: f64) -> f64 {
    value.get(key).map_or(default, Json::f64)
}

pub fn string(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::opt_str).map(str::to_owned)
}

pub fn object(entries: Vec<(&str, Json)>) -> Json {
    Json::Obj(
        entries
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
    )
}

fn put<T>(entries: &mut Vec<(String, T)>, key: String, value: T) {
    if let Some((_, old)) = entries.iter_mut().find(|(name, _)| name == &key) {
        *old = value;
    } else {
        entries.push((key, value));
    }
}

fn lookup(entries: &[(String, f64)], key: &str) -> f64 {
    entries
        .iter()
        .find(|(name, _)| name == key)
        .map_or(0.0, |(_, value)| *value)
}

fn increment(entries: &mut Vec<(String, f64)>, key: &str, value: f64) {
    let next = lookup(entries, key) + value;
    put(entries, key.to_owned(), next);
}

fn floor_div(value: f64, divisor: f64) -> i64 {
    // evaluate.py:101-107 uses CPython float_divmod, whose remainder-based
    // quotient also handles division rounding just below an integer.
    let remainder = value % divisor;
    let mut quotient = (value - remainder) / divisor;
    if remainder < 0.0 {
        quotient -= 1.0;
    }
    let floor = quotient.floor();
    if quotient - floor > 0.5 {
        (floor + 1.0) as i64
    } else {
        floor as i64
    }
}

// evaluate.py:95-113: floor division precedes int(), including negative input.
pub fn attacker_trophies(stars: i64, pct: f64) -> i64 {
    if stars >= 3 {
        40
    } else if stars == 2 {
        16 + floor_div(pct - 50.0, 3.0).max(0)
    } else if stars == 1 {
        (5 + floor_div((pct - 1.0).max(0.0), 9.0)).min(15)
    } else {
        floor_div(pct, 10.0).min(4)
    }
}

pub fn defender_trophies(stars: i64, pct: f64) -> i64 {
    if stars == 0 {
        40
    } else {
        40 - attacker_trophies(stars, pct)
    }
}

// evaluate.py:182-187: exp remains distinct from pow(e, x).
pub fn skill(seed: i64) -> f64 {
    const Z: [f64; 5] = [-1.28, -0.52, 0.0, 0.52, 1.28];
    crate::detmath::exp(0.15 * Z[seed.rem_euclid(5) as usize])
}

pub fn group_seed(j: i64, s: i64, k: i64, n: i64) -> i64 {
    5 * (s * n + k) + SKILL_ORDER[j.rem_euclid(5) as usize]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scenario {
    pub army: String,
    pub town_hall: i64,
    pub angle: f64,
    pub seed: i64,
    pub weight: f64,
    pub modifier: Option<String>,
    pub group: i64,
    pub tactic: Json,
    pub charge: Option<(String, i64)>,
    pub full_scout: bool,
}

impl Scenario {
    pub fn from_json(value: &Json) -> Self {
        Self {
            army: value.at("army").str().to_owned(),
            town_hall: value.at("town_hall").i64(),
            angle: value.at("angle").f64(),
            seed: number(value, "seed", 0.0) as i64,
            weight: number(value, "weight", 1.0),
            modifier: string(value, "modifier"),
            group: number(value, "group", 0.0) as i64,
            tactic: value.get("tactic").cloned().unwrap_or(Json::Null),
            charge: value.get("charge").filter(|v| !v.is_null()).map(|v| {
                let pair = v.arr();
                (pair[0].str().to_owned(), pair[1].i64())
            }),
            full_scout: value.get("full_scout").is_some_and(Json::bool),
        }
    }

    pub fn to_json(&self) -> Json {
        object(vec![
            ("army", Json::Str(self.army.clone())),
            ("town_hall", Json::Num(self.town_hall as f64)),
            ("angle", Json::Num(self.angle)),
            ("seed", Json::Num(self.seed as f64)),
            ("weight", Json::Num(self.weight)),
            (
                "modifier",
                self.modifier.clone().map_or(Json::Null, Json::Str),
            ),
            ("group", Json::Num(self.group as f64)),
            ("tactic", self.tactic.clone()),
            (
                "charge",
                self.charge.as_ref().map_or(Json::Null, |(hero, count)| {
                    Json::Arr(vec![Json::Str(hero.clone()), Json::Num(*count as f64)])
                }),
            ),
            ("full_scout", Json::Bool(self.full_scout)),
        ])
    }
}

// evaluate.py:207-223: each input row expands before moving to the next side.
pub fn assign_skill(scenarios: &[Scenario]) -> Vec<Scenario> {
    let mut out = Vec::with_capacity(scenarios.len() * 5);
    for scenario in scenarios {
        for q in 0..5 {
            let mut next = scenario.clone();
            next.seed = 5 * scenario.seed + q;
            next.group = 5 * scenario.group + q;
            next.weight = scenario.weight / 5.0;
            out.push(next);
        }
    }
    out
}

// evaluate.py:274-275: preserve multiply, multiply, divide, then offset order.
pub fn angles(n: usize, offset: f64) -> Vec<f64> {
    (0..n)
        .map(|k| offset + 2.0 * std::f64::consts::PI * k as f64 / n as f64)
        .collect()
}

#[derive(Clone, Debug)]
pub struct Strength(pub Vec<(String, f64)>);

impl Strength {
    pub fn get(&self, army: &str) -> f64 {
        self.0
            .iter()
            .find(|(key, _)| key == army)
            .map_or(1.0, |(_, value)| *value)
    }

    // evaluate.py:33-87: the environment selects only the meta file, and an
    // empty value selects the default. Missing/invalid files are independent.
    pub fn load(root: &Path) -> Self {
        let directory = root.join("data/source");
        let meta_path = std::env::var_os("BASELAB_CALIBRATION")
            .filter(|value| !value.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| directory.join("meta-calibration-r8.json"));
        Self::from_sources(
            &read(&directory.join("baselab-calibration.json")).unwrap_or(Json::Null),
            &read(&meta_path).unwrap_or(Json::Null),
            &read(&directory.join("observed-armies.json")).unwrap_or(Json::Null),
            &read(&directory.join("custom-armies.json")).unwrap_or(Json::Null),
        )
    }

    // evaluate.py:29-89: dict comprehensions commit only when fully built;
    // observed/custom loops retain entries preceding a missing key.
    pub fn from_sources(base: &Json, meta: &Json, observed: &Json, custom: &Json) -> Self {
        let mut out = Self(
            ["hydra", "throwers", "edrag", "rootrider"]
                .into_iter()
                .map(|key| (key.to_owned(), 1.0))
                .collect(),
        );
        for (source, prefix, skip_notes) in [(base, "", false), (meta, "meta:", true)] {
            if let Json::Obj(entries) = source {
                let mut updates = Vec::new();
                let mut valid = true;
                for (key, entry) in entries {
                    if let Some(Json::Num(value)) = entry.get("strength") {
                        updates.push((format!("{prefix}{key}"), *value));
                    } else if !skip_notes {
                        valid = false;
                        break;
                    }
                }
                if valid {
                    for (key, value) in updates {
                        put(&mut out.0, key, value);
                    }
                }
            }
        }
        let observed = match observed {
            Json::Arr(builds) => Some(builds.as_slice()),
            Json::Obj(_) => observed.get("builds").map(Json::arr),
            _ => None,
        };
        for build in observed.into_iter().flatten() {
            let (Some(archetype), Some(th), Some(index)) =
                (build.get("archetype"), build.get("th"), build.get("build"))
            else {
                break;
            };
            let key = format!("meta:{}-{}-{}", archetype.str(), th.i64(), index.i64());
            if out.0.iter().any(|(name, _)| name == &key) {
                continue;
            }
            let prefix = format!("meta:{}-16-", archetype.str());
            let mut family: Vec<f64> = out
                .0
                .iter()
                .filter(|(name, _)| name.starts_with(&prefix))
                .map(|(_, value)| *value)
                .collect();
            if family.is_empty() {
                let prefix = format!("meta:{}-", archetype.str());
                family = out
                    .0
                    .iter()
                    .filter(|(name, _)| name.starts_with(&prefix) && !name.starts_with(&key))
                    .map(|(_, value)| *value)
                    .collect();
            }
            let value = if family.is_empty() {
                1.0
            } else {
                sum(family.iter().copied()) / family.len() as f64
            };
            put(&mut out.0, key, value);
        }
        for build in custom.get("builds").map(Json::arr).into_iter().flatten() {
            let Some(archetype) = build.get("archetype") else {
                break;
            };
            let family = string(build, "family").unwrap_or_else(|| "None".to_owned());
            let prefix = format!("meta:{family}-16-");
            let values: Vec<f64> = out
                .0
                .iter()
                .filter(|(name, _)| name.starts_with(&prefix))
                .map(|(_, value)| *value)
                .collect();
            let value = if values.is_empty() {
                1.0
            } else {
                sum(values.iter().copied()) / values.len() as f64
            };
            put(&mut out.0, format!("custom:{}", archetype.str()), value);
        }
        out
    }

    pub fn to_json(&self) -> Json {
        Json::Obj(
            self.0
                .iter()
                .map(|(k, v)| (k.clone(), Json::Num(*v)))
                .collect(),
        )
    }
}

// meta_armies.py:282-298,315-343: explicit archetype mappings precede troops.
pub fn playbook_family(archetype: &str) -> Option<&'static str> {
    match archetype {
        "root-rider" | "user-rr" | "rc-charge-root-rider" => Some("root-rider"),
        "mass-thrower" | "thrower-smash" => Some("thrower"),
        "mass-dragons" | "clone-blimp-hydra" | "zap-totem-dragons" => Some("dragon"),
        "e-drag-spam" | "electro-dragon" => Some("electro-dragon"),
        "super-bowler-smash" => Some("super-bowler"),
        "mass-super-yeti" | "super-yeti-smash" => Some("yeti"),
        "mass-meteor-golem" | "meteor-golem-smash" => Some("meteor-golem"),
        "user-air" => Some("super-minion-air"),
        "user-fireball-warden" | "fireball-warden" => Some("fireball-warden"),
        "user-druid-ruin" => Some("druid-ruin-witch"),
        "mass-dragon-rider" => Some("dragon-rider"),
        "mass-super-dragon" => Some("super-dragon"),
        _ => None,
    }
}

pub fn family_of(build: &Json) -> Option<String> {
    if let Some(family) = playbook_family(build.at("archetype").str()) {
        return Some(family.to_owned());
    }
    let troops = build.get("troops");
    for (troop, family) in [
        ("Root Rider", "root-rider"),
        ("Thrower", "thrower"),
        ("Electro Dragon", "electro-dragon"),
        ("Super Bowler", "super-bowler"),
        ("Meteor Golem", "meteor-golem"),
        ("Super Yeti", "yeti"),
        ("Yeti", "yeti"),
        ("Ruin Witch", "druid-ruin-witch"),
        ("Super Minion", "super-minion-air"),
        ("Lava Hound", "lavaloon"),
        ("Dragon", "dragon"),
        ("Witch", "witch"),
        ("Electro Titan", "electro-titan"),
        ("P.E.K.K.A", "pekka"),
        ("Super Dragon", "super-dragon"),
        ("Dragon Rider", "dragon-rider"),
    ] {
        if troops
            .and_then(|v| v.get(troop))
            .is_some_and(|v| v.f64() >= 2.0)
        {
            return Some(family.to_owned());
        }
    }
    None
}

#[derive(Clone, Debug)]
pub struct Observations {
    pub available: bool,
    pub th_counts: [f64; 3],
    pub family_counts: [Vec<(String, f64)>; 3],
    pub unclassified: [f64; 3],
    pub decode_failures: [f64; 3],
    pub invalid_rows: usize,
}

impl Default for Observations {
    fn default() -> Self {
        Self {
            available: false,
            th_counts: [0.0; 3],
            family_counts: Default::default(),
            unclassified: [0.0; 3],
            decode_failures: [0.0; 3],
            invalid_rows: 0,
        }
    }
}

impl Observations {
    pub fn from_json(value: &Json) -> Self {
        let mut out = Self {
            available: value.at("available").bool(),
            invalid_rows: value.at("invalid_rows").usize(),
            ..Self::default()
        };
        for (i, th) in ["16", "17", "18"].into_iter().enumerate() {
            out.th_counts[i] = value.at("th_counts").at(th).f64();
            out.family_counts[i] = value
                .at("family_counts")
                .at(th)
                .obj()
                .iter()
                .map(|(key, count)| (key.clone(), count.f64()))
                .collect();
            out.unclassified[i] = value.at("unclassified").at(th).f64();
            out.decode_failures[i] = value.at("decode_failures").at(th).f64();
        }
        out
    }

    pub fn to_json(&self) -> Json {
        let counts = |values: &[f64; 3]| {
            Json::Obj(
                (0..3)
                    .map(|i| ((16 + i).to_string(), Json::Num(values[i])))
                    .collect(),
            )
        };
        let families = (0..3)
            .map(|i| {
                let entries = self.family_counts[i]
                    .iter()
                    .map(|(key, value)| (key.clone(), Json::Num(*value)))
                    .collect();
                ((16 + i).to_string(), Json::Obj(entries))
            })
            .collect();
        object(vec![
            ("available", Json::Bool(self.available)),
            ("th_counts", counts(&self.th_counts)),
            ("family_counts", Json::Obj(families)),
            ("unclassified", counts(&self.unclassified)),
            ("decode_failures", counts(&self.decode_failures)),
            ("invalid_rows", Json::Num(self.invalid_rows as f64)),
        ])
    }

    // meta_armies.py:388-455: parse only camp troops; raw identities/codes
    // never leave this function. Section matching mirrors the Python regexp.
    pub fn from_lines(lines: &str, troop_names: &[(i64, String)]) -> Self {
        let mut out = Self {
            available: true,
            ..Self::default()
        };
        for line in lines.lines().filter(|line| !line.trim().is_empty()) {
            let value = match json::parse(line).map(python_objects) {
                Ok(Json::Obj(entries)) => Json::Obj(entries),
                _ => {
                    out.invalid_rows += 1;
                    continue;
                }
            };
            if value.get("battleType") != Some(&Json::Str("ranked".to_owned()))
                || value.get("attack") != Some(&Json::Bool(false))
            {
                continue;
            }
            let th = match value.get("opponentTownHallLevel") {
                Some(Json::Num(th))
                    if th.fract() == 0.0
                        && *th >= 1.0
                        && integer_field(line, "opponentTownHallLevel") =>
                {
                    *th as i64
                }
                _ => {
                    out.invalid_rows += 1;
                    continue;
                }
            };
            let index = (th.clamp(16, 18) - 16) as usize;
            out.th_counts[index] += 1.0;
            let code = value
                .get("armyShareCode")
                .and_then(|value| match value {
                    Json::Str(text) => Some(text.as_str()),
                    _ => None,
                })
                .unwrap_or("");
            let mut section = "";
            let mut start = None;
            for (position, character) in code.char_indices() {
                if "hiuds".contains(character) {
                    if let Some(begin) = start.take() {
                        section = &code[begin..position];
                    }
                    if character == 'u' {
                        start = Some(position + 1);
                    }
                }
            }
            if let Some(begin) = start {
                section = &code[begin..];
            }
            let mut troops = Vec::new();
            let decoded = section.split('-').all(|part| {
                let Some((count, id)) = part.split_once('x') else {
                    return false;
                };
                if count.starts_with('0')
                    || count.is_empty()
                    || id.is_empty()
                    || !count.bytes().all(|c| c.is_ascii_digit())
                    || !id.bytes().all(|c| c.is_ascii_digit())
                {
                    return false;
                }
                let (Ok(count), Ok(id)) = (count.parse::<f64>(), id.parse::<i64>()) else {
                    return false;
                };
                let Some((_, name)) = troop_names.iter().find(|(key, _)| *key == id) else {
                    return false;
                };
                increment(&mut troops, name, count);
                true
            });
            if !decoded {
                out.decode_failures[index] += 1.0;
                continue;
            }
            let build = object(vec![
                ("archetype", Json::Str("observed".to_owned())),
                (
                    "troops",
                    Json::Obj(
                        troops
                            .into_iter()
                            .map(|(key, count)| (key, Json::Num(count)))
                            .collect(),
                    ),
                ),
            ]);
            if let Some(family) = family_of(&build) {
                increment(&mut out.family_counts[index], &family, 1.0);
            } else {
                out.unclassified[index] += 1.0;
            }
        }
        out
    }
}

// meta_armies.py:440: type(th) is int rejects JSON 16.0 and 1.6e1. Json::Num
// intentionally erases that distinction, so inspect the original top-level
// token after the JSON parser has validated the line.
fn integer_field(text: &str, field: &str) -> bool {
    let bytes = text.as_bytes();
    let mut index = 0;
    let mut depth = 0;
    let mut integer = false;
    while index < bytes.len() {
        match bytes[index] {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth -= 1,
            b'"' => {
                let start = index;
                index += 1;
                while index < bytes.len() && bytes[index] != b'"' {
                    if bytes[index] == b'\\' {
                        index += 1;
                    }
                    index += 1;
                }
                let end = index + 1;
                if depth == 1
                    && matches!(json::parse(&text[start..end]), Ok(Json::Str(key)) if key == field)
                {
                    let rest = text[end..].trim_start();
                    if let Some(rest) = rest.strip_prefix(':') {
                        let token = rest
                            .trim_start()
                            .split([',', '}', ' ', '\t', '\r', '\n'])
                            .next()
                            .unwrap_or("");
                        let digits = token.strip_prefix('-').unwrap_or(token);
                        integer = !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit());
                    }
                }
            }
            _ => {}
        }
        index += 1;
    }
    integer
}

/// File snapshots may also be embedded in a portable verification bundle.
#[derive(Clone, Debug)]
pub struct ScoringData {
    pub strength: Strength,
    pub meta: Json,
    pub builds: Vec<Json>,
    pub observations: Observations,
    pub playbooks: Vec<String>,
}

pub fn read(path: &Path) -> Result<Json, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    json::parse(&text)
        .map(python_objects)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn python_objects(value: Json) -> Json {
    // evaluate.py:36,51 and meta_armies.py:425 use json.loads: duplicate
    // object keys replace the value while retaining the first key's position.
    match value {
        Json::Obj(entries) => {
            let mut output = Vec::new();
            for (key, value) in entries {
                put(&mut output, key, python_objects(value));
            }
            Json::Obj(output)
        }
        Json::Arr(values) => Json::Arr(values.into_iter().map(python_objects).collect()),
        value => value,
    }
}

impl ScoringData {
    pub fn from_json(value: &Json) -> Self {
        let empty = Json::Null;
        let source = |key| value.get(key).unwrap_or(&empty);
        let meta = source("meta").clone();
        let observed = source("observed");
        let mut builds = meta.get("builds").map_or(Vec::new(), |v| v.arr().to_vec());
        if let Some(entries) = observed.get("builds") {
            builds.extend_from_slice(entries.arr());
        }
        let observations = if let Some(observations) = value.get("observations") {
            Observations::from_json(observations)
        } else if let Some(lines) = value.get("battle_lines") {
            let names = value.get("troop_names").map_or_else(Vec::new, |names| {
                names
                    .obj()
                    .iter()
                    .map(|(id, name)| {
                        (
                            id.parse::<i64>().expect("troop share ID"),
                            name.str().to_owned(),
                        )
                    })
                    .collect()
            });
            Observations::from_lines(lines.str(), &names)
        } else {
            Observations::default()
        };
        Self {
            strength: Strength::from_sources(
                source("base_calibration"),
                source("meta_calibration"),
                observed,
                source("custom"),
            ),
            meta,
            builds,
            observations,
            playbooks: value.get("playbooks").map_or_else(Vec::new, |values| {
                values
                    .arr()
                    .iter()
                    .map(|value| value.str().to_owned())
                    .collect()
            }),
        }
    }

    // evaluate.py:33-87 and meta_armies.py:61-68,301-304,405-455.
    pub fn load(root: &Path) -> Result<Self, String> {
        let directory = root.join("data/source");
        let calibration = std::env::var_os("BASELAB_CALIBRATION")
            .filter(|value| !value.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| directory.join("meta-calibration-r8.json"));
        let observed = directory.join("observed-armies.json");
        let mut sources = vec![
            (
                "base_calibration".to_owned(),
                read(&directory.join("baselab-calibration.json")).unwrap_or(Json::Null),
            ),
            (
                "meta_calibration".to_owned(),
                read(&calibration).unwrap_or(Json::Null),
            ),
            (
                "observed".to_owned(),
                if observed.exists() {
                    read(&observed)?
                } else {
                    Json::Null
                },
            ),
            (
                "custom".to_owned(),
                read(&directory.join("custom-armies.json")).unwrap_or(Json::Null),
            ),
            (
                "meta".to_owned(),
                read(&directory.join("meta-armies-2026-10-15.json"))?,
            ),
        ];
        let mut playbooks = Vec::new();
        for entry in std::fs::read_dir(directory.join("playbooks")).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "json")
                && !read(&path)?.is_null()
            {
                if let Some(name) = path.file_stem().and_then(|s| s.to_str()) {
                    playbooks.push(Json::Str(name.to_owned()));
                }
            }
        }
        sources.push(("playbooks".to_owned(), Json::Arr(playbooks)));
        let mut out = Self::from_json(&Json::Obj(sources));
        // The private battle log is optional; public checkouts have no observations.
        let Some(battles) = clash_data::private::live(root, "battles.jsonl") else {
            return Ok(out);
        };
        match std::fs::read_to_string(&battles) {
            Ok(lines) => {
                let raw = read(&directory.join("clashking-static-data.json"))?;
                let names = raw
                    .at("troops")
                    .arr()
                    .iter()
                    .map(|troop| {
                        (
                            troop.at("_id").i64() - 4_000_000,
                            troop.at("name").str().to_owned(),
                        )
                    })
                    .collect::<Vec<_>>();
                out.observations = Observations::from_lines(&lines, &names);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", battles.display())),
        }
        Ok(out)
    }

    // meta_armies.py:458-509: preserve arithmetic order and build-file order.
    pub fn library(&self, th: i64, ranked: bool) -> Vec<(&Json, f64)> {
        let rows: Vec<&Json> = self
            .builds
            .iter()
            .filter(|build| build.at("th").i64() == th)
            .collect();
        let mut coverage = Vec::new();
        for build in &rows {
            increment(
                &mut coverage,
                build.at("archetype").str(),
                build.at("share").f64(),
            );
        }
        let prior = self.meta.at("archetype_share_th18");
        let mut weights: Vec<f64> = rows
            .iter()
            .map(|build| {
                let archetype = build.at("archetype").str();
                let share = prior.get(archetype).map_or(0.02, |v| v.arr()[0].f64());
                share * build.at("share").f64() / lookup(&coverage, archetype)
            })
            .collect();
        if ranked {
            let shares = self.ranked_family_shares(th);
            let mut coverage: Vec<(Option<String>, f64)> = Vec::new();
            for (build, weight) in rows.iter().zip(&weights) {
                let family = family_of(build);
                if let Some((_, old)) = coverage.iter_mut().find(|(key, _)| key == &family) {
                    *old += weight;
                } else {
                    coverage.push((family, *weight));
                }
            }
            for (build, weight) in rows.iter().zip(&mut weights) {
                let family = family_of(build);
                let total = coverage.iter().find(|(key, _)| key == &family).unwrap().1;
                *weight = family.as_ref().map_or(0.0, |f| lookup(&shares, f)) * *weight / total;
            }
        }
        let total = sum(weights.iter().copied());
        let total = if total == 0.0 { 1.0 } else { total };
        rows.into_iter()
            .zip(weights.into_iter().map(|weight| weight / total))
            .collect()
    }

    pub fn ranked_family_shares(&self, th: i64) -> Vec<(String, f64)> {
        let mut prior = Vec::new();
        for (archetype, values) in self.meta.at("archetype_share_th18").obj() {
            increment(
                &mut prior,
                playbook_family(archetype).unwrap_or(archetype),
                values.arr()[0].f64(),
            );
        }
        let total = sum(prior.iter().map(|(_, w)| *w));
        for (_, weight) in &mut prior {
            *weight /= total;
        }
        let counts: &[(String, f64)] = if (16..=18).contains(&th) {
            &self.observations.family_counts[(th - 16) as usize]
        } else {
            &[]
        };
        let n = sum(counts.iter().map(|(_, count)| *count));
        let local = n / (n + 10.0);
        let families: BTreeSet<String> =
            prior.iter().chain(counts).map(|(k, _)| k.clone()).collect();
        let size = families.len() as f64;
        families
            .into_iter()
            .map(|family| {
                let weight = (1.0 - local) * lookup(&prior, &family)
                    + local * (lookup(counts, &family) + 1.0) / (n + size);
                (family, weight)
            })
            .collect()
    }

    // evaluate.py:142-159: playbooks already encode their own charges.
    pub fn techniques(&self, build: &Json, playbooks_on: bool) -> Vec<Option<(String, i64)>> {
        let mut out = vec![None];
        if playbooks_on && family_of(build).is_some_and(|family| self.playbooks.contains(&family)) {
            return out;
        }
        for (hero, healers) in [
            ("Royal Champion", 0),
            ("Archer Queen", 4),
            ("Dragon Duke", 0),
        ] {
            if build
                .get("heroes")
                .is_some_and(|values| values.arr().iter().any(|name| name.str() == hero))
            {
                let available = build
                    .get("troops")
                    .map_or(0, |v| number(v, "Healer", 0.0) as i64);
                out.push(Some((hero.to_owned(), healers.min(available))));
            }
        }
        out
    }
}

#[derive(Clone, Debug)]
pub struct MetaOptions {
    pub mode: String,
    pub n_angles: usize,
    pub seeds: Vec<i64>,
    pub modifier: Option<String>,
    pub th_mix: Option<Vec<(i64, f64)>>,
    pub th_mix_env: Option<String>,
    pub techniques_on: bool,
    pub angle_offset: f64,
    pub budget: Option<f64>,
    pub playbooks: bool,
    /// Defender Town Hall used for same-TH War mode matching (TH16..=18).
    /// When `None`, legacy War callers default to TH16 for backwards
    /// compatibility; prefer passing `Some(layout_th)` or calling
    /// `meta_th_mix_for_defender`.
    pub defender_th: Option<i64>,
    /// Optional v2 attacker skill tier. When `Some`, replaces legacy 5-bin
    /// `exp(0.15*Z)` HP/DPS stat-fudging with raw `1.0` game stats and
    /// profile-driven scouting depth.
    pub skill_tier: Option<SkillTier>,
    /// When `true`, scenarios use full-base visible scouting across all
    /// candidate sides instead of legacy `SCOUT=2` random pairs.
    pub full_scout: bool,
}

impl Default for MetaOptions {
    fn default() -> Self {
        Self {
            mode: "ranked".to_owned(),
            n_angles: 8,
            seeds: vec![0],
            modifier: None,
            th_mix: None,
            th_mix_env: std::env::var("BASELAB_TH_MIX").ok(),
            techniques_on: false,
            angle_offset: 0.0,
            budget: None,
            playbooks: std::env::var("BASELAB_PLAYBOOKS").as_deref() == Ok("1"),
            defender_th: None,
            skill_tier: None,
            full_scout: false,
        }
    }
}

impl MetaOptions {
    pub fn from_json(value: &Json) -> Result<Self, String> {
        let mut out = Self::default();
        out.mode = string(value, "mode").unwrap_or(out.mode);
        out.n_angles = number(value, "n_angles", 8.0) as usize;
        if let Some(seeds) = value.get("seeds") {
            out.seeds = seeds.arr().iter().map(Json::i64).collect();
        }
        out.modifier = string(value, "modifier");
        if let Some(mix) = value.get("th_mix").filter(|v| !v.is_null()) {
            let mut entries = Vec::new();
            for (key, weight) in mix.obj() {
                let th = key
                    .parse::<i64>()
                    .map_err(|_| "th_mix needs integer Town Halls")?;
                entries.push((th, weight.f64()));
            }
            out.th_mix = Some(entries);
        }
        if value.get("th_mix_env").is_some() {
            out.th_mix_env = string(value, "th_mix_env");
        }
        out.techniques_on = value.get("techniques_on").is_some_and(Json::bool);
        out.angle_offset = number(value, "angle_offset", 0.0);
        out.budget = value.get("budget").and_then(Json::opt_f64);
        if let Some(on) = value.get("playbooks") {
            out.playbooks = on.bool();
        }
        if let Some(th) = value.get("defender_th").filter(|v| !v.is_null()) {
            out.defender_th = Some(th.i64());
        }
        if let Some(tier) = string(value, "skill_tier") {
            out.skill_tier = Some(SkillTier::parse(&tier)?);
        }
        if let Some(full) = value.get("full_scout").filter(|v| !v.is_null()) {
            out.full_scout = full.bool();
        }
        Ok(out)
    }
}

// evaluate.py:343-381: explicit argument > war > environment > battle log.
pub fn meta_th_mix(
    options: &MetaOptions,
    observed: &Observations,
) -> Result<(Vec<(i64, f64)>, String), String> {
    let (mix, source) = if let Some(mix) = &options.th_mix {
        (mix.clone(), "th_mix argument")
    } else if options.mode != "ranked" {
        let th = options.defender_th.unwrap_or(16);
        if !(16..=18).contains(&th) {
            return Err(format!("war mode defender_th must be in 16..=18, got {th}"));
        }
        (vec![(th, 1.0)], "same-TH war")
    } else if let Some(text) = &options.th_mix_env {
        let mut mix = Vec::new();
        let error = "BASELAB_TH_MIX must look like '16:0.3,17:0.7'";
        for item in text.split(',') {
            let parts: Vec<&str> = item.split(':').collect();
            if parts.len() != 2 {
                return Err(error.to_owned());
            }
            let th = parts[0].trim().parse::<i64>().map_err(|_| error)?;
            let weight = parts[1].trim().parse::<f64>().map_err(|_| error)?;
            if mix.iter().any(|(key, _)| *key == th) {
                return Err(error.to_owned());
            }
            mix.push((th, weight));
        }
        (mix, "BASELAB_TH_MIX")
    } else if observed.available {
        (
            (0..3)
                .map(|i| (16 + i as i64, observed.th_counts[i] + 1.0))
                .collect(),
            "ranked defenses + one per TH",
        )
    } else {
        (vec![(18, 0.65), (17, 0.35)], "default (battle log missing)")
    };
    if mix.is_empty() {
        return Err("th_mix must contain a positive Town Hall weight".to_owned());
    }
    if mix.iter().any(|(_, w)| !w.is_finite() || *w < 0.0) {
        return Err("th_mix needs integer Town Halls and finite nonnegative weights".to_owned());
    }
    let total = sum(mix.iter().map(|(_, w)| *w));
    if !total.is_finite() || total <= 0.0 {
        return Err("th_mix must have a finite positive total weight".to_owned());
    }
    let normalized = mix
        .into_iter()
        .filter(|(_, weight)| *weight > 0.0)
        .map(|(th, weight)| (th, weight / total))
        .collect();
    Ok((normalized, source.to_owned()))
}

/// Resolve Town Hall mix with automatic defender-TH matching in War mode.
pub fn meta_th_mix_for_defender(
    options: &MetaOptions,
    observed: &Observations,
    defender_th: i64,
) -> Result<(Vec<(i64, f64)>, String), String> {
    let mut resolved = options.clone();
    if resolved.defender_th.is_none() {
        resolved.defender_th = Some(defender_th);
    }
    meta_th_mix(&resolved, observed)
}

#[derive(Clone, Debug)]
pub struct MetaScenarios {
    pub scenarios: Vec<Scenario>,
    pub th_mix: Vec<(i64, f64)>,
    pub source: String,
    pub build_shares: Vec<(i64, Vec<(String, f64)>)>,
}

// evaluate.py:441-555: no sorting of Town Halls, builds, techniques or seeds.
pub fn meta_scenarios(data: &ScoringData, options: &MetaOptions) -> Result<MetaScenarios, String> {
    let (th_mix, source) = meta_th_mix(options, &data.observations)?;
    if options.seeds.is_empty() && options.budget.is_some() {
        return Err("division by zero".to_owned());
    }
    let profile = options.skill_tier.map(SkillTier::profile);
    let mut scenarios = Vec::new();
    let mut build_shares = Vec::new();
    for (th, tw) in &th_mix {
        let mut builds = data.library(*th, options.mode == "ranked");
        if builds.is_empty() {
            return Err(format!("no saved meta builds for attacker TH{th}"));
        }
        if options.playbooks {
            let kept: Vec<_> = builds
                .iter()
                .copied()
                .filter(|(build, _)| {
                    playbook_family(build.at("archetype").str())
                        .is_some_and(|family| data.playbooks.iter().any(|name| name == family))
                })
                .collect();
            // evaluate.py:517: an empty filter deliberately retains all builds.
            if !kept.is_empty() {
                let total = sum(kept.iter().map(|(_, w)| *w));
                builds = kept.into_iter().map(|(b, w)| (b, w / total)).collect();
            }
        }
        let mut shares = Vec::new();
        for (build, weight) in &builds {
            let id = format!(
                "{}-{}-{}",
                build.at("archetype").str(),
                build.at("th").i64(),
                build.at("build").i64(),
            );
            put(&mut shares, id, *weight);
        }
        build_shares.push((*th, shares));
        for (build, weight) in builds {
            let army = format!(
                "meta:{}-{}-{}",
                build.at("archetype").str(),
                build.at("th").i64(),
                build.at("build").i64(),
            );
            let techniques = if options.techniques_on {
                data.techniques(build, options.playbooks)
            } else {
                vec![None]
            };
            let (sides, stride) = if let Some(budget) = options.budget {
                let units = budget / (5 * options.seeds.len()) as f64;
                let requested = units * tw * weight / techniques.len() as f64;
                if !requested.is_finite() {
                    return Err("budget side allocation must be finite".to_owned());
                }
                let sides = geom::round_half_even(requested);
                (
                    sides.max(SCOUT as f64).min(MAX_SIDES as f64) as usize,
                    MAX_SIDES,
                )
            } else {
                (options.n_angles, options.n_angles)
            };
            let offset =
                0.31 * *th as f64 + 0.07 * army.chars().count() as f64 + options.angle_offset;
            let tactic = profile.map_or(Json::Null, |p| p.to_json());
            let full_scout = options.full_scout || profile.is_some_and(|p| p.full_scout);
            for (k, angle) in angles(sides, offset).into_iter().enumerate() {
                for seed in &options.seeds {
                    for charge in &techniques {
                        scenarios.push(Scenario {
                            army: army.clone(),
                            town_hall: *th,
                            angle,
                            seed: seed * stride as i64 + k as i64,
                            weight: tw * weight
                                / (sides * options.seeds.len() * techniques.len()) as f64,
                            modifier: options.modifier.clone(),
                            group: *seed,
                            tactic: tactic.clone(),
                            charge: charge.clone(),
                            full_scout,
                        });
                    }
                }
            }
        }
    }
    let scenarios = if profile.is_some() {
        // Explicit v2 SkillTier mode uses raw 1.0 unit stats (zero HP/DPS
        // stat-fudging) and does not expand into 5 synthetic strength bins.
        scenarios
    } else {
        assign_skill(&scenarios)
    };
    Ok(MetaScenarios {
        scenarios,
        th_mix,
        source,
        build_shares,
    })
}

/// Generate v2 meta scenarios using `clash_plans::meta_v2` with automatic
/// defender-TH matching in War mode, full-base visible scouting (for Legends
/// and WarPro tiers), and raw `1.0` game stats (zero HP/DPS stat-fudging).
pub fn meta_v2_scenarios(
    defender_th: i64,
    mode: &str,
    skill_tier: SkillTier,
    seeds: &[i64],
    modifier: Option<String>,
    th_mix: Option<Vec<(i64, f64)>>,
) -> Result<MetaScenarios, String> {
    if !(16..=18).contains(&defender_th) {
        return Err(format!(
            "meta_v2_scenarios supports defender TH16..=18, got {defender_th}"
        ));
    }
    if seeds.is_empty() {
        return Err("meta_v2_scenarios requires at least one seed".to_owned());
    }
    let profile = skill_tier.profile();
    let pool_mode = clash_plans::meta_v2::MetaPoolMode::from_mode(mode);
    let (raw_mix, source) = if let Some(mix) = th_mix {
        (mix, "th_mix argument")
    } else if mode != "ranked" && mode != "ranked-th" {
        (vec![(defender_th, 1.0)], "same-TH war")
    } else {
        match defender_th {
            16 => (vec![(16, 0.55), (17, 0.45)], "ranked TH16 v2 default"),
            17 => (vec![(17, 0.60), (18, 0.40)], "ranked TH17 v2 default"),
            _ => (vec![(18, 1.0)], "ranked TH18 v2 default"),
        }
    };
    if raw_mix.is_empty() || raw_mix.iter().any(|(_, w)| !w.is_finite() || *w < 0.0) {
        return Err("th_mix needs finite nonnegative weights".to_owned());
    }
    let total = sum(raw_mix.iter().map(|(_, w)| *w));
    if !total.is_finite() || total <= 0.0 {
        return Err("th_mix must have a finite positive total weight".to_owned());
    }
    let th_mix: Vec<(i64, f64)> = raw_mix
        .into_iter()
        .filter(|(_, w)| *w > 0.0)
        .map(|(th, w)| (th, w / total))
        .collect();

    let sides = profile.scout_sides;
    let tactic = profile.to_json();
    let mut scenarios = Vec::new();
    let mut build_shares = Vec::new();
    for &(th, tw) in &th_mix {
        let weighted = clash_plans::meta_v2::weighted_builds(th, pool_mode);
        if weighted.is_empty() {
            return Err(format!("no meta_v2 builds for attacker TH{th}"));
        }
        let mut shares = Vec::new();
        for (spec, weight) in &weighted {
            put(&mut shares, spec.id(), *weight);
        }
        build_shares.push((th, shares));
        for (spec, weight) in weighted {
            let army = spec.army_key();
            let offset = 0.31 * th as f64 + 0.07 * army.chars().count() as f64;
            let charge = spec.charge_hero.map(|hero| {
                let healers = if hero == "Archer Queen" { 5 } else { 0 };
                (hero.to_owned(), healers)
            });
            for (k, angle) in angles(sides, offset).into_iter().enumerate() {
                for &seed in seeds {
                    scenarios.push(Scenario {
                        army: army.clone(),
                        town_hall: th,
                        angle,
                        seed: seed * sides as i64 + k as i64,
                        weight: tw * weight / (sides * seeds.len()) as f64,
                        modifier: modifier.clone(),
                        group: seed,
                        tactic: tactic.clone(),
                        charge: charge.clone(),
                        full_scout: profile.full_scout,
                    });
                }
            }
        }
    }
    Ok(MetaScenarios {
        scenarios,
        th_mix,
        source: source.to_owned(),
        build_shares,
    })
}

/// Compile a `meta_v2` scenario into a legal prepared plan with raw `1.0`
/// strength (zero HP/DPS stat-fudging), wiring `scenario.charge` onto
/// non-playbook `AttackPlan`s (e.g., Queen Charge LaLo / Hybrid).
pub fn prepare_meta_v2_plan(
    compiler: &clash_plans::compile::Compiler,
    scenario: &Scenario,
) -> Result<Json, String> {
    let spec = clash_plans::meta_v2::by_id(&scenario.army)
        .ok_or_else(|| format!("unknown meta_v2 army {}", scenario.army))?;
    let build = spec.to_build_json();
    let mut plan =
        compiler.plan_for_build(&build, scenario.angle, scenario.seed, &Default::default())?;
    crate::armies::put(&mut plan, "strength", Json::Num(v2_strength()));
    if plan.get("$type").and_then(Json::opt_str) == Some("AttackPlan") {
        if let Some((charge_hero, requested_healers)) = &scenario.charge {
            let funnel: Vec<Json> = crate::armies::list(&plan, "funnel_heroes")
                .iter()
                .filter(|entry| entry.arr()[0].opt_str() != Some(charge_hero.as_str()))
                .cloned()
                .collect();
            let push: Vec<Json> = crate::armies::list(&plan, "push_heroes")
                .iter()
                .filter(|entry| entry.opt_str() != Some(charge_hero.as_str()))
                .cloned()
                .collect();
            let removed = funnel.len() < crate::armies::list(&plan, "funnel_heroes").len()
                || push.len() < crate::armies::list(&plan, "push_heroes").len();
            if removed {
                crate::armies::put(&mut plan, "funnel_heroes", Json::Arr(funnel));
                crate::armies::put(&mut plan, "push_heroes", Json::Arr(push));
                crate::armies::put(&mut plan, "charge_hero", Json::Str(charge_hero.clone()));
                let mut assigned_healers = 0_i64;
                if *requested_healers > 0 {
                    let mut need = *requested_healers;
                    let mut new_support = Vec::new();
                    for wave in crate::armies::list(&plan, "support") {
                        let mut wave_copy = wave.clone();
                        let mut kept_units = Vec::new();
                        for entry in crate::armies::list(wave, "units") {
                            let name = entry.arr()[0].str();
                            let count = entry.arr()[1].i64();
                            if name == "Healer" && need > 0 {
                                let take = count.min(need);
                                assigned_healers += take;
                                need -= take;
                                if count > take {
                                    kept_units.push(Json::Arr(vec![
                                        Json::Str("Healer".to_owned()),
                                        Json::Num((count - take) as f64),
                                    ]));
                                }
                            } else {
                                kept_units.push(entry.clone());
                            }
                        }
                        if !kept_units.is_empty() {
                            crate::armies::put(&mut wave_copy, "units", Json::Arr(kept_units));
                            new_support.push(wave_copy);
                        }
                    }
                    crate::armies::put(&mut plan, "support", Json::Arr(new_support));
                }
                crate::armies::put(&mut plan, "_charge_n", Json::Num(assigned_healers as f64));
            }
        }
    }
    compiler.require_legal(&mut plan)?;
    Ok(plan)
}

#[derive(Clone, Copy, Debug)]
pub struct Outcome {
    pub stars: i64,
    pub destruction: f64,
    pub th_destroyed: bool,
    pub time: f64,
}

impl Outcome {
    pub fn from_json(value: &Json) -> Self {
        let values = value.arr();
        Self {
            stars: values[0].i64(),
            destruction: values[1].f64(),
            th_destroyed: values[2].bool(),
            time: values[3].f64(),
        }
    }

    pub fn to_json(&self) -> Json {
        Json::Arr(vec![
            Json::Num(self.stars as f64),
            Json::Num(self.destruction),
            Json::Bool(self.th_destroyed),
            Json::Num(self.time),
        ])
    }
}

impl From<JobResult> for Outcome {
    fn from(result: JobResult) -> Self {
        Self {
            stars: result.stars as i64,
            destruction: result.destruction as f64,
            th_destroyed: result.th_destroyed,
            time: result.time,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Selection {
    pub scenario: usize,
    pub weight: f64,
}

// evaluate.py:723-762: insertion-ordered groups/sides, lexicographic
// itertools.combinations, and Python max's first occurrence on ties.
/// Oracle upper bound: uses completed real-state battles. Visible scouting
/// must call `scouted_by` with independent hidden-ensemble predictions instead.
pub fn scouted(
    scenarios: &[Scenario],
    results: &[Outcome],
    scout: Option<usize>,
) -> Vec<Selection> {
    let utility: Vec<_> = results
        .iter()
        .map(|row| {
            (
                attacker_trophies(row.stars, row.destruction) as f64,
                row.destruction,
            )
        })
        .collect();
    scouted_by(scenarios, &utility, scout)
}

pub fn scouted_by(
    scenarios: &[Scenario],
    utility: &[(f64, f64)],
    scout: Option<usize>,
) -> Vec<Selection> {
    let count = scenarios.len().min(utility.len());
    let scout = scout.unwrap_or(SCOUT);
    if scout <= 1 {
        return (0..count)
            .map(|index| Selection {
                scenario: index,
                weight: scenarios[index].weight,
            })
            .collect();
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for index in 0..count {
        let sc = &scenarios[index];
        let existing = groups.iter_mut().find(|rows| {
            let first = &scenarios[rows[0]];
            first.army == sc.army
                && first.town_hall == sc.town_hall
                && first.modifier == sc.modifier
                && first.group == sc.group
                && first.full_scout == sc.full_scout
        });
        if let Some(group) = existing {
            group.push(index);
        } else {
            groups.push(vec![index]);
        }
    }
    let mut out = Vec::new();
    for rows in groups {
        let weight = sum(rows.iter().map(|i| scenarios[*i].weight));
        let mut sides: Vec<(f64, Vec<usize>)> = Vec::new();
        for index in &rows {
            let angle = geom::round6(scenarios[*index].angle);
            if let Some((_, side)) = sides.iter_mut().find(|(a, _)| *a == angle) {
                side.push(*index);
            } else {
                sides.push((angle, vec![*index]));
            }
        }
        let k = if scenarios[rows[0]].full_scout {
            sides.len()
        } else {
            scout.min(sides.len())
        };
        let mut combinations = Vec::new();
        let mut indices: Vec<usize> = (0..k).collect();
        loop {
            let mut best = sides[indices[0]].1[0];
            for side in &indices {
                for candidate in &sides[*side].1 {
                    if utility[*candidate] > utility[best] {
                        best = *candidate;
                    }
                }
            }
            combinations.push(best);
            let Some(position) = (0..k).rev().find(|i| indices[*i] != *i + sides.len() - k) else {
                break;
            };
            indices[position] += 1;
            for i in position + 1..k {
                indices[i] = indices[i - 1] + 1;
            }
        }
        let per = weight / combinations.len() as f64;
        out.extend(combinations.into_iter().map(|scenario| Selection {
            scenario,
            weight: per,
        }));
    }
    out
}

// evaluate.py:791,796: decimal formatting rounds the exact binary input,
// unlike multiplying by a power of ten before rounding.
fn round_decimal(value: f64, digits: usize) -> f64 {
    if !value.is_finite() {
        return value;
    }
    format!("{value:.digits$}")
        .parse()
        .expect("rounded decimal")
}

#[derive(Clone, Debug)]
pub struct ArmySummary {
    pub stars: f64,
    pub pct: f64,
    pub three: f64,
    pub troph: f64,
}

#[derive(Default)]
struct ArmyTotals {
    weight: f64,
    stars: f64,
    pct: f64,
    three: f64,
    troph: f64,
}

#[derive(Clone, Debug)]
pub struct Evaluation {
    pub ranked_trophies: f64,
    pub three_star_rate: f64,
    pub avg_stars: f64,
    pub avg_destruction: f64,
    pub th_kill_rate: f64,
    pub per_army: Vec<(String, ArmySummary)>,
    pub worst_side: Vec<(String, (i64, f64, f64))>,
}

impl Evaluation {
    pub fn to_json(&self) -> Json {
        let per_army = self
            .per_army
            .iter()
            .map(|(key, values)| {
                let values = object(vec![
                    ("stars", Json::Num(values.stars)),
                    ("pct", Json::Num(values.pct)),
                    ("three", Json::Num(values.three)),
                    ("troph", Json::Num(values.troph)),
                ]);
                (key.clone(), values)
            })
            .collect();
        let worst_side = self
            .worst_side
            .iter()
            .map(|(key, (stars, pct, angle))| {
                let values = Json::Arr(vec![
                    Json::Num(*stars as f64),
                    Json::Num(*pct),
                    Json::Num(*angle),
                ]);
                (key.clone(), values)
            })
            .collect();
        object(vec![
            ("ranked_trophies", Json::Num(self.ranked_trophies)),
            ("three_star_rate", Json::Num(self.three_star_rate)),
            ("avg_stars", Json::Num(self.avg_stars)),
            ("avg_destruction", Json::Num(self.avg_destruction)),
            ("th_kill_rate", Json::Num(self.th_kill_rate)),
            ("per_army", Json::Obj(per_army)),
            ("worst_side", Json::Obj(worst_side)),
        ])
    }
}

// evaluate.py:765-797: normalize only aggregate weights; per-army sums use
// original scouting weights and are rounded after division.
pub fn summarise(
    scenarios: &[Scenario],
    results: &[Outcome],
    scout: Option<usize>,
) -> Result<Evaluation, String> {
    let rows = scouted(scenarios, results, scout);
    let total = sum(rows.iter().map(|row| row.weight));
    if !rows.is_empty() && total == 0.0 {
        return Err("summary weights sum to zero".to_owned());
    }
    let mut ev = Evaluation {
        ranked_trophies: 0.0,
        three_star_rate: 0.0,
        avg_stars: 0.0,
        avg_destruction: 0.0,
        th_kill_rate: 0.0,
        per_army: Vec::new(),
        worst_side: Vec::new(),
    };
    let mut armies: Vec<(String, ArmyTotals)> = Vec::new();
    for row in rows {
        let sc = &scenarios[row.scenario];
        let r = &results[row.scenario];
        let weight = row.weight / total;
        let trophies = defender_trophies(r.stars, r.destruction) as f64;
        let three = f64::from(u8::from(r.stars >= 3));
        ev.ranked_trophies += weight * trophies;
        ev.three_star_rate += weight * three;
        ev.avg_stars += weight * r.stars as f64;
        ev.avg_destruction += weight * r.destruction;
        ev.th_kill_rate += weight * f64::from(u8::from(r.th_destroyed));
        let key = format!("{}@TH{}", sc.army, sc.town_hall);
        if !armies.iter().any(|(name, _)| name == &key) {
            armies.push((key.clone(), ArmyTotals::default()));
        }
        let values = &mut armies.iter_mut().find(|(name, _)| name == &key).unwrap().1;
        values.weight += row.weight;
        values.stars += row.weight * r.stars as f64;
        values.pct += row.weight * r.destruction;
        values.three += row.weight * three;
        values.troph += row.weight * trophies;
        let current = ev.worst_side.iter().find(|(name, _)| name == &key);
        if current
            .is_none_or(|(_, (s, p, _))| r.stars > *s || (r.stars == *s && r.destruction > *p))
        {
            put(
                &mut ev.worst_side,
                key,
                (r.stars, r.destruction, round_decimal(sc.angle, 2)),
            );
        }
    }
    for (key, values) in armies {
        if values.weight == 0.0 {
            return Err(format!("summary army {key} has zero weight"));
        }
        let averages = ArmySummary {
            stars: round_decimal(values.stars / values.weight, 3),
            pct: round_decimal(values.pct / values.weight, 3),
            three: round_decimal(values.three / values.weight, 3),
            troph: round_decimal(values.troph / values.weight, 3),
        };
        ev.per_army.push((key, averages));
    }
    Ok(ev)
}

// deploy.py:22-34,63-95: expand only buildings other than Teslas and walls;
// traps do not block deployment. Flood the full margin, then count pockets.
pub fn hole_tiles(layout: &Json, sizes: &[(String, usize)], village: i64, margin: i64) -> usize {
    crate::layout::geometry::hole_tiles_json(layout, sizes, village, margin)
}

// optimize.py:42-65: destruction is a ranked tie-breaker; war prioritizes 3*.
pub fn objective(ev: &Evaluation, mode: &str, holes: usize, per_tile: Option<f64>) -> f64 {
    let per = per_tile.unwrap_or(match mode {
        "ranked" => 0.25,
        "ranked-th" => 1.0,
        _ => 0.8,
    });
    let penalty = holes as f64 * per;
    if mode == "ranked" {
        ev.ranked_trophies - 0.00005 * ev.avg_destruction - penalty
    } else if mode == "ranked-th" {
        // Town Hall survival first (percentage points), trophies to break ties.
        100.0 * (1.0 - ev.th_kill_rate) + 0.1 * ev.ranked_trophies - penalty
    } else {
        100.0 * (1.0 - ev.three_star_rate)
            - 10.0 * ev.avg_stars
            - 0.05 * ev.avg_destruction
            - penalty
    }
}

/// 95% confidence interval for an evaluation metric.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ConfidenceInterval {
    pub low: f64,
    pub high: f64,
}

impl ConfidenceInterval {
    pub fn to_json(&self) -> Json {
        object(vec![
            ("low", Json::Num(self.low)),
            ("high", Json::Num(self.high)),
        ])
    }
}

/// Extended Clash Lab v2 evaluation summary adding timefail rate, worst-10%
/// tail risk (`p10_trophies` and `cvar10_trophies`), worst-archetype 3-star
/// vulnerability, and 95% confidence intervals while preserving `Evaluation`
/// unchanged for backwards compatibility.
#[derive(Clone, Debug)]
pub struct EvaluationV2 {
    pub base: Evaluation,
    pub timefail_rate: f64,
    pub p10_trophies: f64,
    pub cvar10_trophies: f64,
    pub worst_archetype: Option<String>,
    pub worst_archetype_rate: f64,
    pub trophy_ci95: ConfidenceInterval,
    pub three_star_ci95: ConfidenceInterval,
    pub destruction_ci95: ConfidenceInterval,
    pub effective_samples: f64,
    pub skill_tier: SkillTier,
}

impl EvaluationV2 {
    pub fn to_json(&self) -> Json {
        object(vec![
            ("base", self.base.to_json()),
            ("ranked_trophies", Json::Num(self.base.ranked_trophies)),
            ("three_star_rate", Json::Num(self.base.three_star_rate)),
            ("avg_stars", Json::Num(self.base.avg_stars)),
            ("avg_destruction", Json::Num(self.base.avg_destruction)),
            ("th_kill_rate", Json::Num(self.base.th_kill_rate)),
            ("timefail_rate", Json::Num(self.timefail_rate)),
            ("p10_trophies", Json::Num(self.p10_trophies)),
            ("cvar10_trophies", Json::Num(self.cvar10_trophies)),
            (
                "worst_archetype",
                self.worst_archetype.clone().map_or(Json::Null, Json::Str),
            ),
            ("worst_archetype_rate", Json::Num(self.worst_archetype_rate)),
            ("trophy_ci95", self.trophy_ci95.to_json()),
            ("three_star_ci95", self.three_star_ci95.to_json()),
            ("destruction_ci95", self.destruction_ci95.to_json()),
            ("effective_samples", Json::Num(self.effective_samples)),
            ("skill_tier", Json::Str(self.skill_tier.name().to_owned())),
        ])
    }
}

fn continuous_ci95(samples: &[(f64, f64)], mean: f64, lo: f64, hi: f64) -> ConfidenceInterval {
    if samples.is_empty() {
        return ConfidenceInterval { low: lo, high: lo };
    }
    let w2: f64 = samples.iter().map(|&(_, w)| w * w).sum();
    if w2 <= 0.0 || w2 >= 1.0 - 1e-12 {
        let clamped = mean.clamp(lo, hi);
        return ConfidenceInterval {
            low: clamped,
            high: clamped,
        };
    }
    let n_eff = 1.0 / w2;
    let var = sum(samples.iter().map(|&(x, w)| w * (x - mean) * (x - mean))) / (1.0 - w2);
    let se = (var.max(0.0) / n_eff).sqrt();
    let half = Z_95 * se;
    ConfidenceInterval {
        low: (mean - half).clamp(lo, hi),
        high: (mean + half).clamp(lo, hi),
    }
}

fn wilson_ci95(rate: f64, n_eff: f64) -> ConfidenceInterval {
    if n_eff <= 0.0 {
        return ConfidenceInterval {
            low: 0.0,
            high: 1.0,
        };
    }
    let p = rate.clamp(0.0, 1.0);
    let z2 = Z_95 * Z_95;
    let denom = 1.0 + z2 / n_eff;
    let center = (p + z2 / (2.0 * n_eff)) / denom;
    let margin = (Z_95 / denom) * ((p * (1.0 - p) / n_eff) + z2 / (4.0 * n_eff * n_eff)).sqrt();
    ConfidenceInterval {
        low: (center - margin).clamp(0.0, 1.0),
        high: (center + margin).clamp(0.0, 1.0),
    }
}

fn weighted_p10_and_cvar10(values: &[(f64, f64)]) -> (f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0);
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let alpha = 0.10;
    let mut cumulative = 0.0;
    let mut p10 = sorted.last().unwrap().0;
    for &(val, w) in &sorted {
        cumulative += w;
        if cumulative >= alpha - 1e-12 {
            p10 = val;
            break;
        }
    }
    let mut remaining = alpha;
    let mut weighted_tail = 0.0;
    let mut consumed = 0.0;
    for &(val, w) in &sorted {
        if remaining <= 1e-12 {
            break;
        }
        let take = w.min(remaining);
        weighted_tail += take * val;
        consumed += take;
        remaining -= take;
    }
    let cvar10 = if consumed > 0.0 {
        weighted_tail / consumed
    } else {
        p10
    };
    (p10, cvar10)
}

fn summarise_selected_v2(
    scenarios: &[Scenario],
    results: &[Outcome],
    rows: Vec<Selection>,
    skill_tier: SkillTier,
) -> Result<EvaluationV2, String> {
    // Aggregate duplicate Selection rows per unique scenario index (e.g.
    // C(n, k) SubsetPairs picking the same winning side repeatedly) so
    // Kish effective_samples and 95% CIs are never artificially inflated.
    let mut aggregated: Vec<Selection> = Vec::new();
    for row in rows {
        if let Some(existing) = aggregated.iter_mut().find(|s| s.scenario == row.scenario) {
            existing.weight += row.weight;
        } else {
            aggregated.push(row);
        }
    }
    let total = sum(aggregated.iter().map(|row| row.weight));
    if !aggregated.is_empty() && total == 0.0 {
        return Err("summary weights sum to zero".to_owned());
    }
    let mut ev = Evaluation {
        ranked_trophies: 0.0,
        three_star_rate: 0.0,
        avg_stars: 0.0,
        avg_destruction: 0.0,
        th_kill_rate: 0.0,
        per_army: Vec::new(),
        worst_side: Vec::new(),
    };
    let mut armies: Vec<(String, ArmyTotals)> = Vec::new();
    let mut timefail_rate = 0.0;
    let mut trophy_samples = Vec::with_capacity(aggregated.len());
    let mut destruction_samples = Vec::with_capacity(aggregated.len());
    let mut w2_sum = 0.0;

    for row in aggregated {
        let sc = &scenarios[row.scenario];
        let r = &results[row.scenario];
        let weight = row.weight / total;
        let trophies = defender_trophies(r.stars, r.destruction) as f64;
        let three = f64::from(u8::from(r.stars >= 3));
        let timefail = f64::from(u8::from(r.stars < 3 && r.time >= BATTLE_TIME_LIMIT_S - 0.5));
        ev.ranked_trophies += weight * trophies;
        ev.three_star_rate += weight * three;
        ev.avg_stars += weight * r.stars as f64;
        ev.avg_destruction += weight * r.destruction;
        ev.th_kill_rate += weight * f64::from(u8::from(r.th_destroyed));
        timefail_rate += weight * timefail;
        trophy_samples.push((trophies, weight));
        destruction_samples.push((r.destruction, weight));
        w2_sum += weight * weight;

        let key = format!("{}@TH{}", sc.army, sc.town_hall);
        if !armies.iter().any(|(name, _)| name == &key) {
            armies.push((key.clone(), ArmyTotals::default()));
        }
        let values = &mut armies.iter_mut().find(|(name, _)| name == &key).unwrap().1;
        values.weight += row.weight;
        values.stars += row.weight * r.stars as f64;
        values.pct += row.weight * r.destruction;
        values.three += row.weight * three;
        values.troph += row.weight * trophies;
        let current = ev.worst_side.iter().find(|(name, _)| name == &key);
        if current
            .is_none_or(|(_, (s, p, _))| r.stars > *s || (r.stars == *s && r.destruction > *p))
        {
            put(
                &mut ev.worst_side,
                key,
                (r.stars, r.destruction, round_decimal(sc.angle, 2)),
            );
        }
    }

    let mut worst_archetype: Option<String> = None;
    let mut worst_tuple: Option<(f64, f64, f64)> = None;
    for (key, values) in armies {
        if values.weight == 0.0 {
            return Err(format!("summary army {key} has zero weight"));
        }
        let three_raw = values.three / values.weight;
        let stars_raw = values.stars / values.weight;
        let pct_raw = values.pct / values.weight;
        let candidate = (three_raw, stars_raw, pct_raw);
        if worst_tuple.is_none_or(|best| candidate > best) {
            worst_tuple = Some(candidate);
            worst_archetype = Some(key.clone());
        }
        let averages = ArmySummary {
            stars: round_decimal(stars_raw, 3),
            pct: round_decimal(pct_raw, 3),
            three: round_decimal(three_raw, 3),
            troph: round_decimal(values.troph / values.weight, 3),
        };
        ev.per_army.push((key, averages));
    }

    let effective_samples = if w2_sum > 0.0 { 1.0 / w2_sum } else { 0.0 };
    let (p10_trophies, cvar10_trophies) = weighted_p10_and_cvar10(&trophy_samples);
    let trophy_ci95 = continuous_ci95(&trophy_samples, ev.ranked_trophies, 0.0, 40.0);
    let three_star_ci95 = wilson_ci95(ev.three_star_rate, effective_samples);
    let destruction_ci95 = continuous_ci95(&destruction_samples, ev.avg_destruction, 0.0, 100.0);
    let worst_archetype_rate = worst_tuple.map_or(0.0, |(three, _, _)| three);

    Ok(EvaluationV2 {
        base: ev,
        timefail_rate,
        p10_trophies,
        cvar10_trophies,
        worst_archetype,
        worst_archetype_rate,
        trophy_ci95,
        three_star_ci95,
        destruction_ci95,
        effective_samples,
        skill_tier,
    })
}

/// Summarise battles with extended v2 risk, timefail, worst-archetype, and 95%
/// confidence-interval metrics.
pub fn summarise_v2(
    scenarios: &[Scenario],
    results: &[Outcome],
    scout: Option<usize>,
    skill_tier: SkillTier,
) -> Result<EvaluationV2, String> {
    let rows = scouted(scenarios, results, scout);
    summarise_selected_v2(scenarios, results, rows, skill_tier)
}

/// Summarise already-committed `ScoutRun` scenarios/outcomes without re-running
/// oracle side selection (preserves strict visible-only scouting).
pub fn summarise_preselected_v2(
    scenarios: &[Scenario],
    results: &[Outcome],
    skill_tier: SkillTier,
) -> Result<EvaluationV2, String> {
    let count = scenarios.len().min(results.len());
    let rows = (0..count)
        .map(|scenario| Selection {
            scenario,
            weight: scenarios[scenario].weight,
        })
        .collect();
    summarise_selected_v2(scenarios, results, rows, skill_tier)
}

/// Risk-aware v2 base-defense objective combining expected performance with
/// CVaR10 tail resilience and a worst-archetype anti-exploit penalty.
pub fn objective_v2(ev: &EvaluationV2, mode: &str, holes: usize, per_tile: Option<f64>) -> f64 {
    let base = objective(&ev.base, mode, holes, per_tile);
    if mode == "ranked" || mode == "ranked-th" {
        base + 0.15 * ev.cvar10_trophies - 5.0 * ev.worst_archetype_rate
    } else {
        base - 15.0 * ev.worst_archetype_rate + 0.10 * ev.cvar10_trophies
    }
}

/// Expected CWL stars saved relative to a 3-star concede (`3.0 - avg_stars`).
/// Each 2-star hold saves 1.0★, each 1-star upset saves 2.0★, and each 0-star saves 3.0★.
#[inline]
pub fn cwl_stars_saved(avg_stars: f64) -> f64 {
    (3.0 - avg_stars).clamp(0.0, 3.0)
}

/// Pure CWL Star-Value defensive score (independent of Legends trophies).
/// Rewards 3-star holds, expected stars saved (`3 - avg_stars`), <=1-star upsets,
/// Town Hall survival, and 180s timefails while penalizing raw destruction conceded.
pub fn cwl_star_value_score(
    three_star_rate: f64,
    avg_stars: f64,
    one_star_or_less_rate: f64,
    th_survival_rate: f64,
    timefail_rate: f64,
    avg_destruction: f64,
) -> f64 {
    let hold_rate = (1.0 - three_star_rate).clamp(0.0, 1.0);
    let stars_saved = cwl_stars_saved(avg_stars);
    let one_star = one_star_or_less_rate.clamp(0.0, 1.0);
    let th_surv = th_survival_rate.clamp(0.0, 1.0);
    let timefail = timefail_rate.clamp(0.0, 1.0);
    let destr = avg_destruction.clamp(0.0, 100.0);
    120.0 * hold_rate + 60.0 * stars_saved + 35.0 * one_star + 20.0 * th_surv + 25.0 * timefail
        - 0.15 * destr
}

/// CWL Star-Value objective over an `EvaluationV2` summary plus `one_star_or_less_rate`
/// and interior deploy-hole count, preserving `objective` / `objective_v2` unchanged.
pub fn objective_cwl_v2(
    ev: &EvaluationV2,
    one_star_or_less_rate: f64,
    holes: usize,
    per_tile: Option<f64>,
) -> f64 {
    let th_survival_rate = (1.0 - ev.base.th_kill_rate).clamp(0.0, 1.0);
    let base = cwl_star_value_score(
        ev.base.three_star_rate,
        ev.base.avg_stars,
        one_star_or_less_rate,
        th_survival_rate,
        ev.timefail_rate,
        ev.base.avg_destruction,
    );
    let hole_pen = holes as f64 * per_tile.unwrap_or(0.8);
    base - 30.0 * ev.worst_archetype_rate.clamp(0.0, 1.0) - hole_pen
}

/// M2 implements this trait with native plan construction. A plan must already
/// include tactics, charges and strength * skill, as rust_bridge.py:129-149.
pub trait PlanProvider {
    fn prepare(&mut self, scenario: &Scenario, strength: f64) -> Result<Json, String>;
}

pub struct PreparedPlans {
    pub scenarios: Vec<Scenario>,
    pub plans: Vec<Json>,
    pub indices: Vec<usize>,
}

impl PlanProvider for PreparedPlans {
    fn prepare(&mut self, scenario: &Scenario, strength: f64) -> Result<Json, String> {
        let index = self
            .scenarios
            .iter()
            .position(|candidate| candidate == scenario)
            .ok_or("scenario has no prepared plan")?;
        let plan = self
            .indices
            .get(index)
            .ok_or("scenario has no prepared plan index")?;
        let plan = self
            .plans
            .get(*plan)
            .ok_or("prepared plan index out of range")?;
        let is_v2_profile = scenario.tactic.get("skill_tier").is_some()
            || scenario.tactic.get("stat_multiplier") == Some(&Json::Num(v2_strength()));
        let expected = if is_v2_profile {
            v2_strength()
        } else {
            strength * skill(scenario.seed)
        };
        if plan.at("strength").f64().to_bits() != expected.to_bits() {
            return Err(if is_v2_profile {
                "prepared v2 plan strength must equal 1.0".to_owned()
            } else {
                "prepared plan strength differs from calibration * skill".to_owned()
            });
        }
        Ok(plan.clone())
    }
}

/// Construct once, reuse for batches of layout indices without serialization.
pub struct Scorer {
    pub runner: Runner,
    pub scenarios: Vec<Scenario>,
    pub plan_indices: Vec<usize>,
}

impl Scorer {
    pub fn new(
        catalog: Arc<Catalog>,
        layouts: Vec<Json>,
        scenarios: Vec<Scenario>,
        plans: Vec<Json>,
        plan_indices: Vec<usize>,
    ) -> Result<Self, String> {
        if scenarios.len() != plan_indices.len() || plan_indices.iter().any(|i| *i >= plans.len()) {
            return Err("each scenario needs a valid prepared plan index".to_owned());
        }
        Ok(Self {
            runner: Runner::new(catalog, PreparedInputs::new(layouts, plans)),
            scenarios,
            plan_indices,
        })
    }

    pub fn with_provider(
        catalog: Arc<Catalog>,
        layouts: Vec<Json>,
        scenarios: Vec<Scenario>,
        strength: &Strength,
        provider: &mut impl PlanProvider,
    ) -> Result<Self, String> {
        let plans = scenarios
            .iter()
            .map(|sc| provider.prepare(sc, strength.get(&sc.army)))
            .collect::<Result<Vec<_>, _>>()?;
        let indices = (0..plans.len()).collect();
        Self::new(catalog, layouts, scenarios, plans, indices)
    }

    pub fn run(&self, layouts: &[usize], threads: usize) -> Result<Vec<Vec<Outcome>>, String> {
        let mut jobs = Vec::new();
        for index in layouts {
            let layout = self
                .runner
                .inputs()
                .layouts
                .get(*index)
                .ok_or("layout index out of range")?;
            let th = number(layout, "town_hall", 16.0) as i64;
            for (sc, plan) in self.scenarios.iter().zip(&self.plan_indices) {
                jobs.push(Job::new(*index, *plan, sc.seed, th, sc.modifier.clone()));
            }
        }
        let outcomes = self
            .runner
            .run(&jobs, threads)
            .map_err(|error| format!("scoring battles: {error:?}"))?;
        if self.scenarios.is_empty() {
            return Ok(layouts.iter().map(|_| Vec::new()).collect());
        }
        Ok(outcomes
            .chunks(self.scenarios.len())
            .map(|rows| rows.iter().copied().map(Outcome::from).collect())
            .collect())
    }
}

#[cfg(test)]
mod cwl_scoring_tests {
    use super::*;

    #[test]
    fn cwl_star_value_ranks_1star_upset_above_2star_hold_above_3star_concede() {
        let one_star = cwl_star_value_score(0.0, 1.0, 1.0, 1.0, 0.5, 68.0);
        let two_star = cwl_star_value_score(0.0, 2.0, 0.0, 0.0, 0.4, 84.0);
        let three_star = cwl_star_value_score(1.0, 3.0, 0.0, 0.0, 0.0, 100.0);
        assert!(one_star > two_star);
        assert!(two_star > three_star);
        assert!((cwl_stars_saved(1.75) - 1.25).abs() < 1e-12);
    }

    #[test]
    fn objective_cwl_v2_penalizes_worst_breaker_and_holes() {
        let mut ev = EvaluationV2 {
            base: Evaluation {
                ranked_trophies: 14.0,
                three_star_rate: 0.25,
                avg_stars: 2.1,
                avg_destruction: 86.0,
                th_kill_rate: 0.85,
                per_army: Vec::new(),
                worst_side: Vec::new(),
            },
            timefail_rate: 0.30,
            p10_trophies: 0.0,
            cvar10_trophies: 0.0,
            worst_archetype: Some("thrower-ruin-smash-18-1".to_owned()),
            worst_archetype_rate: 0.50,
            trophy_ci95: ConfidenceInterval::default(),
            three_star_ci95: ConfidenceInterval::default(),
            destruction_ci95: ConfidenceInterval::default(),
            effective_samples: 12.0,
            skill_tier: SkillTier::WarPro,
        };
        let clean = objective_cwl_v2(&ev, 0.15, 0, None);
        let with_holes = objective_cwl_v2(&ev, 0.15, 3, None);
        assert!(clean > with_holes);
        ev.worst_archetype_rate = 1.0;
        let weak_tail = objective_cwl_v2(&ev, 0.15, 0, None);
        assert!(clean > weak_tail);
    }
}
