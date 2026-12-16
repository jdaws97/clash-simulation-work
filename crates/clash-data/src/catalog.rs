//! Ports specs.py:19-48,401-503; rust_export.py:103-134 supplies all static data.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::fast_hash::FastMap as HashMap;
use crate::json::{self, Json};
use crate::labels::{Special, Specials, Tag};
use crate::node::Node;
use crate::stats::{Level, Stats};

/// An explicit runtime catalog override. The current name takes precedence
/// over the legacy name when both are set.
pub fn override_path() -> Option<PathBuf> {
    std::env::var_os("CLASH_CATALOG")
        .or_else(|| std::env::var_os("BASELAB_CATALOG"))
        .map(PathBuf::from)
}

/// Resolve a runtime catalog for a workspace root; callers' explicit CLI or
/// configuration paths take precedence over this environment/default lookup.
pub fn path(root: &Path) -> PathBuf {
    override_path().unwrap_or_else(|| root.join("data/generated/catalog.json"))
}

// Python int(cell), accepting both CSV text and resolved ClashKing numbers.
pub fn game_int(row: &Json, key: &str, default: i64) -> i64 {
    row.get(key).map_or(default, |value| match value {
        Json::Num(number) => *number as i64,
        _ => value
            .str()
            .trim()
            .parse::<i64>()
            .expect("integer game-data cell"),
    })
}

// defense.py:746-889; units.py:1244-1250: Python int(row[key]) requires the cell.
pub fn game_required_int(row: &Json, key: &str) -> i64 {
    let value = row.at(key);
    match value {
        Json::Num(number) => *number as i64,
        _ => value
            .str()
            .trim()
            .parse::<i64>()
            .expect("required integer game-data cell"),
    }
}

// heroes.py:153-160; units.py:2350-2359: preserve decimal float(row[key]) cells.
pub fn game_float(row: &Json, key: &str) -> f64 {
    let value = row.at(key);
    match value {
        Json::Num(number) => *number,
        _ => value
            .str()
            .trim()
            .parse::<f64>()
            .expect("floating-point game-data cell"),
    }
}

#[derive(Clone, Debug)]
pub struct UnitSpec {
    pub name: String,
    pub prefer: Tag,
    pub walls: Tag,
    pub attack: Tag,
    pub splash: f64,
    pub splash_ground_only: bool,
    pub chain: usize,
    pub chain_range: f64,
    pub chain_decay: f64,
    pub chain_from_primary: bool,
    pub bounces: usize,
    pub bounce_gap: f64,
    pub pierce: f64,
    pub vs_walls: f64,
    pub vs_resources: f64,
    pub vs_defenses: f64,
    pub vs_heroes: f64,
    pub vs_buildings: f64,
    pub engages_units: bool,
    pub death_damage: Option<String>,
    pub death_radius: f64,
    pub death_delay: f64,
    pub death_freeze: Option<String>,
    pub death_freeze_radius: f64,
    pub death_spawn: Vec<Json>,
    pub special: Specials,
    pub heal_air: bool,
    pub flying_override: Option<bool>,
    pub notes: String,
}

impl UnitSpec {
    #[inline]
    pub fn has_special(&self, special: Special) -> bool {
        self.special.contains(special)
    }

    pub fn load(n: Node<'_>) -> Self {
        n.require_type("UnitSpec");
        n.keys(&[
            "name",
            "prefer",
            "walls",
            "attack",
            "splash",
            "splash_ground_only",
            "chain",
            "chain_range",
            "chain_decay",
            "chain_from_primary",
            "bounces",
            "bounce_gap",
            "pierce",
            "vs_walls",
            "vs_resources",
            "vs_defenses",
            "vs_heroes",
            "vs_buildings",
            "engages_units",
            "death_damage",
            "death_radius",
            "death_delay",
            "death_freeze",
            "death_freeze_radius",
            "death_spawn",
            "special",
            "heal_air",
            "flying_override",
            "notes",
        ]);
        Self {
            name: n.field("name").string(),
            prefer: n.field("prefer").string().into(),
            walls: n.field("walls").string().into(),
            attack: n.field("attack").string().into(),
            splash: n.field("splash").number(),
            splash_ground_only: n.field("splash_ground_only").boolean(),
            chain: n.field("chain").usize(),
            chain_range: n.field("chain_range").number(),
            chain_decay: n.field("chain_decay").number(),
            chain_from_primary: n.field("chain_from_primary").boolean(),
            bounces: n.field("bounces").usize(),
            bounce_gap: n.field("bounce_gap").number(),
            pierce: n.field("pierce").number(),
            vs_walls: n.field("vs_walls").number(),
            vs_resources: n.field("vs_resources").number(),
            vs_defenses: n.field("vs_defenses").number(),
            vs_heroes: n.field("vs_heroes").number(),
            vs_buildings: n.field("vs_buildings").number(),
            engages_units: n.field("engages_units").boolean(),
            death_damage: n.field("death_damage").optional_string(),
            death_radius: n.field("death_radius").number(),
            death_delay: n.field("death_delay").number(),
            death_freeze: n.field("death_freeze").optional_string(),
            death_freeze_radius: n.field("death_freeze_radius").number(),
            death_spawn: n
                .field("death_spawn")
                .array()
                .iter()
                .map(|v| v.value.clone())
                .collect(),
            special: {
                let mut specials = Specials::default();
                for value in n.field("special").array() {
                    specials.insert(value.value.str());
                }
                specials
            },
            heal_air: n.field("heal_air").boolean(),
            flying_override: n.field("flying_override").optional_bool(),
            notes: n.field("notes").string(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct UnitNumbers {
    pub hp: f64,
    /// specs.py:546-557: exported per-hit damage already includes DPS correction.
    pub dmg: f64,
    pub dps: f64,
    pub interval: f64,
    pub range: f64,
    pub speed: f64,
    pub housing: i64,
    pub flying: bool,
    pub hits_air: bool,
    pub hits_ground: bool,
}

impl UnitNumbers {
    fn load(n: Node<'_>) -> Self {
        n.keys(&[
            "hp",
            "dmg",
            "dps",
            "interval",
            "range",
            "speed",
            "housing",
            "flying",
            "hits_air",
            "hits_ground",
        ]);
        Self {
            hp: n.field("hp").number(),
            dmg: n.field("dmg").number(),
            dps: n.field("dps").number(),
            interval: n.field("interval").number(),
            range: n.field("range").number(),
            speed: n.field("speed").number(),
            housing: n.field("housing").integer(),
            flying: n.field("flying").boolean(),
            hits_air: n.field("hits_air").boolean(),
            hits_ground: n.field("hits_ground").boolean(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct CatalogUnit {
    pub spec: Arc<UnitSpec>,
    pub summon_spec: Arc<UnitSpec>,
}

#[derive(Clone, Debug)]
pub struct BuildingType {
    pub key: String,
    pub name: String,
    pub size: usize,
    pub count: usize,
    pub kind: Tag,
    pub counted: bool,
    pub weapon_key: Option<String>,
}

/// Precompiled projectile flight parameters (tiles/s, tiles, seconds).
#[derive(Clone, Copy, Debug)]
pub struct ProjectileSpec {
    pub speed: f64,
    pub start_offset: f64,
    pub fixed_travel: f64,
    pub damage_delay: f64,
    pub max_bounce_distance: f64,
    pub dont_track_target: bool,
}

/// Precompiled Giga Inferno parameters for TH13–TH16.
#[derive(Clone, Copy, Debug)]
pub struct GigaInfernoProfile {
    pub dps: f64,
    pub targets: usize,
    pub range: f64,
    pub death: f64,
    pub death_radius: f64,
    pub poison_dps: f64,
    pub poison_time: f64,
    pub slow: f64,
}

/// Precompiled hot-path tables populated once at catalog load time to eliminate
/// per-tick JSON and wiki-column substring lookups inside combat loops.
#[derive(Clone, Debug)]
pub struct HotCatalog {
    pub does_not_open_cc: HashMap<String, bool>,
    pub warden_hero_weight: f64,
    pub warden_pet_weight: f64,
    pub warden_weights: HashMap<String, f64>,
    pub def_rage_gap: f64,
    pub def_rage_boost_time: f64,
    pub jump_boost_time: f64,
    pub hero_patrol_radius: HashMap<String, f64>,
    pub hero_alert_radius: HashMap<String, f64>,
    pub hero_search_radius: HashMap<String, f64>,
    pub hero_bell_range: f64,
    pub hero_bell_levels: HashMap<i64, (f64, f64)>,
    pub projectiles: HashMap<String, ProjectileSpec>,
    pub giga_inferno: [GigaInfernoProfile; 4],
}

impl HotCatalog {
    fn build(
        stats: &Stats,
        game_data: &HashMap<String, HashMap<String, Vec<Json>>>,
        warden_weights_json: &Json,
        setup: &Json,
    ) -> Self {
        let mut does_not_open_cc = HashMap::default();
        for table in ["characters", "heroes", "pets"] {
            if let Some(entries) = game_data.get(table) {
                for (name, rows) in entries {
                    if let Some(first) = rows.first() {
                        if first.get("DoesNotOpenCC").and_then(Json::opt_str) == Some("TRUE") {
                            does_not_open_cc.insert(name.clone(), true);
                        }
                    }
                }
            }
        }
        // Mirror game_unit_data aliases so lookups by display name hit in O(1).
        for (alias, canonical) in [
            ("Frostmite", "Icemite"),
            ("Firemite", "Firemite Spawn"),
            ("Ice Pup", "Ice Hound Pup"),
            ("Lavaloon", "GW Equipment Lavaloon"),
            ("Lavaloon Pup", "GW Equipment Lavaloon Pup"),
            ("Snake", "BK Equipment Snake"),
            ("Bat", "Spell Bat"),
            ("Henchman", "MP Equipment Henchman"),
            ("Spell Skeleton", "Spell Shielded Skeleton"),
            ("L.A.S.S.I", "LASSI"),
            ("Greedy Raven", "Crow"),
        ] {
            if does_not_open_cc.get(canonical).copied().unwrap_or(false) {
                does_not_open_cc.insert(alias.to_owned(), true);
            }
        }

        let warden_hero_weight = warden_weights_json
            .get("heroes")
            .and_then(|v| match v {
                Json::Num(n) => Some(*n),
                _ => None,
            })
            .unwrap_or(21.0);
        let warden_pet_weight = warden_weights_json
            .get("pets")
            .and_then(|v| match v {
                Json::Num(n) => Some(*n),
                _ => None,
            })
            .unwrap_or(3.0);
        let mut warden_weights = HashMap::default();
        if let Some(Json::Obj(entries)) = warden_weights_json.get("weights") {
            for (k, v) in entries {
                if let Json::Num(n) = v {
                    warden_weights.insert(k.clone(), *n);
                }
            }
        }

        let spell_row = |name: &str| -> Option<&Json> {
            game_data
                .get("spells")
                .and_then(|m| m.get(name))
                .and_then(|rows| rows.first())
        };
        let def_rage_row = spell_row("Spell Tower Rage");
        let def_rage_gap = def_rage_row
            .map(|r| game_int(r, "TimeBetweenHitsMS", 300) as f64 / 1000.0)
            .unwrap_or(0.3);
        let def_rage_boost_time = def_rage_row
            .map(|r| game_int(r, "BoostTimeMS", 1000) as f64 / 1000.0)
            .unwrap_or(1.0);
        let jump_boost_time = spell_row("Jump")
            .map(|r| game_int(r, "JumpBoostMS", 400) as f64 / 1000.0)
            .unwrap_or(0.4);

        let mut hero_patrol_radius = HashMap::default();
        let mut hero_alert_radius = HashMap::default();
        let mut hero_search_radius = HashMap::default();
        if let Some(heroes) = game_data.get("heroes") {
            for (name, rows) in heroes {
                if let Some(first) = rows.first() {
                    let patrol = game_int(first, "PatrolRadius", 0);
                    if patrol > 0 {
                        hero_patrol_radius.insert(name.clone(), patrol as f64 / 100.0);
                    }
                    let alert = game_int(first, "AlertRadius", 0);
                    if alert > 0 {
                        hero_alert_radius.insert(name.clone(), alert as f64 / 100.0);
                    }
                    let search = game_int(first, "MaxSearchRadiusForDefender", 0);
                    if search > 0 {
                        hero_search_radius.insert(name.clone(), search as f64 / 100.0);
                    }
                }
            }
        }
        // Fallback defaults from v18.200.9 heroes.csv if omitted from trimmed game_data.
        for (name, patrol, alert, search) in [
            ("Barbarian King", 3.0, 12.0, 10.0),
            ("Archer Queen", 3.0, 13.0, 10.0),
            ("Grand Warden", 2.0, 13.0, 10.0),
            ("Royal Champion", 3.0, 12.0, 10.0),
            ("Minion Prince", 3.0, 12.0, 10.0),
            ("Dragon Duke", 3.0, 12.0, 10.0),
        ] {
            hero_patrol_radius.entry(name.to_owned()).or_insert(patrol);
            hero_alert_radius.entry(name.to_owned()).or_insert(alert);
            hero_search_radius.entry(name.to_owned()).or_insert(search);
        }

        let hero_bell_range = stats
            .registry
            .get("Hero Bell")
            .and_then(|rec| rec.get("attrs"))
            .and_then(|attrs| attrs.get("range"))
            .and_then(|v| match v {
                Json::Num(n) => Some(*n),
                _ => None,
            })
            .unwrap_or(50.0);
        let mut hero_bell_levels = HashMap::default();
        if let Some(rec) = stats.registry.get("Hero Bell") {
            if let Some(Json::Arr(levels)) = rec.get("levels") {
                for entry in levels {
                    if let Some(Json::Num(lv)) = entry.get("level") {
                        let lvl = *lv as i64;
                        let key = Level::Int(lvl);
                        let dps = stats
                            .get("Hero Bell", &key, &["Hero DPS Boost"], Some(0.0))
                            .unwrap_or(0.0)
                            / 100.0;
                        let hp = stats
                            .get("Hero Bell", &key, &["Hero HP Boost"], Some(0.0))
                            .unwrap_or(0.0)
                            / 100.0;
                        hero_bell_levels.insert(lvl, (dps, hp));
                    }
                }
            }
        }

        let mut projectiles = HashMap::default();
        if let Some(entries) = game_data.get("projectiles") {
            for (name, rows) in entries {
                if let Some(row) = rows.first() {
                    let speed = game_int(row, "Speed", 0) as f64 / 100.0;
                    let start_offset = game_int(row, "StartOffset", 0) as f64 / 100.0;
                    let fixed_travel = game_int(row, "FixedTravelTime", 0) as f64 / 1000.0;
                    let damage_delay = game_int(row, "DamageDelay", 0) as f64 / 1000.0;
                    let max_bounce_distance = game_int(row, "MaxBounceDistance", 0) as f64 / 100.0;
                    let dont_track_target =
                        row.get("DontTrackTarget").and_then(Json::opt_str) == Some("TRUE");
                    projectiles.insert(
                        name.clone(),
                        ProjectileSpec {
                            speed,
                            start_offset,
                            fixed_travel,
                            damage_delay,
                            max_bounce_distance,
                            dont_track_target,
                        },
                    );
                }
            }
        }
        // Authoritative v18.200.9 projectiles.csv defaults for key defenses.
        for (name, spec) in [
            (
                "MonolithProjectileMin",
                ProjectileSpec {
                    speed: 22.0,
                    start_offset: 0.6,
                    fixed_travel: 0.0,
                    damage_delay: 0.0,
                    max_bounce_distance: 0.0,
                    dont_track_target: false,
                },
            ),
            (
                "MergedCannonProjectile",
                ProjectileSpec {
                    speed: 12.0,
                    start_offset: 2.0,
                    fixed_travel: 0.0,
                    damage_delay: 0.0,
                    max_bounce_distance: 3.5,
                    dont_track_target: false,
                },
            ),
            (
                "Fishing Hook",
                ProjectileSpec {
                    speed: 9.5,
                    start_offset: 0.5,
                    fixed_travel: 0.0,
                    damage_delay: 0.0,
                    max_bounce_distance: 0.0,
                    dont_track_target: false,
                },
            ),
            (
                "GatlingGunAmmo",
                ProjectileSpec {
                    speed: 20.0,
                    start_offset: 1.7,
                    fixed_travel: 0.0,
                    damage_delay: 0.0,
                    max_bounce_distance: 0.0,
                    dont_track_target: true,
                },
            ),
            (
                "Artillery Ammo1",
                ProjectileSpec {
                    speed: 5.0,
                    start_offset: 0.0,
                    fixed_travel: 5.0,
                    damage_delay: 0.58,
                    max_bounce_distance: 0.0,
                    dont_track_target: false,
                },
            ),
            (
                "RevengeTowerProjectile1",
                ProjectileSpec {
                    speed: 14.0,
                    start_offset: 1.35,
                    fixed_travel: 0.0,
                    damage_delay: 0.0,
                    max_bounce_distance: 4.5,
                    dont_track_target: false,
                },
            ),
            (
                "SuperWizardTowerProjectile",
                ProjectileSpec {
                    speed: 12.0,
                    start_offset: 0.4,
                    fixed_travel: 0.0,
                    damage_delay: 0.0,
                    max_bounce_distance: 0.0,
                    dont_track_target: false,
                },
            ),
            (
                "InfernoArtilleryProjectile",
                ProjectileSpec {
                    speed: 9.0,
                    start_offset: 0.5,
                    fixed_travel: 0.0,
                    damage_delay: 0.0,
                    max_bounce_distance: 0.0,
                    dont_track_target: false,
                },
            ),
        ] {
            projectiles.entry(name.to_owned()).or_insert(spec);
        }

        // TH13–TH16 Giga Inferno profiles (TH13–TH15 from wiki tables, TH16 from catalog setup).
        let th16_json = setup.get("giga_inferno").and_then(|g| g.get("16"));
        let th16_f = |k: &str, d: f64| -> f64 {
            th16_json
                .and_then(|o| o.get(k))
                .and_then(|v| match v {
                    Json::Num(n) => Some(*n),
                    _ => None,
                })
                .unwrap_or(d)
        };
        let giga_inferno = [
            // TH13: Giga Inferno (freeze/slowdown on death, no poison DPS)
            GigaInfernoProfile {
                dps: 220.0,
                targets: 4,
                range: 10.0,
                death: 700.0,
                death_radius: 4.0,
                poison_dps: 0.0,
                poison_time: 8.0,
                slow: 0.5,
            },
            // TH14: Giga Inferno (poison on death)
            GigaInfernoProfile {
                dps: 280.0,
                targets: 4,
                range: 10.0,
                death: 900.0,
                death_radius: 4.0,
                poison_dps: 180.0,
                poison_time: 12.0,
                slow: 0.5,
            },
            // TH15: Giga Inferno
            GigaInfernoProfile {
                dps: 300.0,
                targets: 4,
                range: 10.0,
                death: 1000.0,
                death_radius: 4.5,
                poison_dps: 180.0,
                poison_time: 12.0,
                slow: 0.5,
            },
            // TH16: Giga Inferno
            GigaInfernoProfile {
                dps: th16_f("dps", 300.0),
                targets: th16_f("targets", 4.0) as usize,
                range: th16_f("range", 10.0),
                death: th16_f("death", 1100.0),
                death_radius: th16_f("death_radius", 4.5),
                poison_dps: th16_f("poison_dps", 180.0),
                poison_time: th16_f("poison_time", 12.0),
                slow: th16_f("slow", 0.5),
            },
        ];

        Self {
            does_not_open_cc,
            warden_hero_weight,
            warden_pet_weight,
            warden_weights,
            def_rage_gap,
            def_rage_boost_time,
            jump_boost_time,
            hero_patrol_radius,
            hero_alert_radius,
            hero_search_radius,
            hero_bell_range,
            hero_bell_levels,
            projectiles,
            giga_inferno,
        }
    }

    #[inline]
    pub fn warden_weight(&self, name: &str, is_hero: bool, is_pet: bool) -> f64 {
        if is_hero {
            self.warden_hero_weight
        } else if is_pet {
            self.warden_pet_weight
        } else {
            self.warden_weights.get(name).copied().unwrap_or(0.0)
        }
    }

    #[inline]
    pub fn projectile(&self, name: &str) -> ProjectileSpec {
        self.projectiles
            .get(name)
            .copied()
            .expect("precompiled projectile spec")
    }

    #[inline]
    pub fn giga_inferno_for_th(&self, town_hall: i64) -> GigaInfernoProfile {
        let idx = (town_hall.clamp(13, 16) - 13) as usize;
        self.giga_inferno[idx]
    }
}

pub struct Catalog {
    pub stats: Stats,
    pub units: HashMap<String, CatalogUnit>,
    pub unit_numbers: HashMap<String, UnitNumbers>,
    integer_unit_numbers: HashMap<String, HashMap<i64, UnitNumbers>>,
    pub building_types: Vec<(String, BuildingType)>,
    pub trap_names: Vec<(String, String)>,
    pub trap_sizes: Vec<(String, usize)>,
    /// units.py _new_target_delays: seconds per unit, including summon aliases.
    pub new_target_delays: HashMap<String, f64>,
    /// specs.py _game_ranges: AttackRange tiles per unit.
    pub game_ranges: HashMap<String, f64>,
    /// heroes.py _spawn_pet: range_ck, falling back to specs.attack_range.
    pub pet_spawn_ranges: HashMap<String, f64>,
    /// specs.py:352-409: inherited game CSV rows, retaining per-entry level order.
    /// Includes buildings for defense.py projectile selection and geared Mortars.
    pub game_data: HashMap<String, HashMap<String, Vec<Json>>>,
    /// units.py warden_weights(): data/source/warden-weights.json as read.
    pub warden_weights: Json,
    /// spells.py:22: shared field-age/exposure ramp duration.
    pub poison_ramp: f64,
    pub world: usize,
    pub margin: f64,
    /// Static setup tables exported from the Python reference after each patch.
    pub setup: Json,
    /// Resolved Python helpers, including ClashKing/CSV ability overlays.
    pub resolved: Json,
    /// Precompiled zero-JSON combat tables populated once at load time.
    pub hot: HotCatalog,
}

impl Catalog {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text =
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let value = json::parse(&text).map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(Self::from_json(&value, &path.display().to_string()))
    }

    /// November 2026 inventory overlay for base search. Keep the pinned replay
    /// catalog unchanged for historical fixtures. https://cocwiki.com/buildings/squad-barracks
    pub fn add_squad_barracks(&mut self) {
        const NAME: &str = "Squad Barracks";
        if self.stats.registry.get(NAME).is_some() {
            return;
        }
        use crate::wire::{num, obj, string};
        let mut registry = self.stats.registry.clone();
        let Json::Obj(records) = &mut registry else {
            unreachable!()
        };
        let levels = (1..=12)
            .map(|level| {
                obj([
                    ("level", num(level as f64)),
                    ("required_townhall", num((level + 7) as f64)),
                    ("hitpoints", num((440 + 60 * level) as f64)),
                    ("dps", num(0.0)),
                ])
            })
            .collect();
        records.push((
            NAME.into(),
            obj([
                ("name", string(NAME)),
                ("kind", string("building")),
                ("attrs", Json::Obj(vec![])),
                ("levels", Json::Arr(levels)),
            ]),
        ));
        self.stats = Stats::new(registry);
        let mut building = self
            .building_types
            .iter()
            .find(|(key, _)| key == "dbarracks")
            .expect("Dark Barracks")
            .1
            .clone();
        building.key = "squad".into();
        building.name = NAME.into();
        self.building_types.push((building.key.clone(), building));
    }

    /// Load `catalog.json` and append verified TH19 offense levels (`required_town_hall = 19`)
    /// from `data/source/th19-offense-2026-12.json` (extracted from live `ClashKingAssets`).
    ///
    /// Existing TH16–TH18 level rows remain 100% untouched; TH19 levels activate ONLY when an
    /// attacker plan explicitly targets `town_hall = 19`.
    pub fn load_with_th19_offense(path: &Path, overlay_path: &Path) -> Result<Self, String> {
        let text =
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let mut value =
            json::parse(&text).map_err(|error| format!("{}: {error}", path.display()))?;
        if !overlay_path.is_file() {
            return Ok(Self::from_json(&value, &path.display().to_string()));
        }
        let ov_text = fs::read_to_string(overlay_path)
            .map_err(|error| format!("{}: {error}", overlay_path.display()))?;
        let ov = json::parse(&ov_text)
            .map_err(|error| format!("{}: {error}", overlay_path.display()))?;

        // A cloned wiki row can override the normalized requirement on lookup.
        fn normalize_upgrade(row: &mut Json, name: &str) {
            if let Json::Obj(fields) = row {
                if let Some((_, Json::Obj(wiki))) = fields.iter_mut().find(|(k, _)| k == "wiki") {
                    for (k, v) in wiki {
                        match k.as_str() {
                            "Town Hall Level Required" => *v = Json::Num(19.0),
                            "Laboratory Level Required" => *v = Json::Num(17.0),
                            "Hero Hall Level Required" => *v = Json::Num(13.0),
                            // https://cocwiki.com/spells/totem-spell
                            "Totem Hitpoints" if name == "Totem Spell" => *v = Json::Num(14000.0),
                            _ => {}
                        }
                    }
                }
            }
        }

        // Collect (name, new_level, hp, dps) entries from heroes & troops sections.
        let mut unit_upgrades: Vec<(String, i64, f64, f64)> = Vec::new();
        for section in ["heroes", "troops"] {
            if let Some(Json::Obj(entries)) = ov.get(section) {
                for (name, rec) in entries {
                    let lv = rec.get("level").and_then(Json::opt_f64).unwrap_or(0.0) as i64;
                    let hp = rec.get("hitpoints").and_then(Json::opt_f64).unwrap_or(0.0);
                    let dps = rec.get("dps").and_then(Json::opt_f64).unwrap_or(0.0);
                    if lv > 0 && hp > 0.0 {
                        unit_upgrades.push((name.clone(), lv, hp, dps));
                    }
                }
            }
        }
        let mut spell_upgrades: Vec<(String, i64, f64)> = Vec::new();
        if let Some(Json::Obj(entries)) = ov.get("spells") {
            for (name, rec) in entries {
                let lv = rec.get("level").and_then(Json::opt_f64).unwrap_or(0.0) as i64;
                let dmg = rec.get("damage").and_then(Json::opt_f64).unwrap_or(0.0);
                if lv > 0 {
                    spell_upgrades.push((name.clone(), lv, dmg));
                }
            }
        }

        // 1. Append TH19 rows into `registry[name]["levels"]` (cloning TH18 max row & updating stats).
        let mut prev_unit_levels: Vec<(String, i64, i64, f64, f64)> = Vec::new();
        let mut prev_spell_levels: Vec<(String, i64, i64)> = Vec::new();
        if let Json::Obj(ref mut root_map) = value {
            if let Some((_, Json::Obj(ref mut registry))) =
                root_map.iter_mut().find(|(k, _)| k == "registry")
            {
                // Production caps for compiling TH19 armies before planning.
                // https://supercell.com/en/games/clashofclans/blog/release-notes/the-clash-of-titans-update-is-rolling-out/
                for (name, level, caps) in [
                    ("Laboratory", 17, vec![]),
                    ("Hero Hall", 13, vec![("Hero Slots", 4)]),
                    (
                        "Clan Castle",
                        15,
                        vec![
                            ("Troop Capacity", 60),
                            ("Spell Capacity", 4),
                            ("Laboratory Level Cap", 17),
                        ],
                    ),
                ] {
                    let Some((_, Json::Obj(record))) = registry.iter_mut().find(|(k, _)| k == name)
                    else {
                        return Err(format!("missing {name}"));
                    };
                    let Some((_, Json::Arr(levels))) =
                        record.iter_mut().find(|(k, _)| k == "levels")
                    else {
                        return Err(format!("missing levels for {name}"));
                    };
                    if !levels.iter().any(|row| row.at("level").i64() == level) {
                        let mut row = vec![
                            ("level".into(), Json::Num(level as f64)),
                            ("required_townhall".into(), Json::Num(19.0)),
                        ];
                        row.extend(
                            caps.into_iter()
                                .map(|(k, v)| (k.into(), Json::Num(v as f64))),
                        );
                        levels.push(Json::Obj(row));
                    }
                }
                for (name, new_lv, hp, dps) in &unit_upgrades {
                    if let Some((_, Json::Obj(ref mut rec))) =
                        registry.iter_mut().find(|(k, _)| k == name)
                    {
                        if let Some((_, Json::Arr(ref mut levels))) =
                            rec.iter_mut().find(|(k, _)| k == "levels")
                        {
                            let already = levels.iter().any(|e| {
                                e.get("level").and_then(Json::opt_f64) == Some(*new_lv as f64)
                            });
                            if !already {
                                if let Some(last) = levels.last().cloned() {
                                    let old_lv =
                                        last.get("level").and_then(Json::opt_f64).unwrap_or(0.0)
                                            as i64;
                                    let mut next = last;
                                    if let Json::Obj(ref mut m) = next {
                                        for (k, v) in m.iter_mut() {
                                            match k.as_str() {
                                                "level" => *v = Json::Num(*new_lv as f64),
                                                "hitpoints" | "hp" => *v = Json::Num(*hp),
                                                "dps" | "damage_per_second" => {
                                                    *v = Json::Num(dps.abs());
                                                }
                                                "required_townhall"
                                                | "town_hall_level_required" => {
                                                    *v = Json::Num(19.0);
                                                }
                                                _ => {}
                                            }
                                        }
                                        if !m.iter().any(|(k, _)| k == "required_townhall") {
                                            m.push((
                                                "required_townhall".to_owned(),
                                                Json::Num(19.0),
                                            ));
                                        }
                                    }
                                    normalize_upgrade(&mut next, name);
                                    levels.push(next);
                                    prev_unit_levels.push((
                                        name.clone(),
                                        old_lv,
                                        *new_lv,
                                        *hp,
                                        dps.abs(),
                                    ));
                                }
                            }
                        }
                    }
                }
                for (name, new_lv, dmg) in &spell_upgrades {
                    if let Some((_, Json::Obj(ref mut rec))) =
                        registry.iter_mut().find(|(k, _)| k == name)
                    {
                        if let Some((_, Json::Arr(ref mut levels))) =
                            rec.iter_mut().find(|(k, _)| k == "levels")
                        {
                            let already = levels.iter().any(|e| {
                                e.get("level").and_then(Json::opt_f64) == Some(*new_lv as f64)
                            });
                            if !already {
                                if let Some(last) = levels.last().cloned() {
                                    let old_lv =
                                        last.get("level").and_then(Json::opt_f64).unwrap_or(0.0)
                                            as i64;
                                    let mut next = last;
                                    if let Json::Obj(ref mut m) = next {
                                        for (k, v) in m.iter_mut() {
                                            match k.as_str() {
                                                "level" => *v = Json::Num(*new_lv as f64),
                                                "damage" | "total_damage" if *dmg != 0.0 => {
                                                    *v = Json::Num(dmg.abs());
                                                }
                                                "required_townhall"
                                                | "town_hall_level_required" => {
                                                    *v = Json::Num(19.0);
                                                }
                                                _ => {}
                                            }
                                        }
                                        if !m.iter().any(|(k, _)| k == "required_townhall") {
                                            m.push((
                                                "required_townhall".to_owned(),
                                                Json::Num(19.0),
                                            ));
                                        }
                                    }
                                    normalize_upgrade(&mut next, name);
                                    levels.push(next);
                                    prev_spell_levels.push((name.clone(), old_lv, *new_lv));
                                }
                            }
                        }
                    }
                }
            }

            // 2. Append matching `"Name|NewLevel"` entries into `unit_numbers` with exact TH19 HP/DPS.
            if let Some((_, Json::Obj(ref mut unit_nums))) =
                root_map.iter_mut().find(|(k, _)| k == "unit_numbers")
            {
                for (name, old_lv, new_lv, hp, dps) in &prev_unit_levels {
                    let old_key = format!("{name}|{old_lv}");
                    let new_key = format!("{name}|{new_lv}");
                    if unit_nums.iter().any(|(k, _)| k == &new_key) {
                        continue;
                    }
                    if let Some((_, mut cloned)) =
                        unit_nums.iter().find(|(k, _)| k == &old_key).cloned()
                    {
                        if let Json::Obj(ref mut m) = cloned {
                            let old_dps = m
                                .iter()
                                .find(|(k, _)| k == "dps")
                                .and_then(|(_, v)| v.opt_f64())
                                .unwrap_or(0.0);
                            let ratio = if old_dps > 0.0 && *dps > 0.0 {
                                *dps / old_dps
                            } else {
                                1.0
                            };
                            for (k, v) in m.iter_mut() {
                                match k.as_str() {
                                    "hp" => *v = Json::Num(*hp),
                                    "dps" if *dps > 0.0 => *v = Json::Num(*dps),
                                    "dmg" if *dps > 0.0 => {
                                        if let Some(dpa) = v.opt_f64() {
                                            *v = Json::Num(dpa * ratio);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        unit_nums.push((new_key, cloned));
                    }
                }
                // Also upgrade summoned child units & upgraded spell entities in `unit_numbers`
                // so TH19 troops/spells that spawn children (e.g. Meteor Golem -> Meteormite|4,
                // Ruin Witch -> Ruin Knight|5, Super Yeti -> Electromite|9, Totem Spell|5, Bat|9)
                // resolve cleanly with proportionally scaled HP/DPS!
                const CHILD_SUMMONS: &[(&str, &str)] = &[
                    ("Meteor Golem", "Meteormite"),
                    ("Ruin Witch", "Ruin Knight"),
                    ("Super Yeti", "Electromite"),
                    ("Yeti", "Yetimite"),
                    ("Lava Hound", "Lava Pup"),
                    ("Ice Hound", "Ice Pup"),
                    ("Golem", "Golemite"),
                    ("Druid", "Bear"),
                    ("Super Witch", "Big Boy"),
                    ("Witch", "Skeleton"),
                    ("Super Hog Rider", "Super Hog"),
                    ("Super Hog Rider", "Super Rider"),
                ];
                for &(parent, child) in CHILD_SUMMONS {
                    if let Some((_, old_lv, new_lv, new_hp, new_dps)) =
                        prev_unit_levels.iter().find(|(n, _, _, _, _)| n == parent)
                    {
                        let p_old_key = format!("{parent}|{old_lv}");
                        let (hp_ratio, dps_ratio) = unit_nums
                            .iter()
                            .find(|(k, _)| k == &p_old_key)
                            .map(|(_, v)| {
                                let ohp = v.get("hp").and_then(Json::opt_f64).unwrap_or(0.0);
                                let odps = v.get("dps").and_then(Json::opt_f64).unwrap_or(0.0);
                                (
                                    if ohp > 0.0 && *new_hp > 0.0 {
                                        *new_hp / ohp
                                    } else {
                                        1.0
                                    },
                                    if odps > 0.0 && *new_dps > 0.0 {
                                        *new_dps / odps
                                    } else {
                                        1.0
                                    },
                                )
                            })
                            .unwrap_or((1.0, 1.0));
                        let c_old_key = format!("{child}|{old_lv}");
                        let c_new_key = format!("{child}|{new_lv}");
                        if !unit_nums.iter().any(|(k, _)| k == &c_new_key) {
                            if let Some((_, mut cloned)) =
                                unit_nums.iter().find(|(k, _)| k == &c_old_key).cloned()
                            {
                                if let Json::Obj(ref mut m) = cloned {
                                    for (k, v) in m.iter_mut() {
                                        if let Some(num) = v.opt_f64() {
                                            match k.as_str() {
                                                "hp" => *v = Json::Num(num * hp_ratio),
                                                "dps" | "dmg" => *v = Json::Num(num * dps_ratio),
                                                _ => {}
                                            }
                                        }
                                    }
                                }
                                unit_nums.push((c_new_key, cloned));
                            }
                        }
                    }
                }
                for (sname, old_lv, new_lv) in &prev_spell_levels {
                    for entity_name in [
                        sname.as_str(),
                        if sname == "Bat Spell" { "Bat" } else { "" },
                    ] {
                        if entity_name.is_empty() {
                            continue;
                        }
                        let old_key = format!("{entity_name}|{old_lv}");
                        let new_key = format!("{entity_name}|{new_lv}");
                        if !unit_nums.iter().any(|(k, _)| k == &new_key) {
                            if let Some((_, cloned)) =
                                unit_nums.iter().find(|(k, _)| k == &old_key).cloned()
                            {
                                unit_nums.push((new_key, cloned));
                            }
                        }
                    }
                }
            }

            // 3. Clone `"Spell|OldLv"` -> `"Spell|NewLv"` inside `resolved.{spell_radii,zap_radii}`
            //    so TH19 spell levels (e.g. Totem Spell|5, Lightning Spell|14) resolve cleanly.
            if let Some((_, Json::Obj(ref mut resolved))) =
                root_map.iter_mut().find(|(k, _)| k == "resolved")
            {
                for table_name in ["spell_radii", "zap_radii"] {
                    if let Some((_, Json::Obj(ref mut tbl))) =
                        resolved.iter_mut().find(|(k, _)| k == table_name)
                    {
                        for (name, old_lv, new_lv) in &prev_spell_levels {
                            let old_key = format!("{name}|{old_lv}");
                            let new_key = format!("{name}|{new_lv}");
                            if tbl.iter().any(|(k, _)| k == &new_key) {
                                continue;
                            }
                            if let Some((_, val)) = tbl.iter().find(|(k, _)| k == &old_key).cloned()
                            {
                                tbl.push((new_key, val));
                            }
                        }
                    }
                }
            }
        }

        Ok(Self::from_json(&value, &path.display().to_string()))
    }

    pub fn from_json(value: &Json, path: &str) -> Self {
        let n = Node::new(value, path);
        n.keys(&[
            "note",
            "registry",
            "units",
            "unit_numbers",
            "building_types",
            "trap_names",
            "trap_sizes",
            "new_target_delays",
            "warden_weights",
            "poison_ramp",
            "game_ranges",
            "pet_spawn_ranges",
            "game_data",
            "world",
            "margin",
            "setup",
            "resolved",
        ]);
        n.field("note").string();
        let stats = Stats::new(n.field("registry").value.clone());
        let units = n
            .field("units")
            .object()
            .into_iter()
            .map(|(name, node)| {
                node.keys(&["spec", "summon_spec"]);
                let unit = CatalogUnit {
                    spec: Arc::new(UnitSpec::load(node.field("spec"))),
                    summon_spec: Arc::new(UnitSpec::load(node.field("summon_spec"))),
                };
                (name, unit)
            })
            .collect();
        let unit_numbers: HashMap<String, UnitNumbers> = n
            .field("unit_numbers")
            .object()
            .into_iter()
            .map(|(name, node)| (name, UnitNumbers::load(node)))
            .collect();
        let mut integer_unit_numbers: HashMap<String, HashMap<i64, UnitNumbers>> =
            HashMap::default();
        for (key, &numbers) in &unit_numbers {
            let Some((name, text)) = key.rsplit_once('|') else {
                continue;
            };
            if let Ok(level) = text.parse::<i64>() {
                if level.to_string() == text {
                    integer_unit_numbers
                        .entry(name.to_owned())
                        .or_default()
                        .insert(level, numbers);
                }
            }
        }
        let building_types = n
            .field("building_types")
            .object()
            .into_iter()
            .map(|(key, node)| {
                node.require_type("BuildingType");
                node.keys(&[
                    "key",
                    "name",
                    "size",
                    "count",
                    "kind",
                    "counted",
                    "weapon_key",
                ]);
                let item = BuildingType {
                    key: node.field("key").string(),
                    name: node.field("name").string(),
                    size: node.field("size").usize(),
                    count: node.field("count").usize(),
                    kind: node.field("kind").string().into(),
                    counted: node.field("counted").boolean(),
                    weapon_key: node.field("weapon_key").optional_string(),
                };
                (key, item)
            })
            .collect();
        let trap_names = n
            .field("trap_names")
            .object()
            .into_iter()
            .map(|(key, node)| (key, node.string()))
            .collect();
        let trap_sizes = n
            .field("trap_sizes")
            .object()
            .into_iter()
            .map(|(key, node)| (key, node.usize()))
            .collect();
        let number_map = |field: &str| -> HashMap<String, f64> {
            n.field(field)
                .object()
                .into_iter()
                .map(|(k, v)| (k, v.number()))
                .collect()
        };
        let game_data: HashMap<String, HashMap<String, Vec<Json>>> = n
            .field("game_data")
            .object()
            .into_iter()
            .map(|(table, entries)| {
                let entries = entries
                    .object()
                    .into_iter()
                    .map(|(name, rows)| {
                        let rows = rows
                            .array()
                            .into_iter()
                            .map(|row| row.value.clone())
                            .collect();
                        (name, rows)
                    })
                    .collect();
                (table, entries)
            })
            .collect();
        let warden_weights = n.field("warden_weights").value.clone();
        let setup = n.optional("setup").map_or(Json::Null, |v| v.value.clone());
        let hot = HotCatalog::build(&stats, &game_data, &warden_weights, &setup);
        Self {
            stats,
            units,
            unit_numbers,
            integer_unit_numbers,
            building_types,
            trap_names,
            trap_sizes,
            new_target_delays: number_map("new_target_delays"),
            game_ranges: number_map("game_ranges"),
            pet_spawn_ranges: number_map("pet_spawn_ranges"),
            game_data,
            warden_weights,
            poison_ramp: n.field("poison_ramp").number(),
            world: n.field("world").usize(),
            margin: n.field("margin").number(),
            setup,
            resolved: n.field("resolved").value.clone(),
            hot,
        }
    }

    // specs.py:352-386: absent entries are empty; requested levels clamp to rows.
    pub fn game_data(&self, table: &str, name: &str, level: Option<&Level>) -> &Json {
        static EMPTY: Json = Json::Null;
        let Some(rows) = self
            .game_data
            .get(table)
            .and_then(|entries| entries.get(name))
        else {
            return &EMPTY;
        };
        if rows.is_empty() {
            return &EMPTY;
        }
        let level = match level {
            None | Some(Level::Int(0)) => 1,
            Some(Level::Int(level)) => *level,
            Some(Level::Text(text)) => text.trim().parse::<i64>().expect("integer game-data level"),
        };
        &rows[(level.max(1) as usize).min(rows.len()) - 1]
    }

    // specs.py:389-409: aliases precede characters, heroes, then pets lookup.
    pub fn game_unit_data(&self, name: &str, level: Option<&Level>) -> &Json {
        let name = match name {
            "Frostmite" => "Icemite",
            "Firemite" => "Firemite Spawn",
            "Ice Pup" => "Ice Hound Pup",
            "Lavaloon" => "GW Equipment Lavaloon",
            "Lavaloon Pup" => "GW Equipment Lavaloon Pup",
            "Snake" => "BK Equipment Snake",
            "Bat" => "Spell Bat",
            "Henchman" => "MP Equipment Henchman",
            "Spell Skeleton" => "Spell Shielded Skeleton",
            "L.A.S.S.I" => "LASSI",
            "Greedy Raven" => "Crow",
            other => other,
        };
        for table in ["characters", "heroes", "pets"] {
            let row = self.game_data(table, name, level);
            if !row.is_null() {
                return row;
            }
        }
        &Json::Null
    }

    // stats.py:192,230-231: rust_export.py exports balance-adjusted unit totals.
    pub fn numbers(&self, name: &str, level: &Level) -> &UnitNumbers {
        if let Level::Int(level) = level {
            if let Some(numbers) = self
                .integer_unit_numbers
                .get(name)
                .and_then(|levels| levels.get(level))
            {
                return numbers;
            }
        }
        let key = format!("{name}|{level}");
        self.unit_numbers
            .get(&key)
            .unwrap_or_else(|| panic!("catalog.unit_numbers[{key:?}]: missing unit numbers"))
    }

    // heroes.py:_ability_data, resolved by Python with explicit ability levels.
    pub fn equipment_ability(&self, name: &str, level: &Level) -> &Json {
        self.resolved
            .at("equipment_abilities")
            .at(&format!("{name}|{level}"))
    }

    pub fn unit(&self, name: &str) -> &CatalogUnit {
        self.units
            .get(name)
            .unwrap_or_else(|| panic!("catalog.units[{name:?}]: missing unit spec"))
    }
}

impl UnitSpec {
    // spells.py:1163 and specs.py:19-48: a dynamically constructed UnitSpec.
    pub fn totem() -> Self {
        Self {
            name: "Totem".to_owned(),
            prefer: Tag::None,
            walls: Tag::Fly,
            attack: Tag::Single,
            splash: 0.0,
            splash_ground_only: false,
            chain: 0,
            chain_range: 3.0,
            chain_decay: 0.8,
            chain_from_primary: false,
            bounces: 0,
            bounce_gap: 3.0,
            pierce: 0.0,
            vs_walls: 1.0,
            vs_resources: 1.0,
            vs_defenses: 1.0,
            vs_heroes: 1.0,
            vs_buildings: 1.0,
            engages_units: true,
            death_damage: None,
            death_radius: 0.0,
            death_delay: 0.0,
            death_freeze: None,
            death_freeze_radius: 0.0,
            death_spawn: Vec::new(),
            special: Specials::default(),
            heal_air: false,
            flying_override: None,
            notes: String::new(),
        }
    }
}

#[cfg(test)]
mod th19_overlay_tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn th19_offense_overlay_loads_heroes_troops_and_spell_radii() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let cat_path = root.join("data/generated/catalog.json");
        let overlay_path = root.join("data/source/th19-offense-2026-12.json");
        let cat = Catalog::load_with_th19_offense(&cat_path, &overlay_path)
            .expect("load catalog with TH19 offense overlay");

        assert_eq!(cat.stats.max_level("Barbarian King", 19), Some(115));
        assert_eq!(cat.stats.max_level("Archer Queen", 19), Some(115));
        assert_eq!(cat.stats.max_level("Dragon", 18), Some(13));
        assert_eq!(
            cat.stats.required_town_hall("Dragon", &Level::Int(14)),
            19.0
        );
        let dragon = cat.numbers("Dragon", &Level::Int(14));
        assert!((dragon.dmg - 450.0 * dragon.interval).abs() < 1e-6);
        assert_eq!(
            cat.stats
                .get("Totem Spell", &Level::Int(5), &["Totem Hitpoints"], None),
            Some(14000.0)
        );
        assert_eq!(cat.stats.max_level("Dragon", 19), Some(14));
        assert_eq!(cat.stats.max_level("Thrower", 19), Some(5));
        assert_eq!(cat.stats.max_level("Totem Spell", 19), Some(5));
        assert!(cat.numbers("Dragon", &Level::Int(14)).hp > 5000.0);
        assert!(
            cat.resolved
                .at("spell_radii")
                .get("Totem Spell|5")
                .is_some(),
            "TH19 Totem Spell|5 radius must be populated in resolved.spell_radii"
        );
    }
}
