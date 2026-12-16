//! Passive siege route and Air Defense observations for full air probes.
use clash_data::{
    json::Json,
    wire::{arr, num, obj, string},
};
use clash_engine::{
    labels::Name,
    state::{Battle, BuildingId, Unit},
};
use std::collections::BTreeMap;

struct Site {
    id: BuildingId,
    x: f64,
    y: f64,
    range: f64,
    fell: Option<f64>,
    seconds: BTreeMap<String, f64>,
}

impl Site {
    fn state<'a>(&self, b: &'a Battle, t: f64, siege: &Unit) -> &'a str {
        let ad = b.building(self.id);
        if ad.dist(siege.x, siege.y) > self.range {
            return "outside";
        }
        if !ad.alive {
            return "destroyed";
        }
        let Some(w) = &ad.weapon else {
            return "disabled";
        };
        if ad.disabled(t) || ad.extra.unavailable || w.ammunition == Some(0) {
            return "disabled";
        }
        match w.target {
            Some(r) if r == siege.reference() => "siege",
            Some(r) if b.unit(r).alive => &b.unit(r).name,
            Some(_) => "lost_target",
            None => "idle",
        }
    }
}

pub(super) struct AirRoute {
    sites: Vec<Site>,
    frames: Vec<Json>,
    next: f64,
    milestones: Vec<Json>,
}

impl AirRoute {
    pub(super) fn new(b: &Battle) -> Self {
        let m = b.catalog.margin;
        let sites = b
            .buildings
            .iter()
            .filter(|ad| ad.key == "ad")
            .filter_map(|ad| {
                Some(Site {
                    id: ad.id,
                    x: ad.x - m,
                    y: ad.y - m,
                    range: ad.weapon.as_ref()?.range,
                    fell: None,
                    seconds: BTreeMap::new(),
                })
            })
            .collect();
        Self {
            sites,
            frames: Vec::new(),
            next: 0.,
            milestones: Vec::new(),
        }
    }
    pub(super) fn sample(&mut self, b: &Battle, t: f64) {
        while self.milestones.len() < 4 && b.destruction() >= (self.milestones.len() + 1) * 25 {
            let mut dragons = 0;
            let mut riders = 0;
            let mut hp = 0.;
            let mut targets = std::collections::BTreeMap::new();
            for u in b.attackers_pool().filter(|u| {
                u.alive && !u.extra.clone && !u.extra.suspended && u.extra.recalled.is_none()
            }) {
                match u.name_id {
                    Name::Dragon => dragons += 1,
                    Name::DragonRider => riders += 1,
                    _ => continue,
                }
                hp += u.hp;
                if let Some(clash_engine::state::EntityRef::Building(id)) = u.target {
                    if b.building(id).alive {
                        *targets.entry(id.0).or_insert(0) += 1;
                    }
                }
            }
            self.milestones.push(obj([
                ("pct", num(((self.milestones.len() + 1) * 25) as f64)),
                ("t", num(t)),
                ("dragons", num(dragons as f64)),
                ("riders", num(riders as f64)),
                ("hp", num(hp)),
                ("target_count", num(targets.len() as f64)),
                (
                    "max_same_target",
                    num(targets.values().copied().max().unwrap_or(0) as f64),
                ),
            ]));
        }
        for s in &mut self.sites {
            if !b.building(s.id).alive {
                s.fell.get_or_insert(t);
            }
        }
        let Some(u) = b.attackers_pool().find(|u| {
            u.alive
                && !u.extra.suspended
                && u.extra.recalled.is_none()
                && matches!(u.name_id, Name::SkyWagon | Name::BattleBlimp)
        }) else {
            return;
        };
        let record = t + 1e-8 >= self.next;
        let mut states = Vec::new();
        for s in &mut self.sites {
            let status = s.state(b, t, u);
            *s.seconds.entry(status.to_owned()).or_default() += b.dt;
            if record {
                states.push(string(status));
            }
        }
        if !record {
            return;
        }
        self.next = t + 0.5;
        let m = b.catalog.margin;
        self.frames.push(obj([
            ("t", num(t)),
            ("x", num(u.x - m)),
            ("y", num(u.y - m)),
            ("hp", num(u.hp)),
            ("ad", Json::Arr(states)),
        ]));
    }
    pub(super) fn into_json(self, combat: clash_engine::telemetry::air::AirCombat) -> Json {
        obj([
            ("milestones", Json::Arr(self.milestones)),
            (
                "combat",
                obj([
                    (
                        "building_hp",
                        obj(combat.building_hp.into_iter().map(|(k, v)| (k, num(v)))),
                    ),
                    (
                        "ad_hp",
                        obj(combat.ad_hp.into_iter().map(|(k, v)| (k, num(v)))),
                    ),
                    (
                        "opening_hp",
                        obj(combat.opening_hp.into_iter().map(|(k, v)| (k, num(v)))),
                    ),
                    ("building_excess", num(combat.building_excess)),
                    ("defense_excess", num(combat.defense_excess)),
                    ("direct_resolved_raw", num(combat.direct_resolved_raw)),
                    ("missed_direct", num(combat.missed_direct)),
                    ("main_tome_raw", num(combat.main_tome_raw)),
                    (
                        "main_incoming",
                        obj(combat.main_incoming.into_iter().map(|(k, v)| (k, num(v)))),
                    ),
                    (
                        "cadence",
                        obj(combat.cadence.into_iter().map(|(k, c)| {
                            (
                                k,
                                obj([
                                    ("shots", num(c.shots as f64)),
                                    ("repeats", num(c.repeats as f64)),
                                    ("repeat_seconds", num(c.repeat_seconds)),
                                    ("fastest", c.fastest.map_or(Json::Null, num)),
                                    ("base_interval", num(c.base_interval)),
                                    ("min_base_hit", num(c.min_base_hit)),
                                    ("max_base_hit", num(c.max_base_hit)),
                                ]),
                            )
                        })),
                    ),
                ]),
            ),
            (
                "defenses",
                arr(self.sites.iter().map(|s| {
                    obj([
                        ("x", num(s.x)),
                        ("y", num(s.y)),
                        ("range", num(s.range)),
                        ("fell", s.fell.map_or(Json::Null, num)),
                        (
                            "seconds",
                            obj(s.seconds.iter().map(|(k, v)| (k.as_str(), num(*v)))),
                        ),
                    ])
                })),
            ),
            ("flight", Json::Arr(self.frames)),
        ])
    }
}
