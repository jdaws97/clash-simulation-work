//! TH17 compartment generation, optional legacy templates, and defense settings.
//! Old procedural genomes implicitly used the opening mask as partition salt.
use clash_layout::model::Mode;

use crate::Rng64;

pub const VILLAGE: i32 = 44;
pub const WALL_BUDGET_TH17: usize = 325;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ArchStyle {
    Procedural,
    AsymmetricDiamond,
    DoubleIslandChannel,
    TeaserBox,
    OffsetLabyrinth,
    AntiDipFortress,
    SplitTwinRage,
    DiamondMoat,
    HollowRingDonut,
    AsymmetricAntiTwoBox,
    AntiTotemSpread,
}

impl ArchStyle {
    pub const ALL: [Self; 11] = [
        Self::Procedural,
        Self::AsymmetricDiamond,
        Self::DoubleIslandChannel,
        Self::TeaserBox,
        Self::OffsetLabyrinth,
        Self::AntiDipFortress,
        Self::SplitTwinRage,
        Self::DiamondMoat,
        Self::HollowRingDonut,
        Self::AsymmetricAntiTwoBox,
        Self::AntiTotemSpread,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Self::Procedural => "procedural",
            Self::AsymmetricDiamond => "asymmetric-diamond",
            Self::DoubleIslandChannel => "double-island-channel",
            Self::TeaserBox => "teaser-box",
            Self::OffsetLabyrinth => "offset-labyrinth",
            Self::AntiDipFortress => "anti-dip-fortress",
            Self::SplitTwinRage => "split-twin-rage",
            Self::DiamondMoat => "diamond-moat",
            Self::HollowRingDonut => "hollow-ring-donut",
            Self::AsymmetricAntiTwoBox => "asymmetric-anti2-box",
            Self::AntiTotemSpread => "anti-totem-spread",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Procedural => "Procedural compartments",
            Self::AsymmetricDiamond => "Asymmetric Diamond",
            Self::DoubleIslandChannel => "Double-Island Channel",
            Self::TeaserBox => "Teaser Pro Box",
            Self::OffsetLabyrinth => "Offset C-Labyrinth",
            Self::AntiDipFortress => "Anti-Dip Fortress",
            Self::SplitTwinRage => "Split Twin-Rage Fortress",
            Self::DiamondMoat => "Pro 45° Diamond Moat",
            Self::HollowRingDonut => "Anti-Totem Hollow Ring Donut",
            Self::AsymmetricAntiTwoBox => "Asymmetric Anti-2 Box",
            Self::AntiTotemSpread => "Anti-Totem Wide Spread",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "procedural" => Some(Self::Procedural),
            "asymmetric-diamond" | "diamond" => Some(Self::AsymmetricDiamond),
            "double-island-channel" | "island" | "double-island" => Some(Self::DoubleIslandChannel),
            "teaser-box" | "box" | "teaser" => Some(Self::TeaserBox),
            "offset-labyrinth" | "labyrinth" | "channel" => Some(Self::OffsetLabyrinth),
            "anti-dip-fortress" | "fortress" | "antidip" => Some(Self::AntiDipFortress),
            "split-twin-rage" | "twin-rage" | "split-rage" => Some(Self::SplitTwinRage),
            "diamond-moat" | "esports-diamond" | "moat-diamond" => Some(Self::DiamondMoat),
            "hollow-ring-donut" | "ring-donut" | "donut" | "ring" => Some(Self::HollowRingDonut),
            "asymmetric-anti2-box" | "anti2-box" | "anti2" | "offset-box" => {
                Some(Self::AsymmetricAntiTwoBox)
            }
            "anti-totem-spread" | "totem-spread" | "spread" => Some(Self::AntiTotemSpread),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpellTowerPair {
    InvisRage,
    InvisPoison,
    RagePoison,
    DoubleInvis,
    DoubleRage,
    DoublePoison,
    RageEq,
    EqRage,
    PoisonEq,
    EqPoison,
    InvisEq,
    EqInvis,
    // Append only. Serialized genomes store the index in ALL.
    RageInvis,
    PoisonInvis,
    PoisonRage,
    DoubleEq,
}

impl SpellTowerPair {
    pub const ALL: [Self; 16] = [
        Self::InvisRage,
        Self::InvisPoison,
        Self::RagePoison,
        Self::DoubleInvis,
        Self::DoubleRage,
        Self::DoublePoison,
        Self::RageEq,
        Self::EqRage,
        Self::PoisonEq,
        Self::EqPoison,
        Self::InvisEq,
        Self::EqInvis,
        Self::RageInvis,
        Self::PoisonInvis,
        Self::PoisonRage,
        Self::DoubleEq,
    ];

    pub const NO_EQ: [Self; 9] = [
        Self::InvisRage,
        Self::InvisPoison,
        Self::RagePoison,
        Self::DoubleInvis,
        Self::DoubleRage,
        Self::DoublePoison,
        Self::RageInvis,
        Self::PoisonInvis,
        Self::PoisonRage,
    ];

    pub fn pick(allow_eq: bool, rng: &mut Rng64) -> Self {
        if allow_eq {
            Self::ALL[rng.next_usize(Self::ALL.len())]
        } else {
            Self::NO_EQ[rng.next_usize(Self::NO_EQ.len())]
        }
    }

    pub fn uses_eq(self) -> bool {
        matches!(
            self,
            Self::RageEq
                | Self::EqRage
                | Self::PoisonEq
                | Self::EqPoison
                | Self::InvisEq
                | Self::EqInvis
                | Self::DoubleEq
        )
    }

    pub fn modes(self) -> [Mode; 2] {
        match self {
            Self::InvisRage => [Mode::Invis, Mode::Rage],
            Self::InvisPoison => [Mode::Invis, Mode::Poison],
            Self::RagePoison => [Mode::Rage, Mode::Poison],
            Self::DoubleInvis => [Mode::Invis, Mode::Invis],
            Self::DoubleRage => [Mode::Rage, Mode::Rage],
            Self::DoublePoison => [Mode::Poison, Mode::Poison],
            Self::RageEq => [Mode::Rage, Mode::Eq],
            Self::EqRage => [Mode::Eq, Mode::Rage],
            Self::PoisonEq => [Mode::Poison, Mode::Eq],
            Self::EqPoison => [Mode::Eq, Mode::Poison],
            Self::InvisEq => [Mode::Invis, Mode::Eq],
            Self::EqInvis => [Mode::Eq, Mode::Invis],
            Self::RageInvis => [Mode::Rage, Mode::Invis],
            Self::PoisonInvis => [Mode::Poison, Mode::Invis],
            Self::PoisonRage => [Mode::Poison, Mode::Rage],
            Self::DoubleEq => [Mode::Eq, Mode::Eq],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CcPreset {
    /// 3x Ice Golem + 1x Headhunter + 4x Archer (55 space) — stall king vs RR/Throwers/Heroes
    TripleIceGolemHh,
    /// 2x Ice Golem + 1x Furnace + 1x Headhunter + 1x Archer (55 space) — anti-hero + splash
    DualIceFurnace,
    /// 1x Ice Golem + 2x Super Minion + 2x Headhunter + 4x Archer (55 space) — anti-air/QC
    IceSuperMinionHh,
    /// 2x Ice Golem + 2x Rocket Balloon + 1x Headhunter + 3x Archer (55 space) — anti-RC/Smash
    IceRocketLoonHh,
    /// 1x Lava Hound + 2x Headhunter + 1x Balloon + 8x Archer (55 space) — anti-QC/air stall
    HoundHeadhunter,
    /// 2x Furnace + 1x Ice Golem + 4x Archer (55 space) — heavy area denial
    DoubleFurnaceIce,
    /// 1x Super Dragon + 1x Ice Golem (55 space) — lethal anti-Dragon/Thrower burst + freeze
    SuperDragonIce,
    /// 1x Lava Hound + 1x Witch + 2x Headhunter + 1x Archer (55 space) — proven TH18 Totem Dragon breaker!
    HoundWitchHh,
    /// 2x Witch + 2x Headhunter + 19x Archer (55 space) — long-duration air/hero stall swarm!
    DoubleWitchHhArch,
    /// 2x Witch + 1x Ice Golem + 16x Archer (55 space) — elite anti-dip ground+air hybrid stall!
    DoubleWitchIgArch,
    /// 3x Super Minion + 2x Headhunter + 7x Archer (55 space) — lethal 9.75t anti-Totem Dragon / Blimp burst!
    TripleSuperMinionHh,
    /// 2x Super Minion + 1x Dragon + 1x Headhunter + 5x Archer (55 space) — ranged anti-air + Dragon splash!
    SuperMinionDragonHh,
}

impl CcPreset {
    pub const ALL: [Self; 12] = [
        Self::TripleIceGolemHh,
        Self::DualIceFurnace,
        Self::IceSuperMinionHh,
        Self::IceRocketLoonHh,
        Self::HoundHeadhunter,
        Self::DoubleFurnaceIce,
        Self::SuperDragonIce,
        Self::HoundWitchHh,
        Self::DoubleWitchHhArch,
        Self::DoubleWitchIgArch,
        Self::TripleSuperMinionHh,
        Self::SuperMinionDragonHh,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::TripleIceGolemHh => "3x Ice Golem + HH + 4x Arch",
            Self::DualIceFurnace => "2x Ice Golem + Furnace + HH + Arch",
            Self::IceSuperMinionHh => "Ice Golem + 2x Super Minion + 2x HH + 4x Arch",
            Self::IceRocketLoonHh => "2x Ice Golem + 2x Rocket Loon + HH + 3x Arch",
            Self::HoundHeadhunter => "Lava Hound + 2x HH + Loon + 8x Arch",
            Self::DoubleFurnaceIce => "2x Furnace + Ice Golem + 4x Arch",
            Self::SuperDragonIce => "Super Dragon + Ice Golem",
            Self::HoundWitchHh => "Lava Hound + Witch + 2x HH + Arch",
            Self::DoubleWitchHhArch => "2x Witch + 2x HH + 19x Arch",
            Self::DoubleWitchIgArch => "2x Witch + Ice Golem + 16x Arch",
            Self::TripleSuperMinionHh => "3x Super Minion + 2x HH + 7x Arch",
            Self::SuperMinionDragonHh => "2x Super Minion + Dragon + HH + 5x Arch",
        }
    }

    pub fn troops(self) -> Vec<(String, u32)> {
        match self {
            Self::TripleIceGolemHh => vec![
                ("Ice Golem".into(), 3),
                ("Headhunter".into(), 1),
                ("Archer".into(), 4),
            ],
            Self::DualIceFurnace => vec![
                ("Ice Golem".into(), 2),
                ("Furnace".into(), 1),
                ("Headhunter".into(), 1),
                ("Archer".into(), 1),
            ],
            Self::IceSuperMinionHh => vec![
                ("Ice Golem".into(), 1),
                ("Super Minion".into(), 2),
                ("Headhunter".into(), 2),
                ("Archer".into(), 4),
            ],
            Self::IceRocketLoonHh => vec![
                ("Ice Golem".into(), 2),
                ("Rocket Balloon".into(), 2),
                ("Headhunter".into(), 1),
                ("Archer".into(), 3),
            ],
            Self::HoundHeadhunter => vec![
                ("Lava Hound".into(), 1),
                ("Headhunter".into(), 2),
                ("Balloon".into(), 1),
                ("Archer".into(), 8),
            ],
            Self::DoubleFurnaceIce => vec![
                ("Furnace".into(), 2),
                ("Ice Golem".into(), 1),
                ("Archer".into(), 4),
            ],
            Self::SuperDragonIce => vec![("Super Dragon".into(), 1), ("Ice Golem".into(), 1)],
            Self::HoundWitchHh => vec![
                ("Lava Hound".into(), 1),
                ("Witch".into(), 1),
                ("Headhunter".into(), 2),
                ("Archer".into(), 1),
            ],
            Self::DoubleWitchHhArch => vec![
                ("Witch".into(), 2),
                ("Headhunter".into(), 2),
                ("Archer".into(), 19),
            ],
            Self::DoubleWitchIgArch => vec![
                ("Witch".into(), 2),
                ("Ice Golem".into(), 1),
                ("Archer".into(), 16),
            ],
            Self::TripleSuperMinionHh => vec![
                ("Super Minion".into(), 3),
                ("Headhunter".into(), 2),
                ("Archer".into(), 7),
            ],
            Self::SuperMinionDragonHh => vec![
                ("Super Minion".into(), 2),
                ("Dragon".into(), 1),
                ("Headhunter".into(), 1),
                ("Archer".into(), 5),
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HeroQuartet {
    AqBkMpRc,
    AqBkMpDd,
    AqMpRcDd,
    BkMpRcDd,
}

impl HeroQuartet {
    pub const ALL: [Self; 4] = [
        Self::AqBkMpRc,
        Self::AqBkMpDd,
        Self::AqMpRcDd,
        Self::BkMpRcDd,
    ];

    pub fn names(self) -> [String; 4] {
        match self {
            Self::AqBkMpRc => [
                "Archer Queen".into(),
                "Barbarian King".into(),
                "Minion Prince".into(),
                "Royal Champion".into(),
            ],
            Self::AqBkMpDd => [
                "Archer Queen".into(),
                "Barbarian King".into(),
                "Minion Prince".into(),
                "Dragon Duke".into(),
            ],
            Self::AqMpRcDd => [
                "Archer Queen".into(),
                "Minion Prince".into(),
                "Royal Champion".into(),
                "Dragon Duke".into(),
            ],
            Self::BkMpRcDd => [
                "Barbarian King".into(),
                "Minion Prince".into(),
                "Royal Champion".into(),
                "Dragon Duke".into(),
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CraftingChoice {
    None,
    Hunter,
    Candle,
    Cake,
}

impl CraftingChoice {
    pub fn mode(self) -> Option<Mode> {
        match self {
            Self::None => None,
            Self::Hunter => Some(Mode::Hunter),
            Self::Candle => Some(Mode::Candle),
            Self::Cake => Some(Mode::Cake),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrapStrategy {
    /// Balanced anti-RR / anti-Dragon / anti-RC war traps
    BalancedWar,
    /// Heavy anti-air (Blimp Tornado bait + split Air Bombs + Healer/Dragon SAMs)
    AntiAirBlimp,
    /// Heavy anti-ground smash (Giga+Tornado ground killbox, staggered GBs, WB Small Bombs)
    AntiGroundSmash,
    /// Baited TH-side Tesla farm + Giga/Tornado ambush to punish obvious TH entries
    BaitedThAmbush,
}

impl TrapStrategy {
    pub const ALL: [Self; 4] = [
        Self::BalancedWar,
        Self::AntiAirBlimp,
        Self::AntiGroundSmash,
        Self::BaitedThAmbush,
    ];
}

#[derive(Clone, Debug)]
pub struct BaseGenome {
    pub style: ArchStyle,
    /// D4 orientation: 0..4 quarter-turn rotation + optional horizontal mirror
    pub rotation: u8,
    pub mirror_x: bool,
    /// Global shift of the walled core (-2..=2)
    pub shift_x: i32,
    pub shift_y: i32,
    /// Core room span adjustments (-1..=2)
    pub core_w_delta: i32,
    pub core_h_delta: i32,
    /// Internal channel / deadzone width (2 or 3 tiles)
    pub channel_width: i32,
    /// Bitmask controlling which exterior/interior mouths are opened (C-compartments)
    pub open_mouth_mask: u16,
    /// None replays the historical partition and its closed perimeter exactly.
    pub partition_salt: Option<u16>,
    /// Plan two approaches and reserve the objectives before solving wall cuts.
    pub routes: bool,
    /// Bitmask toggling optional interior sub-dividers
    pub divider_mask: u16,
    /// Number of storages placed inside walled compartments (3..=5)
    pub interior_storages: usize,
    /// Number of minor defenses (bt/wt/at) integrated inside walls (3..=7)
    pub interior_minor_defs: usize,
    /// Seed controlling deterministic slot permutation & subtle layout choices
    pub slot_seed: u64,
    /// Defense setup
    pub spell_towers: SpellTowerPair,
    /// Inferno modes: 0 = 3 multi, 1 = 2 multi + 1 single, 2 = 1 multi + 2 single
    pub inferno_singles: u8,
    /// X-Bow air/ground count (number of "both" out of 4: 1..=4)
    pub xbow_air_count: u8,
    pub mgt_short: bool,
    pub crafting: CraftingChoice,
    /// Cardinal facing overrides (None = auto-aim toward high-traffic/entry lanes)
    pub firespitter_dirs: [Option<Mode>; 2],
    pub sweeper_dirs: [Option<Mode>; 2],
    pub heroes: HeroQuartet,
    pub cc: CcPreset,
    pub trap_strategy: TrapStrategy,
    pub trap_seed: u64,
    /// Whether to include the optional Crafting Station building on TH17
    pub include_crafting: bool,
    /// Whether Level 4 Earthquake Spell Tower mode is allowed (true by default for max TH17)
    pub allow_eq_tower: bool,
}

impl BaseGenome {
    pub fn to_json(&self) -> clash_data::json::Json {
        use clash_data::json::Json;
        let mut m: Vec<(String, Json)> = Vec::new();
        let mut put = |k: &str, v: Json| m.push((k.to_owned(), v));
        put("style", Json::Str(self.style.slug().into()));
        put("rotation", Json::Num(self.rotation as f64));
        put("mirror_x", Json::Bool(self.mirror_x));
        put("shift_x", Json::Num(self.shift_x as f64));
        put("shift_y", Json::Num(self.shift_y as f64));
        put("core_w_delta", Json::Num(self.core_w_delta as f64));
        put("core_h_delta", Json::Num(self.core_h_delta as f64));
        put("channel_width", Json::Num(self.channel_width as f64));
        put("open_mouth_mask", Json::Num(self.open_mouth_mask as f64));
        if let Some(salt) = self.partition_salt {
            put("partition_salt", Json::Num(salt as f64));
            put("routes", Json::Bool(self.routes));
        }
        put("divider_mask", Json::Num(self.divider_mask as f64));
        put(
            "interior_storages",
            Json::Num(self.interior_storages as f64),
        );
        put(
            "interior_minor_defs",
            Json::Num(self.interior_minor_defs as f64),
        );
        put("slot_seed", Json::Str(self.slot_seed.to_string()));
        let st_idx = SpellTowerPair::ALL
            .iter()
            .position(|&x| x == self.spell_towers)
            .unwrap_or(0);
        put("spell_towers", Json::Num(st_idx as f64));
        put("inferno_singles", Json::Num(self.inferno_singles as f64));
        put("xbow_air_count", Json::Num(self.xbow_air_count as f64));
        put("mgt_short", Json::Bool(self.mgt_short));
        let cr_idx = match self.crafting {
            CraftingChoice::None => 0,
            CraftingChoice::Hunter => 1,
            CraftingChoice::Candle => 2,
            CraftingChoice::Cake => 3,
        };
        put("crafting", Json::Num(cr_idx as f64));
        let fs_arr: Vec<Json> = self
            .firespitter_dirs
            .iter()
            .map(|d| d.map_or(Json::Null, |v| Json::Str(v.as_str().into())))
            .collect();
        put("firespitter_dirs", Json::Arr(fs_arr));
        let sw_arr: Vec<Json> = self
            .sweeper_dirs
            .iter()
            .map(|d| d.map_or(Json::Null, |v| Json::Str(v.as_str().into())))
            .collect();
        put("sweeper_dirs", Json::Arr(sw_arr));
        let h_idx = HeroQuartet::ALL
            .iter()
            .position(|&x| x == self.heroes)
            .unwrap_or(0);
        put("heroes", Json::Num(h_idx as f64));
        let cc_idx = CcPreset::ALL
            .iter()
            .position(|&x| x == self.cc)
            .unwrap_or(0);
        put("cc", Json::Num(cc_idx as f64));
        let ts_idx = TrapStrategy::ALL
            .iter()
            .position(|&x| x == self.trap_strategy)
            .unwrap_or(0);
        put("trap_strategy", Json::Num(ts_idx as f64));
        put("trap_seed", Json::Str(self.trap_seed.to_string()));
        put("include_crafting", Json::Bool(self.include_crafting));
        put("allow_eq_tower", Json::Bool(self.allow_eq_tower));
        Json::Obj(m)
    }

    pub fn from_json(v: &clash_data::json::Json) -> Result<Self, String> {
        use clash_data::json::Json;
        let num = |k: &str, def: f64| -> f64 {
            v.get(k)
                .and_then(|x| match x {
                    Json::Num(n) => Some(*n),
                    _ => None,
                })
                .unwrap_or(def)
        };
        let bool_v = |k: &str, def: bool| -> bool {
            v.get(k)
                .and_then(|x| match x {
                    Json::Bool(b) => Some(*b),
                    _ => None,
                })
                .unwrap_or(def)
        };
        let u64_str = |k: &str| -> u64 {
            v.get(k)
                .and_then(|x| match x {
                    Json::Str(s) => s.parse::<u64>().ok(),
                    Json::Num(n) => Some(*n as u64),
                    _ => None,
                })
                .unwrap_or(1)
        };
        let style = v
            .get("style")
            .and_then(Json::opt_str)
            .and_then(ArchStyle::parse)
            .ok_or_else(|| "invalid or missing genome style".to_owned())?;
        let parse_dirs = |k: &str| -> [Option<Mode>; 2] {
            let mut out = [None, None];
            if let Some(Json::Arr(arr)) = v.get(k) {
                for i in 0..2.min(arr.len()) {
                    out[i] = arr[i].opt_str().and_then(Mode::parse);
                }
            }
            out
        };
        let st_idx = (num("spell_towers", 0.0) as usize).min(SpellTowerPair::ALL.len() - 1);
        let h_idx = (num("heroes", 0.0) as usize).min(HeroQuartet::ALL.len() - 1);
        let cc_idx = (num("cc", 0.0) as usize).min(CcPreset::ALL.len() - 1);
        let ts_idx = (num("trap_strategy", 0.0) as usize).min(TrapStrategy::ALL.len() - 1);
        let crafting = match num("crafting", 0.0) as usize {
            1 => CraftingChoice::Hunter,
            2 => CraftingChoice::Candle,
            3 => CraftingChoice::Cake,
            _ => CraftingChoice::None,
        };
        Ok(Self {
            style,
            rotation: (num("rotation", 0.0) as u8) & 3,
            mirror_x: bool_v("mirror_x", false),
            shift_x: (num("shift_x", 0.0) as i32).clamp(-2, 2),
            shift_y: (num("shift_y", 0.0) as i32).clamp(-2, 2),
            core_w_delta: (num("core_w_delta", 0.0) as i32).clamp(-1, 1),
            core_h_delta: (num("core_h_delta", 0.0) as i32).clamp(-1, 1),
            channel_width: (num("channel_width", 3.0) as i32).clamp(2, 3),
            open_mouth_mask: num("open_mouth_mask", 0.0) as u16,
            partition_salt: v
                .get("partition_salt")
                .and_then(Json::opt_f64)
                .map(|n| n as u16),
            routes: style == ArchStyle::Procedural
                && bool_v("routes", false)
                && v.get("partition_salt").and_then(Json::opt_f64).is_some(),
            divider_mask: num("divider_mask", 0.0) as u16,
            interior_storages: (num("interior_storages", 6.0) as usize).clamp(4, 9),
            interior_minor_defs: (num("interior_minor_defs", 7.0) as usize).clamp(4, 9),
            slot_seed: u64_str("slot_seed"),
            spell_towers: SpellTowerPair::ALL[st_idx],
            inferno_singles: (num("inferno_singles", 1.0) as u8).min(3),
            xbow_air_count: (num("xbow_air_count", 3.0) as u8).clamp(1, 4),
            mgt_short: bool_v("mgt_short", false),
            crafting,
            firespitter_dirs: parse_dirs("firespitter_dirs"),
            sweeper_dirs: parse_dirs("sweeper_dirs"),
            heroes: HeroQuartet::ALL[h_idx],
            cc: CcPreset::ALL[cc_idx],
            trap_strategy: TrapStrategy::ALL[ts_idx],
            trap_seed: u64_str("trap_seed"),
            include_crafting: bool_v("include_crafting", true),
            allow_eq_tower: bool_v("allow_eq_tower", true),
        })
    }

    pub fn random(style: ArchStyle, include_crafting: bool, rng: &mut Rng64) -> Self {
        Self::random_with_opts(style, include_crafting, true, rng)
    }

    pub fn random_with_opts(
        style: ArchStyle,
        include_crafting: bool,
        allow_eq_tower: bool,
        rng: &mut Rng64,
    ) -> Self {
        let crafting = if include_crafting {
            match rng.next_usize(3) {
                0 => CraftingChoice::Hunter,
                1 => CraftingChoice::Candle,
                _ => CraftingChoice::Cake,
            }
        } else {
            CraftingChoice::None
        };
        let mut g = Self {
            style,
            rotation: rng.next_usize(4) as u8,
            mirror_x: rng.chance(0.5),
            shift_x: rng.range_i32(-1, 1),
            shift_y: rng.range_i32(-1, 1),
            core_w_delta: rng.range_i32(-1, 1),
            core_h_delta: rng.range_i32(-1, 1),
            channel_width: if rng.chance(0.6) { 3 } else { 2 },
            open_mouth_mask: (rng.next_u64() & 0xFFFF) as u16,
            partition_salt: None,
            routes: false,
            divider_mask: (rng.next_u64() & 0xFFFF) as u16,
            interior_storages: rng.range_i32(5, 8) as usize,
            interior_minor_defs: rng.range_i32(6, 9) as usize,
            slot_seed: rng.next_u64(),
            spell_towers: SpellTowerPair::pick(allow_eq_tower, rng),
            inferno_singles: match rng.next_usize(10) {
                0..=4 => 1, // 1 Single + 2 Multi (balanced anti-Dragon/Hero + multi-target)
                5..=7 => 2, // 2 Single + 1 Multi (shreds 6300+ HP Dragons, Dragon Riders & Meteor Golems)
                8 => 0,     // 3 Multi
                _ => 3,
            },
            xbow_air_count: match rng.next_usize(10) {
                0..=3 => 3, // 3 Air + 1 Ground (strong anti-Dragon/Hydra air DPS)
                4..=6 => 4, // 4 Air (full anti-air saturation)
                7..=8 => 2, // 2 Air + 2 Ground (balanced anti-Thrower/Golem)
                _ => 1,
            },
            mgt_short: rng.chance(0.45),
            crafting,
            firespitter_dirs: [None, None],
            sweeper_dirs: [None, None],
            heroes: match rng.next_usize(10) {
                0..=4 => HeroQuartet::AqMpRcDd, // ALL 4 shoot air (anti-TH18/19 Dragon dips!)
                5..=7 => HeroQuartet::AqBkMpDd,
                8 => HeroQuartet::AqBkMpRc,
                _ => HeroQuartet::BkMpRcDd,
            },
            cc: CcPreset::ALL[rng.next_usize(CcPreset::ALL.len())],
            trap_strategy: match rng.next_usize(10) {
                0..=4 => TrapStrategy::AntiAirBlimp,
                5..=7 => TrapStrategy::BalancedWar,
                8 => TrapStrategy::AntiGroundSmash,
                _ => TrapStrategy::BaitedThAmbush,
            },
            trap_seed: rng.next_u64(),
            include_crafting,
            allow_eq_tower,
        };
        if style == ArchStyle::Procedural {
            let salt = g.open_mouth_mask;
            g.separate_openings();
            if salt & 1 != 0 {
                g.open_mouth_mask = 1 << ((salt >> 1) % 5);
            }
        }
        g.enforce_eq_anti_air_balance();
        g
    }

    pub fn separate_openings(&mut self) {
        if self.style == ArchStyle::Procedural && self.partition_salt.is_none() {
            self.partition_salt = Some(self.open_mouth_mask);
            self.open_mouth_mask = 0;
        }
    }

    /// Prevent the classic 24h-scout CWL air-swap trap: whenever a base uses a ground-only
    /// Earthquake Spell Tower, always keep at least 1 Single Inferno and Defending Archer Queen!
    pub fn enforce_eq_anti_air_balance(&mut self) {
        if self.spell_towers.uses_eq() {
            if self.inferno_singles == 0 {
                self.inferno_singles = 1;
            }
            if self.heroes == HeroQuartet::BkMpRcDd {
                self.heroes = HeroQuartet::AqMpRcDd;
            }
        }
    }
}

#[test]
fn all_ordered_tower_pairs_are_available() {
    for a in [Mode::Rage, Mode::Poison, Mode::Invis, Mode::Eq] {
        for b in [Mode::Rage, Mode::Poison, Mode::Invis, Mode::Eq] {
            let pair = SpellTowerPair::ALL
                .iter()
                .find(|p| p.modes() == [a, b])
                .unwrap();
            assert_eq!(pair.uses_eq(), a == Mode::Eq || b == Mode::Eq);
            assert_eq!(SpellTowerPair::NO_EQ.contains(pair), !pair.uses_eq());
        }
    }
}
