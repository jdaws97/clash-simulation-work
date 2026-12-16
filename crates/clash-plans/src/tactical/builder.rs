//! Compiles a `CandidateDecision` (derived from `TacticalMap`) into a
//! catalog-legal, native executable `PlaybookPlan` JSON + human-readable
//! `TacticalBlueprint`.

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use crate::armies::{self, array, is_siege, items, object, put, string};
use crate::compile::Compiler;
use crate::json::Json;
use crate::plans::text;

use super::opener::{angle_from_center, compass_label, ArmyCapabilities, CandidateDecision};
use super::{
    OpenerKind, TacticalBlueprint, TacticalCandidate, TacticalPhaseSpec, TacticalSkillTier,
};

fn trigger_t(t: f64) -> Json {
    let mut obj = object();
    put(&mut obj, "t", Json::Num(t));
    obj
}

fn trigger_after(id: &str, delay: f64) -> Json {
    let mut obj = object();
    put(&mut obj, "after", string(id));
    put(&mut obj, "delay", Json::Num(delay));
    obj
}

fn trigger_any(parts: Vec<Json>) -> Json {
    let mut obj = object();
    put(&mut obj, "any", Json::Arr(parts));
    obj
}

fn trigger_all(parts: Vec<Json>) -> Json {
    let mut obj = object();
    put(&mut obj, "all", Json::Arr(parts));
    obj
}

fn trigger_kv(key: &str, val: Json) -> Json {
    let mut obj = object();
    put(&mut obj, key, val);
    obj
}

fn trigger_hp_below(unit: &str, frac: f64) -> Json {
    let mut obj = object();
    put(&mut obj, "hp_below", string(unit));
    put(&mut obj, "frac", Json::Num(frac));
    obj
}

fn trigger_near_th(group: &str, radius: f64) -> Json {
    let mut obj = object();
    put(&mut obj, "near_th", string(group));
    put(&mut obj, "r", Json::Num(radius));
    obj
}

fn trigger_spells_left(spell: &str, n: i64) -> Json {
    let mut obj = object();
    put(&mut obj, "spells_left", string(spell));
    put(&mut obj, "n", Json::Num(n as f64));
    obj
}

fn point_anchor(pos: (f64, f64)) -> String {
    format!("point:{:.2},{:.2}", pos.0, pos.1)
}

fn deploy_point_anchor(pos: (f64, f64)) -> String {
    format!("deploy_point:{:.2},{:.2}", pos.0, pos.1)
}

/// Split large Rocket Balloon packs (`>= 8`) into surgical 3–4 loon waves.
fn split_rocket_balloon_waves(total: i64) -> Vec<i64> {
    let num_waves = ((total + 3) / 4).max(2);
    let base = total / num_waves;
    let rem = total % num_waves;
    (0..num_waves).map(|i| base + i64::from(i < rem)).collect()
}

/// Claim 1 trap-test troop before Flame Flinger drops, preferring ground troops
/// from `remaining` or borrowing 1 from `cleanup_reserved` only while at least
/// 1 reserved cleanup troop remains intact.
fn take_flinger_test_unit(
    remaining: &mut BTreeMap<String, i64>,
    cleanup_reserved: &mut BTreeMap<String, i64>,
) -> Option<String> {
    let ground_order = ["Archer", "Barbarian", "Super Barbarian", "Goblin", "Wizard"];
    for name in ground_order {
        if let Some(c) = remaining.get_mut(name) {
            if *c > 0 {
                *c -= 1;
                return Some(name.to_owned());
            }
        }
    }
    let total_cleanup: i64 = cleanup_reserved.values().sum();
    if total_cleanup >= 2 {
        for name in ground_order {
            if let Some(c) = cleanup_reserved.get_mut(name) {
                if *c > 0 {
                    *c -= 1;
                    return Some(name.to_owned());
                }
            }
        }
    }
    for name in ["Balloon", "Minion"] {
        if let Some(c) = remaining.get_mut(name) {
            if *c > 0 {
                *c -= 1;
                return Some(name.to_owned());
            }
        }
    }
    None
}

fn step_obj(id: &str, action: &str, what: &str, at: &str, group: &str, when: Json) -> Json {
    let mut s = object();
    put(&mut s, "id", string(id));
    put(&mut s, "action", string(action));
    put(&mut s, "what", string(what));
    put(&mut s, "at", string(at));
    put(&mut s, "group", string(group));
    put(&mut s, "when", when);
    s
}

/// Compile one base-adaptive `CandidateDecision` into an executable
/// `PlaybookPlan` + `TacticalBlueprint`.
pub fn compile_candidate(
    compiler: &Compiler<'_>,
    build: &Json,
    caps: &ArmyCapabilities,
    decision: &CandidateDecision,
    skill_tier: TacticalSkillTier,
    candidate_index: usize,
    seed: i64,
) -> Result<TacticalCandidate, String> {
    let mut plan = armies::compose(
        &compiler.library,
        compiler.stats,
        build,
        decision.main_angle,
        seed,
    )?;
    put(&mut plan, "$type", string("PlaybookPlan"));
    // Enable Live Reactive Attacker V2 (zero outer-grass Tome/Rage/Invis drops,
    // reactive surprise-Tesla Fireball masking, TH17-19 live Freeze priority).
    put(&mut plan, "reactive_v2", Json::Bool(true));
    // Strictly raw 1.0 game stats (zero HP/DPS stat-fudging).
    put(&mut plan, "strength", Json::Num(1.0));
    put(&mut plan, "flank_offset", Json::Num(decision.flank_offset));
    put(&mut plan, "charge_side", string(decision.charge_side));

    // Apply SkillTier policy parameters (human execution cadence & aim).
    let mut pol = plan.get("pol").cloned().unwrap_or_else(object);
    let (hero_hp, warden_hp, arrow_aim, invis_hot) = match skill_tier {
        TacticalSkillTier::WarPro => (0.62, 0.58, 1.0, 1.0),
        TacticalSkillTier::Legends => (0.68, 0.62, 1.0, 1.0),
        TacticalSkillTier::Casual => (0.75, 0.68, 0.85, 0.85),
    };
    put(&mut pol, "hero_hp", Json::Num(hero_hp));
    put(&mut pol, "warden_hp", Json::Num(warden_hp));
    put(&mut pol, "arrow_aim", Json::Num(arrow_aim));
    put(&mut pol, "invis_hot", Json::Num(invis_hot));
    put(&mut plan, "pol", pol);

    // Build exact sorted PlaybookPlan inventory (camp troops + siege if any).
    let mut remaining: BTreeMap<String, i64> = BTreeMap::new();
    for (name, count_val) in items(build, "troops") {
        let c = count_val.i64();
        if c > 0 {
            *remaining.entry(name).or_insert(0) += c;
        }
    }
    if let Some(siege) = &caps.siege {
        remaining.entry(siege.clone()).or_insert(1);
    }
    let inventory = Json::Obj(
        remaining
            .iter()
            .map(|(k, &v)| (k.clone(), Json::Num(v as f64)))
            .collect(),
    );
    put(&mut plan, "inventory", inventory);

    // Reserve dedicated cleanup units so they are NOT dumped early in main push.
    let mut cleanup_reserved: BTreeMap<String, i64> = BTreeMap::new();
    for (name, count) in &decision.cleanup.reserved_units {
        if let Some(avail) = remaining.get_mut(name) {
            let take = (*avail).min(*count);
            if take > 0 {
                *avail -= take;
                *cleanup_reserved.entry(name.clone()).or_insert(0) += take;
            }
        }
    }

    let mut steps: Vec<Json> = Vec::new();
    let mut phases: Vec<TacticalPhaseSpec> = Vec::new();
    let mut deployed_heroes: Vec<String> = Vec::new();
    let mut opener_anchor_id: Option<String> = None;
    let mut pending_rc_redeploy = false;
    let mut rc_release = None;
    let mut pending_fb_redeploy = false;
    let mut duke_backpack_emitted = false;
    let tempo = skill_tier.tempo_scale();
    let react = skill_tier.reaction_delay();

    // =========================================================================
    // PHASE 1: BASE-ADAPTIVE OPENER (0s .. ~28-36s)
    // =========================================================================
    match decision.opener.kind {
        OpenerKind::FireballWarden => {
            if caps.has_hero("Grand Warden") {
                let warden_anchor = deploy_point_anchor(decision.opener.deploy_pos);
                let target_anchor = point_anchor(decision.opener.target_pos);
                let mut w = step_obj(
                    "opener_warden",
                    "deploy",
                    "Grand Warden",
                    &warden_anchor,
                    "charge",
                    trigger_t(0.0),
                );
                put(&mut w, "count", Json::Num(1.0));
                steps.push(w);
                deployed_heroes.push("Grand Warden".to_owned());

                // Send 1 Coco Loon first if available to soak SAMs before Healers attach.
                if let Some(loons) = remaining.get_mut("Balloon") {
                    if *loons > 0 {
                        *loons -= 1;
                        let mut coco = step_obj(
                            "opener_coco_loon",
                            "deploy",
                            "Balloon",
                            &warden_anchor,
                            "charge",
                            trigger_after("opener_warden", 0.4 + 0.3 * react),
                        );
                        put(&mut coco, "count", Json::Num(1.0));
                        steps.push(coco);
                    }
                }
                if let Some(h) = remaining.get_mut("Healer") {
                    if *h > 0 {
                        let count = *h;
                        *h = 0;
                        // Healers cannot heal a flying Grand Warden; ensure ground mode for Warden Walk.
                        put(&mut plan, "warden_mode", string("ground"));
                        let mut hs = step_obj(
                            "opener_healers",
                            "deploy",
                            "Healer",
                            &warden_anchor,
                            "charge",
                            trigger_after("opener_warden", 1.0 + 0.5 * react),
                        );
                        put(&mut hs, "count", Json::Num(count as f64));
                        put(&mut hs, "spread", Json::Num(0.8));
                        steps.push(hs);
                    }
                }

                // Mask closer interfering defenses at exact `invis_mask_centers`
                // strictly 0.5-1.0s BEFORE `opener_fireball` launches (never on `group:charge`).
                // Tighten walk prep when Invis masks are required so Warden stays aligned
                // with `fb.warden_pos` instead of drifting past his computed mask geometry!
                let mask_count = decision
                    .opener
                    .invis_mask_centers
                    .len()
                    .min(caps.invis_count.max(0) as usize)
                    .min(2);
                let fb_prep_t = if mask_count > 0 {
                    4.2 * tempo
                } else {
                    6.0 * tempo
                };
                let mut last_invis_id: Option<String> = None;
                for (idx, &center) in decision
                    .opener
                    .invis_mask_centers
                    .iter()
                    .take(mask_count)
                    .enumerate()
                {
                    let id = format!("opener_fb_invis_{idx}");
                    let when = match &last_invis_id {
                        None => trigger_after("opener_warden", fb_prep_t),
                        Some(prev) => trigger_after(prev, 0.3 + 0.2 * react),
                    };
                    let mut inv = step_obj(
                        &id,
                        "spell",
                        "Invisibility Spell",
                        &point_anchor(center),
                        "charge",
                        when,
                    );
                    put(&mut inv, "count", Json::Num(1.0));
                    put(&mut inv, "skip_if_impossible", Json::Bool(true));
                    steps.push(inv);
                    last_invis_id = Some(id);
                }

                let fb_when = match &last_invis_id {
                    Some(prev) => trigger_after(prev, 0.6 + 0.2 * react),
                    None => trigger_after("opener_warden", fb_prep_t),
                };
                let mut fb = step_obj(
                    "opener_fireball",
                    "ability",
                    "Grand Warden",
                    "unit:Grand Warden",
                    "charge",
                    fb_when,
                );
                put(&mut fb, "equipment", array([string("Fireball")]));
                put(&mut fb, "aim", string(&target_anchor));
                steps.push(fb);

                // Emit ONLY `fb.eq_needed` individual EQ steps aimed at exact `target_pos`
                // 0.8s after Fireball (0 EQs when `eq_needed == 0`).
                let eq_to_emit = decision
                    .fireball_eq_needed
                    .map_or(caps.eq_count.min(2), |n| {
                        (n as i64).min(caps.eq_count).min(2)
                    });
                let mut last_fb_action_id = "opener_fireball".to_owned();
                for eq_idx in 0..eq_to_emit {
                    let eq_id = format!("opener_fb_eq_{eq_idx}");
                    let mut eq = step_obj(
                        &eq_id,
                        "spell",
                        "Earthquake Spell",
                        &target_anchor,
                        "charge",
                        trigger_after("opener_fireball", 0.8 + 0.35 * eq_idx as f64),
                    );
                    put(&mut eq, "count", Json::Num(1.0));
                    put(&mut eq, "skip_if_impossible", Json::Bool(true));
                    steps.push(eq);
                    last_fb_action_id = eq_id;
                }

                // When carrying a Recall Spell, pull Grand Warden + Healers out once the
                // Fireball + EQ pocket clears so they rejoin the main push instead of stranding.
                if caps.recall_count > 0 {
                    let mut rec = step_obj(
                        "opener_fb_recall",
                        "recall",
                        "Grand Warden",
                        "unit:Grand Warden",
                        "charge",
                        trigger_any(vec![
                            trigger_after(&last_fb_action_id, 2.8 + react),
                            trigger_all(vec![
                                trigger_after(&last_fb_action_id, 0.2),
                                trigger_hp_below("Grand Warden", 0.42),
                            ]),
                        ]),
                    );
                    put(&mut rec, "skip_if_impossible", Json::Bool(true));
                    steps.push(rec);
                    pending_fb_redeploy = true;
                    opener_anchor_id = Some("opener_fb_recall".to_owned());
                } else {
                    opener_anchor_id = Some(last_fb_action_id);
                }
                phases.push(TacticalPhaseSpec {
                    window: format!("0:00–0:{:02}", (16.0 * tempo).round() as u32),
                    title: "Fireball Warden Opener".to_owned(),
                    action: decision.opener.summary.clone(),
                    trigger: format!(
                        "Warden walk {} -> Invis mask -> Fireball {} + {} EQ{}",
                        compass_label(angle_from_center(decision.opener.deploy_pos)),
                        decision.opener.target_key,
                        eq_to_emit,
                        if pending_fb_redeploy {
                            " -> Recall into main push"
                        } else {
                            ""
                        }
                    ),
                });
            }
        }
        OpenerKind::RcInvisCharge => {
            if caps.has_hero("Royal Champion") {
                let rc_anchor = deploy_point_anchor(decision.opener.deploy_pos);
                let mut rc = step_obj(
                    "opener_rc",
                    "deploy",
                    "Royal Champion",
                    &rc_anchor,
                    "charge",
                    trigger_t(0.0),
                );
                put(&mut rc, "count", Json::Num(1.0));
                steps.push(rc);
                deployed_heroes.push("Royal Champion".to_owned());

                // Tighten Invis cadence (3.9-4.0s with Spirit Fox) so RC never sits uncloaked
                // between casts and burns her full Invis stock before recalling.
                let cadence = if caps.rc_has_spirit_fox {
                    3.9 + 0.10 * react
                } else {
                    3.6 + 0.10 * react
                };
                let per_invis_span = if caps.rc_has_spirit_fox { 5.6 } else { 4.3 };
                let charge_dur = ((caps.invis_count as f64) * per_invis_span + 4.0) * tempo;
                if caps.invis_count > 0 {
                    let mut inv = step_obj(
                        "opener_rc_invis",
                        "spell",
                        "Invisibility Spell",
                        "group:charge",
                        "charge",
                        trigger_any(vec![
                            trigger_kv("heavy_fire", string("Royal Champion")),
                            // Start checking before the initial Fox cloak ends.
                            // The executor waits until coverage is about to lapse.
                            trigger_after("opener_rc", 1.0 + react),
                        ]),
                    );
                    put(&mut inv, "every", Json::Num(cadence));
                    let hp_low = trigger_hp_below("Royal Champion", 0.24);
                    let no_invis = trigger_spells_left("Invisibility Spell", 0);
                    put(
                        &mut inv,
                        "until",
                        trigger_any(vec![
                            hp_low,
                            no_invis,
                            trigger_after("opener_rc", charge_dur),
                        ]),
                    );
                    put(&mut inv, "skip_if_impossible", Json::Bool(true));
                    steps.push(inv);
                }
                if caps.recall_count > 0 {
                    let mut recall_triggers = vec![
                        trigger_hp_below("Royal Champion", 0.24),
                        trigger_spells_left("Invisibility Spell", 0),
                        trigger_after("opener_rc", charge_dur),
                    ];
                    if caps.invis_count >= 3 {
                        recall_triggers.push(trigger_all(vec![
                            trigger_spells_left(
                                "Invisibility Spell",
                                (caps.invis_count - 3).max(0),
                            ),
                            trigger_hp_below("Royal Champion", 0.28),
                        ]));
                    } else {
                        recall_triggers.push(trigger_hp_below("Royal Champion", 0.28));
                    }
                    let mut rec = step_obj(
                        "opener_rc_recall",
                        "recall",
                        "Royal Champion",
                        "unit:Royal Champion",
                        "charge",
                        trigger_any(recall_triggers),
                    );
                    put(&mut rec, "skip_if_impossible", Json::Bool(true));
                    steps.push(rec);
                    // Defer `main_rc_redeploy` to Phase 3 so RC joins BEHIND tanking
                    // Root Riders + Warden rather than dying solo before the main push.
                    pending_rc_redeploy = true;
                    opener_anchor_id = Some("opener_rc_recall".to_owned());
                } else {
                    opener_anchor_id = Some("opener_rc".to_owned());
                    // With no Recall, deploying the RC starts the charge, it
                    // does not finish it. Keep flank work independent.
                    rc_release = Some(trigger_any(vec![
                        trigger_spells_left("Invisibility Spell", 0),
                        trigger_kv("dead", string("Royal Champion")),
                        trigger_hp_below("Royal Champion", 0.24),
                        trigger_after("opener_rc", charge_dur),
                    ]));
                }
                phases.push(TacticalPhaseSpec {
                    window: format!("0:00-{}:{:02}", charge_dur.round() as u32 / 60, charge_dur.round() as u32 % 60),
                    title: "RC Invis-Charge Cut".to_owned(),
                    action: decision.opener.summary.clone(),
                    trigger: if pending_rc_redeploy {
                        format!("Invis every {cadence:.1}s behind RC. Recall and redeploy behind tanks.")
                    } else {
                        format!("Invis every {cadence:.1}s behind RC. Release the main group on exhaustion, danger or timeout.")
                    },
                });
            }
        }
        OpenerKind::GiantArrowQueen => {
            if caps.has_hero("Archer Queen") {
                // Blueprint Hydra and Ninj's Throwers start with the Duke.
                // Keep the ordinary Queen-first plan as a separate option.
                let queen_when = if let Some(point) = decision.paired_duke {
                    let mut duke = step_obj(
                        "funnel_hero",
                        "deploy",
                        "Dragon Duke",
                        &deploy_point_anchor(point),
                        "funnel",
                        trigger_t(0.0),
                    );
                    put(&mut duke, "count", Json::Num(1.0));
                    steps.push(duke);
                    deployed_heroes.push("Dragon Duke".to_owned());
                    let mut dash = step_obj(
                        "funnel_duke_backpack",
                        "ability",
                        "Dragon Duke",
                        "unit:Dragon Duke",
                        "funnel",
                        trigger_after("funnel_hero", 1.5 + react),
                    );
                    put(&mut dash, "equipment", array([string("Rocket Backpack")]));
                    steps.push(dash);
                    duke_backpack_emitted = true;
                    phases.push(TacticalPhaseSpec {
                        window: "0:00-0:10".to_owned(),
                        title: "Dragon Duke flank".to_owned(),
                        action: decision.funnel.rationale.clone(),
                        trigger:
                            "Open with Rocket Backpack before the Queen closes the other flank."
                                .to_owned(),
                    });
                    // Anchor to deployment so a missed ability never blocks the army.
                    trigger_after("funnel_hero", 1.5 + react + react)
                } else {
                    trigger_t(0.0)
                };
                let qa_anchor = deploy_point_anchor(decision.opener.deploy_pos);
                let mut aq = step_obj(
                    "opener_queen",
                    "deploy",
                    "Archer Queen",
                    &qa_anchor,
                    "charge",
                    queen_when,
                );
                put(&mut aq, "count", Json::Num(1.0));
                steps.push(aq);
                deployed_heroes.push("Archer Queen".to_owned());

                let mut arrow = step_obj(
                    "opener_giant_arrow",
                    "ability",
                    "Archer Queen",
                    "unit:Archer Queen",
                    "charge",
                    trigger_after("opener_queen", 1.0 + 0.5 * react),
                );
                put(&mut arrow, "equipment", array([string("Giant Arrow")]));
                let aim_target = match decision.opener.target_key.as_str() {
                    "ad" | "" => Some("building:ad"),
                    "st" => Some("building:st"),
                    "sweeper" => Some("building:sweeper"),
                    _ => None,
                };
                if let Some(aim) = aim_target {
                    put(&mut arrow, "aim", string(aim));
                }
                steps.push(arrow);
                opener_anchor_id = Some("opener_giant_arrow".to_owned());
                phases.push(TacticalPhaseSpec {
                    window: "0:00–0:10".to_owned(),
                    title: "Giant Arrow Queen Snipe".to_owned(),
                    action: decision.opener.summary.clone(),
                    trigger: "Exact exterior ray-cast Giant Arrow once Queen locks outer anchor"
                        .to_owned(),
                });
            }
        }
        OpenerKind::QueenCharge => {
            if caps.has_hero("Archer Queen") {
                let qc_anchor = deploy_point_anchor(decision.opener.deploy_pos);
                let mut aq = step_obj(
                    "opener_queen",
                    "deploy",
                    "Archer Queen",
                    &qc_anchor,
                    "charge",
                    trigger_t(0.0),
                );
                put(&mut aq, "count", Json::Num(1.0));
                steps.push(aq);
                deployed_heroes.push("Archer Queen".to_owned());

                // Coco Loon ahead of Healers to catch exterior SAMs.
                if let Some(loons) = remaining.get_mut("Balloon") {
                    if *loons >= 2 {
                        *loons -= 1;
                        let mut coco = step_obj(
                            "opener_qc_coco_loon",
                            "deploy",
                            "Balloon",
                            &qc_anchor,
                            "charge",
                            trigger_after("opener_queen", 0.5 + 0.3 * react),
                        );
                        put(&mut coco, "count", Json::Num(1.0));
                        steps.push(coco);
                    }
                }
                if let Some(h) = remaining.get_mut("Healer") {
                    if *h > 0 {
                        let count = *h;
                        *h = 0;
                        // Healers cannot heal a flying Grand Warden; ensure ground mode for Warden Walk.
                        put(&mut plan, "warden_mode", string("ground"));
                        let mut hs = step_obj(
                            "opener_qc_healers",
                            "deploy",
                            "Healer",
                            &qc_anchor,
                            "charge",
                            trigger_after("opener_queen", 1.2 + 0.5 * react),
                        );
                        put(&mut hs, "count", Json::Num(count as f64));
                        put(&mut hs, "spread", Json::Num(0.8));
                        steps.push(hs);
                    }
                }
                if let Some(swb) = remaining.get_mut("Super Wall Breaker") {
                    if *swb > 0 {
                        *swb -= 1;
                        let mut wb = step_obj(
                            "opener_qc_wb",
                            "deploy",
                            "Super Wall Breaker",
                            &qc_anchor,
                            "charge",
                            trigger_after("opener_queen", 4.5 * tempo),
                        );
                        put(&mut wb, "count", Json::Num(1.0));
                        steps.push(wb);
                    }
                    if *swb >= 2 {
                        *swb -= 1;
                        let mut wb2 = step_obj(
                            "opener_qc_wb_2",
                            "deploy",
                            "Super Wall Breaker",
                            &qc_anchor,
                            "charge",
                            trigger_after("opener_queen", 11.5 * tempo),
                        );
                        put(&mut wb2, "count", Json::Num(1.0));
                        steps.push(wb2);
                    }
                }

                // Reactive Queen Charge spell support anchored to AQ / `group:charge`.
                if caps.rage_count > 0 {
                    let mut rg0 = step_obj(
                        "opener_qc_rage_0",
                        "spell",
                        "Rage Spell",
                        "unit:Archer Queen",
                        "charge",
                        trigger_any(vec![
                            trigger_kv("heavy_fire", string("Archer Queen")),
                            trigger_kv("defenders_near", string("charge")),
                            trigger_hp_below("Archer Queen", 0.68),
                            trigger_after("opener_queen", 10.0 * tempo),
                        ]),
                    );
                    put(&mut rg0, "count", Json::Num(1.0));
                    put(&mut rg0, "skip_if_impossible", Json::Bool(true));
                    steps.push(rg0);

                    if caps.rage_count >= 2 {
                        let mut rg1 = step_obj(
                            "opener_qc_rage_1",
                            "spell",
                            "Rage Spell",
                            "unit:Archer Queen",
                            "charge",
                            trigger_all(vec![
                                trigger_after("opener_qc_rage_0", 10.5 * tempo),
                                trigger_any(vec![
                                    trigger_kv("heavy_fire", string("Archer Queen")),
                                    trigger_kv("defenders_near", string("charge")),
                                    trigger_hp_below("Archer Queen", 0.65),
                                ]),
                            ]),
                        );
                        put(&mut rg1, "count", Json::Num(1.0));
                        put(&mut rg1, "skip_if_impossible", Json::Bool(true));
                        steps.push(rg1);
                    }
                }
                if caps.poison_count > 0 {
                    let mut po = step_obj(
                        "opener_qc_poison",
                        "spell",
                        "Poison Spell",
                        "defenders:charge",
                        "charge",
                        trigger_kv("defenders_near", string("charge")),
                    );
                    put(&mut po, "count", Json::Num(1.0));
                    put(&mut po, "skip_if_impossible", Json::Bool(true));
                    steps.push(po);
                }
                if caps.freeze_count > 0 {
                    let mut fr0 = step_obj(
                        "opener_qc_freeze_0",
                        "spell",
                        "Freeze Spell",
                        "threat:charge",
                        "charge",
                        trigger_any(vec![
                            trigger_all(vec![
                                trigger_after("opener_queen", 4.0),
                                trigger_kv("heavy_fire", string("Archer Queen")),
                            ]),
                            trigger_hp_below("Archer Queen", 0.55),
                        ]),
                    );
                    put(&mut fr0, "count", Json::Num(1.0));
                    put(&mut fr0, "skip_if_impossible", Json::Bool(true));
                    steps.push(fr0);

                    if caps.freeze_count >= 3 {
                        let mut fr1 = step_obj(
                            "opener_qc_freeze_1",
                            "spell",
                            "Freeze Spell",
                            "threat:charge",
                            "charge",
                            trigger_all(vec![
                                trigger_after("opener_qc_freeze_0", 5.5),
                                trigger_any(vec![
                                    trigger_kv("heavy_fire", string("Archer Queen")),
                                    trigger_hp_below("Archer Queen", 0.52),
                                ]),
                            ]),
                        );
                        put(&mut fr1, "count", Json::Num(1.0));
                        put(&mut fr1, "skip_if_impossible", Json::Bool(true));
                        steps.push(fr1);
                    }
                }
                if caps.invis_count > 0 {
                    let mut inv = step_obj(
                        "opener_qc_invis",
                        "spell",
                        "Invisibility Spell",
                        "unit:Archer Queen",
                        "charge",
                        trigger_any(vec![
                            trigger_hp_below("Archer Queen", 0.45),
                            trigger_all(vec![
                                trigger_after("opener_queen", 7.5),
                                trigger_kv("heavy_fire", string("Archer Queen")),
                                trigger_hp_below("Archer Queen", 0.60),
                            ]),
                        ]),
                    );
                    put(&mut inv, "count", Json::Num(1.0));
                    put(&mut inv, "skip_if_impossible", Json::Bool(true));
                    steps.push(inv);
                }

                opener_anchor_id = Some("opener_queen".to_owned());
                phases.push(TacticalPhaseSpec {
                    window: format!("0:00–0:{:02}", (28.0 * tempo).round() as u32),
                    title: "Queen Charge Opener".to_owned(),
                    action: decision.opener.summary.clone(),
                    trigger: "Charge CC / TH pocket with Healers, Super WBs, and reactive Rage/Freeze/Poison/Invis"
                        .to_owned(),
                });
            }
        }
        OpenerKind::FlameFlinger => {
            if let Some(ff) = remaining.get_mut("Flame Flinger") {
                if *ff > 0 {
                    *ff = 0;
                    let ff_anchor = deploy_point_anchor(decision.opener.deploy_pos);
                    let ff_when = if let Some(test_unit) =
                        take_flinger_test_unit(&mut remaining, &mut cleanup_reserved)
                    {
                        let mut test = step_obj(
                            "opener_flinger_test",
                            "deploy",
                            &test_unit,
                            &ff_anchor,
                            "charge",
                            trigger_t(0.0),
                        );
                        put(&mut test, "count", Json::Num(1.0));
                        steps.push(test);
                        trigger_t(1.0 + react)
                    } else {
                        trigger_t(0.0)
                    };
                    let mut f = step_obj(
                        "opener_flame_flinger",
                        "deploy",
                        "Flame Flinger",
                        &ff_anchor,
                        "charge",
                        ff_when,
                    );
                    put(&mut f, "count", Json::Num(1.0));
                    steps.push(f);
                    opener_anchor_id = Some("opener_flame_flinger".to_owned());
                    phases.push(TacticalPhaseSpec {
                        window: format!("0:00–0:{:02}", (24.0 * tempo).round() as u32),
                        title: "Safe Flame Flinger Funnel".to_owned(),
                        action: decision.opener.summary.clone(),
                        trigger:
                            "Drop test troop + Flame Flinger early out of X-Bow/Mortar/Mono range"
                                .to_owned(),
                    });
                }
            }
        }
        OpenerKind::ZapOpen => {
            if caps.lightning_count >= 3 {
                if decision.zap_targets.len() >= 2 && caps.lightning_count >= 6 {
                    // Split Lightning Spells across 2-3 AD/Sweeper clusters instead of
                    // dumping all 6-11 spells onto a single AD.
                    let clusters = decision
                        .zap_targets
                        .len()
                        .min((caps.lightning_count / 3) as usize)
                        .clamp(1, 3);
                    let mut rem_zaps = caps.lightning_count;
                    let mut last_zap_id = "opener_zap_0".to_owned();
                    for idx in 0..clusters {
                        let left_clusters = (clusters - idx) as i64;
                        let drop_n = if idx + 1 == clusters {
                            rem_zaps
                        } else {
                            (rem_zaps / left_clusters).clamp(3, 4)
                        };
                        rem_zaps -= drop_n;
                        let id = format!("opener_zap_{idx}");
                        let when = if idx == 0 {
                            trigger_t(0.5)
                        } else {
                            trigger_after(&last_zap_id, 0.8 + 0.2 * react)
                        };
                        let mut zap = step_obj(
                            &id,
                            "spell",
                            "Lightning Spell",
                            &point_anchor(decision.zap_targets[idx]),
                            "charge",
                            when,
                        );
                        put(&mut zap, "count", Json::Num(drop_n as f64));
                        put(&mut zap, "skip_if_impossible", Json::Bool(true));
                        steps.push(zap);
                        last_zap_id = id;
                    }
                    opener_anchor_id = Some(last_zap_id);
                } else {
                    let zap_anchor = decision
                        .zap_targets
                        .first()
                        .copied()
                        .map(point_anchor)
                        .unwrap_or_else(|| "building:ad".to_owned());
                    let mut zap = step_obj(
                        "opener_zap",
                        "spell",
                        "Lightning Spell",
                        &zap_anchor,
                        "charge",
                        trigger_t(0.5),
                    );
                    put(&mut zap, "count", Json::Num(caps.lightning_count as f64));
                    put(&mut zap, "skip_if_impossible", Json::Bool(true));
                    steps.push(zap);
                    opener_anchor_id = Some("opener_zap".to_owned());
                }
                phases.push(TacticalPhaseSpec {
                    window: "0:00–0:08".to_owned(),
                    title: "Opening Split-Zap Clear".to_owned(),
                    action: decision.opener.summary.clone(),
                    trigger: "Split Lightning across priority AD/Sweeper clusters before air line"
                        .to_owned(),
                });
            }
        }
        OpenerKind::CloneBlimp | OpenerKind::LogLauncher | OpenerKind::DirectSmash => {
            // Coordinated with main-push siege & funnel phase below.
            phases.push(TacticalPhaseSpec {
                window: format!("0:00–0:{:02}", (14.0 * tempo).round() as u32),
                title: match decision.opener.kind {
                    OpenerKind::CloneBlimp => "Sweeper-Safe Blimp Funnel".to_owned(),
                    OpenerKind::LogLauncher => "Log Launcher Axis Funnel".to_owned(),
                    _ => "L-Shape Entry Funnel".to_owned(),
                },
                action: decision.opener.summary.clone(),
                trigger: decision.funnel.rationale.clone(),
            });
        }
    }

    // Secondary Flame Flinger (e.g. inside Fireball Warden): deploy early (t <= 8s)
    // at the safest `flinger_deploy_pos` with 1 test unit so it clears its corner
    // and releases CC cargo well before 180s.
    if remaining.get("Flame Flinger").copied().unwrap_or(0) > 0 {
        remaining.insert("Flame Flinger".to_owned(), 0);
        let ff_anchor = decision
            .flinger_deploy_pos
            .map(deploy_point_anchor)
            .unwrap_or_else(|| "edge:funnel".to_owned());
        if let Some(test_unit) = take_flinger_test_unit(&mut remaining, &mut cleanup_reserved) {
            let mut test = step_obj(
                "early_flinger_test",
                "deploy",
                &test_unit,
                &ff_anchor,
                "funnel",
                trigger_t(3.0 + react),
            );
            put(&mut test, "count", Json::Num(1.0));
            steps.push(test);
        }
        let mut ff = step_obj(
            "early_flame_flinger",
            "deploy",
            "Flame Flinger",
            &ff_anchor,
            "funnel",
            trigger_t(4.2 + react),
        );
        put(&mut ff, "count", Json::Num(1.0));
        steps.push(ff);
    }

    // =========================================================================
    // PHASE 2: COMPLEMENTARY FLANK FUNNEL (+ LALO KILL-SQUAD IF DIRECT SMASH)
    // =========================================================================
    let is_lalo_direct_smash = decision.opener.kind == OpenerKind::DirectSmash
        && caps.is_air
        && (remaining.get("Lava Hound").copied().unwrap_or(0) > 0
            || (caps.healer_count >= 3 && remaining.get("Balloon").copied().unwrap_or(0) >= 12));

    let funnel_delay = match decision.opener.kind {
        OpenerKind::RcInvisCharge => 2.5 + react,
        OpenerKind::FireballWarden => {
            if pending_fb_redeploy {
                1.5 + react
            } else {
                3.0 + react
            }
        }
        OpenerKind::QueenCharge => 16.0 * tempo,
        OpenerKind::FlameFlinger => 12.0 * tempo,
        _ => 1.0 + react,
    };
    let funnel_when = match &opener_anchor_id {
        Some(anchor) => trigger_after(anchor, funnel_delay),
        None => trigger_t(0.5),
    };
    let mut funnel_anchor: Option<String> = opener_anchor_id.clone();

    // In DirectSmash LaLo, send Ice Golem first to tank for the hero kill-squad
    // BEFORE deploying Lava Hounds + Balloons.
    let mut ks_tank_id: Option<String> = None;
    if is_lalo_direct_smash {
        if let Some(ig) = remaining.get_mut("Ice Golem") {
            if *ig > 0 {
                let c = *ig;
                *ig = 0;
                let mut st = step_obj(
                    "funnel_lalo_ig",
                    "deploy",
                    "Ice Golem",
                    "edge:funnel",
                    "funnel",
                    funnel_when.clone(),
                );
                put(&mut st, "count", Json::Num(c as f64));
                steps.push(st);
                ks_tank_id = Some("funnel_lalo_ig".to_owned());
                funnel_anchor = Some("funnel_lalo_ig".to_owned());
            }
        }
    }

    // Deploy a funneling hero on the opposite flank (`edge:funnel`) to carve the L.
    // Prioritize Archer Queen FIRST when she carries Giant Arrow and a multi-target
    // ray exists, deploying her at the exact exterior `giant_arrow_deploy_pos`!
    let prioritize_aq_arrow = !is_lalo_direct_smash
        && caps.has_giant_arrow
        && !deployed_heroes.iter().any(|h| h == "Archer Queen")
        && decision.giant_arrow_deploy_pos.is_some();
    let funnel_hero_order = if prioritize_aq_arrow {
        [
            "Archer Queen",
            "Barbarian King",
            "Dragon Duke",
            "Minion Prince",
        ]
    } else {
        [
            "Barbarian King",
            "Dragon Duke",
            "Archer Queen",
            "Minion Prince",
        ]
    };
    let funnel_hero_when = match &ks_tank_id {
        Some(id) => trigger_after(id, 0.4),
        None => funnel_when.clone(),
    };
    // A paired opening already placed both heroes. Its push waits for the Arrow.
    for candidate_hero in funnel_hero_order
        .into_iter()
        .filter(|_| decision.paired_duke.is_none())
    {
        if caps.has_hero(candidate_hero) && !deployed_heroes.iter().any(|h| h == candidate_hero) {
            let fh_anchor = if candidate_hero == "Archer Queen" && prioritize_aq_arrow {
                decision
                    .giant_arrow_deploy_pos
                    .map(deploy_point_anchor)
                    .unwrap_or_else(|| "edge:funnel".to_owned())
            } else {
                "edge:funnel".to_owned()
            };
            let mut fh = step_obj(
                "funnel_hero",
                "deploy",
                candidate_hero,
                &fh_anchor,
                "funnel",
                funnel_hero_when.clone(),
            );
            put(&mut fh, "count", Json::Num(1.0));
            steps.push(fh);
            deployed_heroes.push(candidate_hero.to_owned());
            funnel_anchor = Some("funnel_hero".to_owned());

            // Fire Queen's Giant Arrow if she's the funnel hero and has Giant Arrow.
            if candidate_hero == "Archer Queen" && caps.has_giant_arrow {
                let mut ga = step_obj(
                    "funnel_giant_arrow",
                    "ability",
                    "Archer Queen",
                    "unit:Archer Queen",
                    "funnel",
                    trigger_after("funnel_hero", 1.0 + 0.5 * react),
                );
                put(&mut ga, "equipment", array([string("Giant Arrow")]));
                let ga_aim = if decision.giant_arrow_deploy_pos.is_some() {
                    "building:ad"
                } else {
                    "arrow"
                };
                put(&mut ga, "aim", string(ga_aim));
                steps.push(ga);
            }
            // Fire Dragon Duke's Rocket Backpack if equipped on flank funnel.
            if candidate_hero == "Dragon Duke" && caps.has_rocket_backpack {
                let mut rb = step_obj(
                    "funnel_duke_backpack",
                    "ability",
                    "Dragon Duke",
                    "unit:Dragon Duke",
                    "funnel",
                    trigger_after("funnel_hero", 1.5 + react),
                );
                put(&mut rb, "equipment", array([string("Rocket Backpack")]));
                steps.push(rb);
                duke_backpack_emitted = true;
            }
            break;
        }
    }

    // Complete DirectSmash LaLo hero kill-squad (Archer Queen + Healers + Wall Breakers)
    // BEFORE Lava Hounds + Balloons launch in Phase 3.
    if is_lalo_direct_smash {
        let ks_ref = funnel_anchor
            .clone()
            .unwrap_or_else(|| "funnel_hero".to_owned());
        if caps.has_hero("Archer Queen") && !deployed_heroes.iter().any(|h| h == "Archer Queen") {
            let mut aq = step_obj(
                "funnel_lalo_queen",
                "deploy",
                "Archer Queen",
                "edge:funnel",
                "funnel",
                trigger_after(&ks_ref, 0.7 + 0.3 * react),
            );
            put(&mut aq, "count", Json::Num(1.0));
            steps.push(aq);
            deployed_heroes.push("Archer Queen".to_owned());
        }
        if let Some(h) = remaining.get_mut("Healer") {
            if *h > 0 {
                let c = *h;
                *h = 0;
                let mut hs = step_obj(
                    "funnel_lalo_healers",
                    "deploy",
                    "Healer",
                    "edge:funnel",
                    "funnel",
                    trigger_after(&ks_ref, 1.3 + 0.4 * react),
                );
                put(&mut hs, "count", Json::Num(c as f64));
                put(&mut hs, "spread", Json::Num(0.8));
                steps.push(hs);
            }
        }
        for wb_name in ["Super Wall Breaker", "Wall Breaker"] {
            if let Some(wb_count) = remaining.get_mut(wb_name) {
                if *wb_count > 0 {
                    let c = *wb_count;
                    *wb_count = 0;
                    let id = if wb_name == "Super Wall Breaker" {
                        "breach_swb"
                    } else {
                        "breach_wb"
                    };
                    let mut wb = step_obj(
                        id,
                        "deploy",
                        wb_name,
                        "edge:funnel",
                        "funnel",
                        trigger_after(&ks_ref, 0.6),
                    );
                    put(&mut wb, "count", Json::Num(c as f64));
                    put(&mut wb, "spread", Json::Num(1.5));
                    steps.push(wb);
                }
            }
        }
    }

    // Small dedicated funnel troops (Baby Dragon / Super Barbarian / Siege Barracks).
    let mut funnel_troop_idx = 0usize;
    for name in ["Baby Dragon", "Super Barbarian"] {
        if let Some(count) = remaining.get_mut(name) {
            if *count > 0 {
                let send = (*count).min(if name == "Baby Dragon" { 1 } else { 2 });
                *count -= send;
                let id = format!("funnel_troop_{funnel_troop_idx}");
                let mut ft = step_obj(
                    &id,
                    "deploy",
                    name,
                    if funnel_troop_idx.is_multiple_of(2) {
                        "edge:left"
                    } else {
                        "edge:right"
                    },
                    "funnel",
                    funnel_when.clone(),
                );
                put(&mut ft, "count", Json::Num(send as f64));
                steps.push(ft);
                if !is_lalo_direct_smash {
                    funnel_anchor = Some(id);
                }
                funnel_troop_idx += 1;
            }
        }
    }
    if let Some(sb) = remaining.get_mut("Siege Barracks") {
        if *sb > 0 {
            *sb = 0;
            let mut sbs = step_obj(
                "funnel_siege_barracks",
                "deploy",
                "Siege Barracks",
                "edge:funnel",
                "funnel",
                funnel_when.clone(),
            );
            put(&mut sbs, "count", Json::Num(1.0));
            steps.push(sbs);
            funnel_anchor = Some("funnel_siege_barracks".to_owned());
        }
    }

    if let Some(breach) = &decision.breach {
        phases.push(TacticalPhaseSpec {
            window: format!(
                "0:{:02}–0:{:02}",
                (14.0 * tempo).round() as u32,
                (26.0 * tempo).round() as u32
            ),
            title: "Funnel & Core Wall Breach".to_owned(),
            action: format!("{}; {}", decision.funnel.rationale, breach.rationale),
            trigger: "Send Wall Breakers 0.6s behind lead tanks on main entry".to_owned(),
        });
    }

    // =========================================================================
    // PHASE 3: MAIN PUSH + SIEGE + REMAINING HEROES
    // =========================================================================
    // Hold Headhunters out of the opening frontline blob for reactive hero contact.
    let headhunter_count = remaining.remove("Headhunter").unwrap_or(0);

    let main_delay = if is_lalo_direct_smash {
        12.0 * tempo
    } else {
        match decision.opener.kind {
            OpenerKind::RcInvisCharge => 3.5 * tempo,
            OpenerKind::FireballWarden => 4.0 * tempo,
            OpenerKind::QueenCharge => 18.0 * tempo,
            OpenerKind::FlameFlinger => 6.0 * tempo,
            _ => 5.5 * tempo,
        }
    };
    let main_when = match &funnel_anchor {
        Some(a) => trigger_after(a, main_delay),
        None => trigger_t(6.0 * tempo),
    };
    let main_when = match rc_release {
        Some(ready) => trigger_all(vec![main_when, ready]),
        None => main_when,
    };
    let mut main_start_id: Option<String> = None;
    let mut blimp_step_id: Option<String> = None;

    let emit_main_siege = |steps: &mut Vec<Json>,
                           remaining: &mut BTreeMap<String, i64>,
                           blimp_step_id: &mut Option<String>,
                           when: Json| {
        if let Some(siege) = &caps.siege {
            if let Some(sc) = remaining.get_mut(siege) {
                if *sc > 0 {
                    *sc = 0;
                    let mut sg = step_obj("main_siege", "deploy", siege, "edge:main", "main", when);
                    put(&mut sg, "count", Json::Num(1.0));
                    steps.push(sg);
                    if siege == "Battle Blimp" {
                        *blimp_step_id = Some("main_siege".to_owned());
                        let mut triggers = Vec::new();
                        let mut near_th = object();
                        put(&mut near_th, "near_th", string("Battle Blimp"));
                        put(&mut near_th, "r", Json::Num(4.5));
                        triggers.push(near_th);
                        triggers.push(trigger_hp_below("Battle Blimp", 0.28));
                        if decision.opener.kind == OpenerKind::CloneBlimp
                            && decision.opener.target_key != "th"
                        {
                            let flight_dist = (decision.opener.target_pos.0
                                - decision.opener.deploy_pos.0)
                                .hypot(decision.opener.target_pos.1 - decision.opener.deploy_pos.1);
                            let flight_s = (flight_dist / 2.25).clamp(3.0, 16.0);
                            triggers.push(trigger_after("main_siege", flight_s));
                        }
                        let mut rel = step_obj(
                            "blimp_release",
                            "release_siege",
                            "Battle Blimp",
                            "unit:Battle Blimp",
                            "main",
                            trigger_any(triggers),
                        );
                        put(&mut rel, "skip_if_impossible", Json::Bool(true));
                        steps.push(rel);
                    }
                }
            }
        }
    };

    if !caps.is_air {
        // ---------------------------------------------------------------------
        // GROUND MAIN PUSH (tight parallel offsets anchored to `main_start_id`):
        //   t0          : Ice Golem / lead tanks (RR, Meteor Golem, Super Yeti,
        //                 Electro Titan, Thrower)
        //   t0 + 0.6s   : Super Wall Breaker / Wall Breaker (tanked!)
        //   t0 + 1.0s   : Coco Balloons (if Healers present)
        //   t0 + 1.2..2.0s : Grand Warden + Healers + Druid + AW + Siege
        //   t0 + 2.0..2.8s : AQ / BK / MP / DD / RC (+ recalled RC redeploy)
        //   t0 + 2.8..3.5s : Fast melee DPS (Valkyrie) AFTER tanks absorb aggro
        //   Reactive    : Headhunter held for defending hero contact
        // ---------------------------------------------------------------------
        let tank_order = [
            "Ice Golem",
            "Root Rider",
            "Meteor Golem",
            "Super Yeti",
            "Electro Titan",
            "Thrower",
        ];
        let mut tank_slot = 0usize;
        let has_frontline_tank = ["Ice Golem", "Root Rider", "Meteor Golem", "Super Yeti"]
            .iter()
            .any(|t| remaining.get(*t).copied().unwrap_or(0) > 0);
        for tank in tank_order {
            if let Some(count) = remaining.get_mut(tank) {
                if *count > 0 {
                    let c = *count;
                    *count = 0;
                    // Pro CWL anti-trap discipline: when Ice Golems / lead tanks are already out
                    // front clearing frontline Spring Traps & Funnel Teslas, split large Thrower
                    // packs (>= 6) into 2 staggered waves (+1.6s and +3.2s) so no single frontline
                    // Spring Trap or Giant Bomb stack deletes the whole pack at once!
                    if tank == "Thrower"
                        && c >= 6
                        && has_frontline_tank
                        && skill_tier != TacticalSkillTier::Casual
                    {
                        let wave1 = c / 2;
                        let wave2 = c - wave1;
                        let when1 = match &main_start_id {
                            Some(anchor) => trigger_after(anchor, 1.6 + 0.2 * react),
                            None => main_when.clone(),
                        };
                        let mut st1 = step_obj(
                            "main_lead_thrower_w1",
                            "deploy",
                            tank,
                            "edge:main",
                            "main",
                            when1,
                        );
                        put(&mut st1, "count", Json::Num(wave1 as f64));
                        put(&mut st1, "spread", Json::Num(3.0));
                        put(&mut st1, "primary", Json::Bool(true));
                        steps.push(st1);

                        let when2 = match &main_start_id {
                            Some(anchor) => trigger_after(anchor, 3.2 + 0.3 * react),
                            None => trigger_after("main_lead_thrower_w1", 1.6),
                        };
                        let mut st2 = step_obj(
                            "main_lead_thrower_w2",
                            "deploy",
                            tank,
                            "edge:main",
                            "main",
                            when2,
                        );
                        put(&mut st2, "count", Json::Num(wave2 as f64));
                        put(&mut st2, "spread", Json::Num(2.8));
                        put(&mut st2, "primary", Json::Bool(true));
                        steps.push(st2);
                        tank_slot += 1;
                        continue;
                    }
                    let id = format!("main_lead_{}", tank.to_ascii_lowercase().replace(' ', "_"));
                    let when = match &main_start_id {
                        Some(anchor) => trigger_after(anchor, 0.35 * tank_slot as f64),
                        None => main_when.clone(),
                    };
                    let mut st = step_obj(&id, "deploy", tank, "edge:main", "main", when);
                    put(&mut st, "count", Json::Num(c as f64));
                    put(&mut st, "spread", Json::Num(2.5));
                    put(&mut st, "primary", Json::Bool(true));
                    steps.push(st);
                    if main_start_id.is_none() {
                        main_start_id = Some(id);
                    }
                    tank_slot += 1;
                }
            }
        }

        // Fallback lead combat step if a ground army has none of `tank_order` (e.g. QC Hybrid).
        if main_start_id.is_none() {
            let lead_opt = remaining
                .iter()
                .filter(|(n, &c)| {
                    c > 0
                        && !is_siege(n)
                        && !matches!(
                            n.as_str(),
                            "Healer"
                                | "Super Wall Breaker"
                                | "Wall Breaker"
                                | "Apprentice Warden"
                                | "Valkyrie"
                                | "Rocket Balloon"
                        )
                })
                .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                .map(|(k, &v)| (k.clone(), v));
            if let Some((name, count)) = lead_opt {
                remaining.insert(name.clone(), 0);
                let mut st = step_obj(
                    "main_wave_lead",
                    "deploy",
                    &name,
                    "edge:main",
                    "main",
                    main_when.clone(),
                );
                put(&mut st, "count", Json::Num(count as f64));
                put(&mut st, "spread", Json::Num(2.5));
                put(&mut st, "primary", Json::Bool(true));
                steps.push(st);
                main_start_id = Some("main_wave_lead".to_owned());
            }
        }

        // Pro CWL anti-Small-Bomb Wall-Breaker discipline:
        // 1. Send 1 cheap ground trap-tester right ahead of the SWB to pop exterior Small Bombs.
        // 2. Stagger multi-SWB drops (+0.9s lead, +3.2s follow-up after Small Bomb 0.56s fuse)
        //    so a single exterior Small Bomb can NEVER wipe out every Wall Breaker at once!
        let breach_anchor = decision
            .breach_deploy_pos
            .map(deploy_point_anchor)
            .unwrap_or_else(|| "edge:main".to_owned());
        let has_wbs = remaining.get("Super Wall Breaker").copied().unwrap_or(0) > 0
            || remaining.get("Wall Breaker").copied().unwrap_or(0) > 0;
        if has_wbs && skill_tier != TacticalSkillTier::Casual {
            if let Some(tester) = take_flinger_test_unit(&mut remaining, &mut cleanup_reserved) {
                let is_ground_tester = !matches!(tester.as_str(), "Balloon" | "Minion");
                if is_ground_tester {
                    let test_when = match &main_start_id {
                        Some(anchor) => trigger_after(anchor, 0.25),
                        None => main_when.clone(),
                    };
                    let mut tt = step_obj(
                        "breach_sb_tester",
                        "deploy",
                        &tester,
                        &breach_anchor,
                        "main",
                        test_when,
                    );
                    put(&mut tt, "count", Json::Num(1.0));
                    steps.push(tt);
                } else {
                    *remaining.entry(tester).or_insert(0) += 1;
                }
            }
        }
        for wb_name in ["Super Wall Breaker", "Wall Breaker"] {
            if let Some(wb_count) = remaining.get_mut(wb_name) {
                if *wb_count > 0 {
                    let c = *wb_count;
                    *wb_count = 0;
                    let id = if wb_name == "Super Wall Breaker" {
                        "breach_swb"
                    } else {
                        "breach_wb"
                    };
                    if c >= 2 && skill_tier != TacticalSkillTier::Casual {
                        let when1 = match &main_start_id {
                            Some(anchor) => trigger_after(anchor, 0.6),
                            None => main_when.clone(),
                        };
                        let mut wb1 =
                            step_obj(id, "deploy", wb_name, &breach_anchor, "main", when1);
                        put(&mut wb1, "count", Json::Num(1.0));
                        steps.push(wb1);

                        let when2 = match &main_start_id {
                            Some(anchor) => trigger_after(anchor, 3.0),
                            None => trigger_after(id, 2.4),
                        };
                        let mut wb2 = step_obj(
                            &format!("{id}_followup"),
                            "deploy",
                            wb_name,
                            &breach_anchor,
                            "main",
                            when2,
                        );
                        put(&mut wb2, "count", Json::Num((c - 1) as f64));
                        put(&mut wb2, "spread", Json::Num(1.5));
                        steps.push(wb2);
                    } else {
                        let when = match &main_start_id {
                            Some(anchor) => trigger_after(anchor, 0.6),
                            None => main_when.clone(),
                        };
                        let mut wb = step_obj(id, "deploy", wb_name, &breach_anchor, "main", when);
                        put(&mut wb, "count", Json::Num(c as f64));
                        put(&mut wb, "spread", Json::Num(1.5));
                        steps.push(wb);
                    }
                }
            }
        }

        // Pro CWL Invis Spell Tower Pre-Trigger: when a visible Invis Tower sits on the base,
        // peel 1 spare Balloon (or ground/air scout troop if no spare Loons exist) toward the
        // Invis Tower early to burn its 4.5s cloak before main commit!
        if let Some(invis_pos) = decision.invis_pretrigger_pos {
            let scout_unit = if remaining.get("Balloon").copied().unwrap_or(0) >= 2 {
                *remaining.get_mut("Balloon").unwrap() -= 1;
                Some("Balloon".to_owned())
            } else {
                let mut picked = None;
                for name in ["Minion", "Super Barbarian", "Archer", "Goblin"] {
                    if let Some(c) = remaining.get_mut(name) {
                        if *c > 0 {
                            *c -= 1;
                            picked = Some(name.to_owned());
                            break;
                        }
                    }
                }
                picked
            };
            if let Some(unit_name) = scout_unit {
                let when = match &main_start_id {
                    Some(anchor) => trigger_after(anchor, 4.5),
                    None => main_when.clone(),
                };
                let anchor_str = deploy_point_anchor(invis_pos);
                let mut scout = step_obj(
                    "main_invis_pretrigger",
                    "deploy",
                    &unit_name,
                    &anchor_str,
                    "funnel",
                    when,
                );
                put(&mut scout, "count", Json::Num(1.0));
                steps.push(scout);
            }
        }

        // t0 + 1.0s: Ground-army Coco Balloons ahead of Healers to catch SAMs.
        if caps.healer_count > 0 {
            if let Some(loons) = remaining.get_mut("Balloon") {
                if *loons > 0 && *loons <= 4 {
                    let c = *loons;
                    *loons = 0;
                    let when = match &main_start_id {
                        Some(anchor) => trigger_after(anchor, 1.0),
                        None => main_when.clone(),
                    };
                    let mut coco = step_obj(
                        "main_coco_loons",
                        "deploy",
                        "Balloon",
                        "edge:main",
                        "main",
                        when,
                    );
                    put(&mut coco, "count", Json::Num(c as f64));
                    put(&mut coco, "spread", Json::Num(1.5));
                    steps.push(coco);
                }
            }
        }

        // t0 + 1.2..2.0s: Grand Warden (or recalled Fireball Warden + Healers) + Healers + Druid + AW + Siege.
        if pending_fb_redeploy {
            let when = match &main_start_id {
                Some(anchor) => trigger_all(vec![
                    trigger_after("opener_fb_recall", 1.2 + react),
                    trigger_after(anchor, 1.0),
                ]),
                None => trigger_after("opener_fb_recall", 1.5 + react),
            };
            let mut redep = step_obj(
                "main_fb_redeploy",
                "redeploy",
                "Grand Warden",
                "edge:main",
                "main",
                when,
            );
            put(&mut redep, "recall_from", string("opener_fb_recall"));
            put(&mut redep, "skip_if_impossible", Json::Bool(true));
            steps.push(redep);
        } else if caps.has_hero("Grand Warden")
            && !deployed_heroes.iter().any(|h| h == "Grand Warden")
        {
            let when = match &main_start_id {
                Some(anchor) => trigger_after(anchor, 1.2),
                None => main_when.clone(),
            };
            let mut gw = step_obj(
                "main_hero_warden",
                "deploy",
                "Grand Warden",
                "edge:main",
                "main",
                when,
            );
            put(&mut gw, "count", Json::Num(1.0));
            steps.push(gw);
            deployed_heroes.push("Grand Warden".to_owned());
        }
        if let Some(h) = remaining.get_mut("Healer") {
            if *h > 0 {
                let c = *h;
                *h = 0;
                let when = match &main_start_id {
                    Some(anchor) => trigger_after(anchor, 1.4),
                    None => main_when.clone(),
                };
                let mut hs = step_obj(
                    "main_healers",
                    "deploy",
                    "Healer",
                    "edge:main",
                    "main",
                    when,
                );
                put(&mut hs, "count", Json::Num(c as f64));
                put(&mut hs, "spread", Json::Num(1.2));
                steps.push(hs);
            }
        }
        if let Some(dr) = remaining.get_mut("Druid") {
            if *dr > 0 {
                let c = *dr;
                *dr = 0;
                let when = match &main_start_id {
                    Some(anchor) => trigger_after(anchor, 1.5),
                    None => main_when.clone(),
                };
                let mut st = step_obj(
                    "main_wave_druid",
                    "deploy",
                    "Druid",
                    "edge:main",
                    "main",
                    when,
                );
                put(&mut st, "count", Json::Num(c as f64));
                put(&mut st, "spread", Json::Num(2.0));
                put(&mut st, "primary", Json::Bool(true));
                steps.push(st);
                if main_start_id.is_none() {
                    main_start_id = Some("main_wave_druid".to_owned());
                }
            }
        }
        if let Some(aw) = remaining.get_mut("Apprentice Warden") {
            if *aw > 0 {
                let c = *aw;
                *aw = 0;
                let when = match &main_start_id {
                    Some(anchor) => trigger_after(anchor, 1.6),
                    None => main_when.clone(),
                };
                let mut st = step_obj(
                    "main_wave_apprentice_warden",
                    "deploy",
                    "Apprentice Warden",
                    "edge:main",
                    "main",
                    when,
                );
                put(&mut st, "count", Json::Num(c as f64));
                put(&mut st, "spread", Json::Num(1.5));
                put(&mut st, "primary", Json::Bool(true));
                steps.push(st);
                if main_start_id.is_none() {
                    main_start_id = Some("main_wave_apprentice_warden".to_owned());
                }
            }
        }
        let siege_when = match &main_start_id {
            Some(anchor) => trigger_after(anchor, 1.8),
            None => main_when.clone(),
        };
        emit_main_siege(&mut steps, &mut remaining, &mut blimp_step_id, siege_when);

        // t0 + 2.0..2.8s: Archer Queen / Barbarian King / Minion Prince / Dragon Duke / RC.
        let hero_order = [
            "Archer Queen",
            "Barbarian King",
            "Minion Prince",
            "Dragon Duke",
            "Royal Champion",
        ];
        let mut hero_slot = 0usize;
        let ordered_heroes: Vec<String> = hero_order
            .iter()
            .filter(|&&h| caps.has_hero(h))
            .map(|&h| h.to_owned())
            .chain(
                caps.heroes
                    .iter()
                    .filter(|h| !hero_order.contains(&h.as_str()))
                    .cloned(),
            )
            .collect();
        for hero in ordered_heroes {
            if deployed_heroes.iter().any(|h| h == &hero) {
                continue;
            }
            let id = format!("main_hero_{hero_slot}");
            let offset = (2.0 + 0.25 * hero_slot as f64).min(2.8);
            let when = match &main_start_id {
                Some(anchor) => trigger_after(anchor, offset),
                None => main_when.clone(),
            };
            let mut hs = step_obj(&id, "deploy", &hero, "edge:main", "main", when);
            put(&mut hs, "count", Json::Num(1.0));
            steps.push(hs);
            deployed_heroes.push(hero);
            hero_slot += 1;
        }

        // Recalled RC redeploys AFTER main tanks + Warden + Healers are established.
        if pending_rc_redeploy {
            let when = match &main_start_id {
                Some(anchor) => trigger_all(vec![
                    trigger_after("opener_rc_recall", 2.0 + react),
                    trigger_any(vec![
                        trigger_after(anchor, 2.0 + react),
                        trigger_kv("group_inside", string("main")),
                    ]),
                ]),
                None => trigger_after("opener_rc_recall", 2.0 + react),
            };
            let mut redep = step_obj(
                "main_rc_redeploy",
                "redeploy",
                "Royal Champion",
                "edge:main",
                "main",
                when,
            );
            put(&mut redep, "recall_from", string("opener_rc_recall"));
            put(&mut redep, "skip_if_impossible", Json::Bool(true));
            steps.push(redep);
        }

        // t0 + 2.8..3.5s: Fast melee DPS (Valkyrie), staged Rocket Balloon waves,
        // and any other remaining combat troops.
        if let Some(rl) = remaining.get_mut("Rocket Balloon") {
            let count = *rl;
            if count >= 8 {
                *rl = 0;
                let waves = split_rocket_balloon_waves(count);
                for (w, wave_count) in waves.into_iter().enumerate() {
                    let id = format!("main_wave_rloon_{w}");
                    let edge = if w == 0 {
                        "edge:main"
                    } else if w % 2 == 1 {
                        "edge:left"
                    } else {
                        "edge:right"
                    };
                    let when = match &main_start_id {
                        Some(anchor) if w == 0 => trigger_after(anchor, 2.8 + 0.3 * react),
                        Some(anchor) => trigger_after(anchor, (2.8 + 7.5 * w as f64) * tempo),
                        None => main_when.clone(),
                    };
                    let mut st = step_obj(&id, "deploy", "Rocket Balloon", edge, "main", when);
                    put(&mut st, "count", Json::Num(wave_count as f64));
                    put(&mut st, "spread", Json::Num(if w == 0 { 2.5 } else { 3.5 }));
                    put(&mut st, "primary", Json::Bool(true));
                    steps.push(st);
                    if main_start_id.is_none() {
                        main_start_id = Some(id);
                    }
                }
            }
        }

        let mut remaining_troops: Vec<(String, i64)> = remaining
            .iter()
            .filter(|(name, &c)| c > 0 && !is_siege(name) && name.as_str() != "Healer")
            .map(|(k, &v)| (k.clone(), v))
            .collect();
        remaining_troops.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        for (idx, (name, count)) in remaining_troops.into_iter().enumerate() {
            remaining.insert(name.clone(), 0);
            let id = format!("main_wave_{idx}");
            let when = match &main_start_id {
                Some(anchor) if name == "Valkyrie" => {
                    trigger_after(anchor, (2.9 + 0.4 * react).min(3.5))
                }
                Some(anchor) => trigger_after(anchor, 0.9 + 0.35 * idx as f64),
                None => main_when.clone(),
            };
            let mut st = step_obj(&id, "deploy", &name, "edge:main", "main", when);
            put(&mut st, "count", Json::Num(count as f64));
            put(&mut st, "spread", Json::Num(2.5));
            put(&mut st, "primary", Json::Bool(true));
            steps.push(st);
            if main_start_id.is_none() {
                main_start_id = Some(id);
            }
        }
    } else {
        // ---------------------------------------------------------------------
        // AIR MAIN PUSH (Ice Golem -> Lava Hounds -> first Loon/air wave ->
        // immediate Grand Warden + Siege -> follow-up air waves & heroes)
        // ---------------------------------------------------------------------
        let air_tank_order = ["Ice Golem", "Lava Hound"];
        let mut tank_slot = 0usize;
        for tank in air_tank_order {
            if let Some(count) = remaining.get_mut(tank) {
                if *count > 0 {
                    let c = *count;
                    *count = 0;
                    let id = format!("main_lead_{}", tank.to_ascii_lowercase().replace(' ', "_"));
                    let when = match &main_start_id {
                        Some(anchor) => trigger_after(anchor, 0.4 * tank_slot as f64),
                        None => main_when.clone(),
                    };
                    let mut st = step_obj(&id, "deploy", tank, "edge:main", "main", when);
                    put(&mut st, "count", Json::Num(c as f64));
                    put(&mut st, "spread", Json::Num(3.5));
                    put(&mut st, "primary", Json::Bool(true));
                    steps.push(st);
                    if main_start_id.is_none() {
                        main_start_id = Some(id);
                    }
                    tank_slot += 1;
                }
            }
        }

        // Split large Rocket Balloon packs even in air-dominant armies.
        let mut first_air_wave_id: Option<String> = None;
        if let Some(rl) = remaining.get_mut("Rocket Balloon") {
            let count = *rl;
            if count >= 8 {
                *rl = 0;
                let waves = split_rocket_balloon_waves(count);
                for (w, wave_count) in waves.into_iter().enumerate() {
                    let id = format!("main_wave_rloon_{w}");
                    let edge = if w == 0 {
                        "edge:main"
                    } else if w % 2 == 1 {
                        "edge:left"
                    } else {
                        "edge:right"
                    };
                    let when = match &main_start_id {
                        Some(anchor) if w == 0 => trigger_after(anchor, 0.8),
                        Some(anchor) => trigger_after(anchor, (0.8 + 7.5 * w as f64) * tempo),
                        None => main_when.clone(),
                    };
                    let mut st = step_obj(&id, "deploy", "Rocket Balloon", edge, "main", when);
                    put(&mut st, "count", Json::Num(wave_count as f64));
                    put(&mut st, "spread", Json::Num(3.5));
                    put(&mut st, "primary", Json::Bool(true));
                    steps.push(st);
                    if main_start_id.is_none() {
                        main_start_id = Some(id.clone());
                    }
                    if first_air_wave_id.is_none() {
                        first_air_wave_id = Some(id);
                    }
                }
            }
        }

        // Any leftover Wall Breakers in non-LaLo air builds drop with funnel/main entry.
        for wb_name in ["Super Wall Breaker", "Wall Breaker"] {
            if let Some(wb_count) = remaining.get_mut(wb_name) {
                if *wb_count > 0 {
                    let c = *wb_count;
                    *wb_count = 0;
                    let id = if wb_name == "Super Wall Breaker" {
                        "breach_swb"
                    } else {
                        "breach_wb"
                    };
                    let when = match &funnel_anchor {
                        Some(a) => trigger_after(a, 0.6),
                        None => main_when.clone(),
                    };
                    let mut wb = step_obj(id, "deploy", wb_name, "edge:funnel", "funnel", when);
                    put(&mut wb, "count", Json::Num(c as f64));
                    put(&mut wb, "spread", Json::Num(1.5));
                    steps.push(wb);
                }
            }
        }

        // Pro CWL Invis Spell Tower Pre-Trigger for air armies: peel 1 spare Balloon toward
        // a visible Invis Tower early so its 4.5s cloak expires before Blimp/Dragons arrive!
        if let Some(invis_pos) = decision.invis_pretrigger_pos {
            if let Some(loons) = remaining.get_mut("Balloon") {
                if *loons >= 4 {
                    *loons -= 1;
                    let when = match &main_start_id {
                        Some(anchor) => trigger_after(anchor, 2.5),
                        None => main_when.clone(),
                    };
                    let anchor_str = deploy_point_anchor(invis_pos);
                    let mut scout = step_obj(
                        "air_invis_pretrigger",
                        "deploy",
                        "Balloon",
                        &anchor_str,
                        "funnel",
                        when,
                    );
                    put(&mut scout, "count", Json::Num(1.0));
                    steps.push(scout);
                }
            }
        }

        // Split large Balloon packs (>= 14, e.g. QC LaLo 28-30 Loons or E-Drag 16 Loons)
        // so Grand Warden + Siege launch immediately after the opening Loon wave instead
        // of waiting 6-7s behind 28-Loon tap pacing!
        let mut air_troops: Vec<(String, i64)> = remaining
            .iter()
            .filter(|(name, &c)| c > 0 && !is_siege(name) && name.as_str() != "Healer")
            .map(|(k, &v)| (k.clone(), v))
            .collect();
        air_troops.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        let mut air_waves: Vec<(String, i64)> = Vec::with_capacity(air_troops.len() + 1);
        let mut deferred_loons: Option<i64> = None;
        for (name, count) in air_troops {
            remaining.insert(name.clone(), 0);
            if name == "Balloon" && count >= 14 {
                let first_wave = (count / 2).clamp(6, 10);
                air_waves.push((name, first_wave));
                deferred_loons = Some(count - first_wave);
            } else {
                air_waves.push((name, count));
            }
        }
        if let Some(rem_loons) = deferred_loons {
            if rem_loons > 0 {
                air_waves.push(("Balloon".to_owned(), rem_loons));
            }
        }

        let mut warden_and_siege_emitted = false;
        let emit_warden_and_siege =
            |steps: &mut Vec<Json>,
             remaining: &mut BTreeMap<String, i64>,
             deployed_heroes: &mut Vec<String>,
             blimp_step_id: &mut Option<String>,
             lead_anchor: Option<&str>,
             wave_anchor: Option<&str>| {
                if pending_fb_redeploy {
                    let when = match lead_anchor.or(wave_anchor) {
                        Some(a) => trigger_all(vec![
                            trigger_after("opener_fb_recall", 1.2 + react),
                            trigger_after(a, 1.0),
                        ]),
                        None => trigger_after("opener_fb_recall", 1.5 + react),
                    };
                    let mut redep = step_obj(
                        "main_fb_redeploy",
                        "redeploy",
                        "Grand Warden",
                        "edge:main",
                        "main",
                        when,
                    );
                    put(&mut redep, "recall_from", string("opener_fb_recall"));
                    put(&mut redep, "skip_if_impossible", Json::Bool(true));
                    steps.push(redep);
                } else if caps.has_hero("Grand Warden")
                    && !deployed_heroes.iter().any(|h| h == "Grand Warden")
                {
                    let when = match wave_anchor.or(lead_anchor) {
                        Some(a) => trigger_after(a, 0.2),
                        None => main_when.clone(),
                    };
                    let mut gw = step_obj(
                        "main_hero_warden",
                        "deploy",
                        "Grand Warden",
                        "edge:main",
                        "main",
                        when,
                    );
                    put(&mut gw, "count", Json::Num(1.0));
                    steps.push(gw);
                    deployed_heroes.push("Grand Warden".to_owned());
                }
                let siege_when = match wave_anchor.or(lead_anchor) {
                    Some(a) => trigger_after(a, 0.4),
                    None => main_when.clone(),
                };
                emit_main_siege(steps, remaining, blimp_step_id, siege_when);
            };

        for (idx, (name, count)) in air_waves.into_iter().enumerate() {
            let id = format!("main_wave_{idx}");
            let when = if idx == 0 {
                match &main_start_id {
                    Some(anchor) => trigger_after(anchor, 0.6),
                    None => main_when.clone(),
                }
            } else if let Some(first_id) = &first_air_wave_id {
                trigger_after(first_id, 0.7 + 0.45 * (idx - 1) as f64)
            } else {
                match &main_start_id {
                    Some(anchor) => trigger_after(anchor, 0.6 + 0.45 * idx as f64),
                    None => main_when.clone(),
                }
            };
            let mut st = step_obj(&id, "deploy", &name, "edge:main", "main", when);
            put(&mut st, "count", Json::Num(count as f64));
            put(&mut st, "spread", Json::Num(3.5));
            put(&mut st, "primary", Json::Bool(true));
            steps.push(st);
            if main_start_id.is_none() {
                main_start_id = Some(id.clone());
            }
            if first_air_wave_id.is_none() {
                first_air_wave_id = Some(id.clone());
            }
            if !warden_and_siege_emitted {
                emit_warden_and_siege(
                    &mut steps,
                    &mut remaining,
                    &mut deployed_heroes,
                    &mut blimp_step_id,
                    main_start_id.as_deref(),
                    first_air_wave_id.as_deref(),
                );
                warden_and_siege_emitted = true;
            }
        }

        if !warden_and_siege_emitted {
            emit_warden_and_siege(
                &mut steps,
                &mut remaining,
                &mut deployed_heroes,
                &mut blimp_step_id,
                main_start_id.as_deref(),
                first_air_wave_id.as_deref(),
            );
        }

        if let Some(h) = remaining.get_mut("Healer") {
            if *h > 0 {
                let c = *h;
                *h = 0;
                let when = match &main_start_id {
                    Some(anchor) => trigger_after(anchor, 1.5),
                    None => main_when.clone(),
                };
                let mut hs = step_obj(
                    "main_healers",
                    "deploy",
                    "Healer",
                    "edge:main",
                    "main",
                    when,
                );
                put(&mut hs, "count", Json::Num(c as f64));
                put(&mut hs, "spread", Json::Num(1.5));
                steps.push(hs);
            }
        }

        let mut hero_slot = 0usize;
        for hero in &caps.heroes {
            if deployed_heroes.iter().any(|h| h == hero) {
                continue;
            }
            let id = format!("main_hero_{hero_slot}");
            let when = match &main_start_id {
                Some(anchor) => trigger_after(anchor, 1.9 + 0.3 * hero_slot as f64),
                None => main_when.clone(),
            };
            let mut hs = step_obj(&id, "deploy", hero, "edge:main", "main", when);
            put(&mut hs, "count", Json::Num(1.0));
            steps.push(hs);
            deployed_heroes.push(hero.clone());
            hero_slot += 1;
        }

        if pending_rc_redeploy {
            let when = match &main_start_id {
                Some(anchor) => trigger_all(vec![
                    trigger_after("opener_rc_recall", 2.0 + react),
                    trigger_any(vec![
                        trigger_after(anchor, 2.0 + react),
                        trigger_kv("group_inside", string("main")),
                    ]),
                ]),
                None => trigger_after("opener_rc_recall", 2.0 + react),
            };
            let mut redep = step_obj(
                "main_rc_redeploy",
                "redeploy",
                "Royal Champion",
                "edge:main",
                "main",
                when,
            );
            put(&mut redep, "recall_from", string("opener_rc_recall"));
            put(&mut redep, "skip_if_impossible", Json::Bool(true));
            steps.push(redep);
        }
    }

    // Reactive Headhunter reserve (enemy hero / CC contact or late mid-push fallback).
    if headhunter_count > 0 {
        if let Some(anchor) = &main_start_id {
            let mut hh = step_obj(
                "main_headhunters",
                "deploy",
                "Headhunter",
                "edge:main",
                "main",
                trigger_any(vec![
                    trigger_all(vec![
                        trigger_after(anchor, 4.0),
                        trigger_kv("defenders_near", string("main")),
                    ]),
                    trigger_after(anchor, 18.0 * tempo),
                ]),
            );
            put(&mut hh, "count", Json::Num(headhunter_count as f64));
            put(&mut hh, "spread", Json::Num(1.2));
            steps.push(hh);
        } else {
            let mut hh = step_obj(
                "main_wave_headhunter",
                "deploy",
                "Headhunter",
                "edge:main",
                "main",
                main_when.clone(),
            );
            put(&mut hh, "count", Json::Num(headhunter_count as f64));
            put(&mut hh, "primary", Json::Bool(true));
            steps.push(hh);
            main_start_id = Some("main_wave_headhunter".to_owned());
        }
    }

    let main_ref = match main_start_id.clone() {
        Some(id) => id,
        None => {
            // Fall back to the first emitted main-group deploy step (or any deploy step)
            // so dependent Phase 4/5 steps never reference a missing `"main_wave_0"` ID.
            let fallback_idx = steps
                .iter()
                .position(|s| {
                    s.get("action").and_then(Json::opt_str) == Some("deploy")
                        && s.get("group").and_then(Json::opt_str) == Some("main")
                })
                .or_else(|| {
                    steps
                        .iter()
                        .position(|s| s.get("action").and_then(Json::opt_str) == Some("deploy"))
                });
            if let Some(idx) = fallback_idx {
                put(&mut steps[idx], "primary", Json::Bool(true));
                steps[idx]
                    .get("id")
                    .and_then(Json::opt_str)
                    .unwrap_or("main_wave_0")
                    .to_owned()
            } else {
                "main_wave_0".to_owned()
            }
        }
    };
    phases.push(TacticalPhaseSpec {
        window: format!(
            "0:{:02}–1:{:02}",
            (26.0 * tempo).round() as u32,
            (20.0 * tempo).round() as u32
        ),
        title: format!("Main Push ({} Entry)", compass_label(decision.main_angle)),
        action: decision.entry_rationale.clone(),
        trigger:
            "Deploy tanks -> tanked WBs -> parallel Warden/Healers/Siege -> heroes -> fast DPS"
                .to_owned(),
    });

    // =========================================================================
    // PHASE 4: REACTIVE CORE SPELLS & TACTICAL HERO EQUIPMENT ABILITIES
    // =========================================================================
    let has_opener_fireball = steps
        .iter()
        .any(|s| s.get("id").and_then(Json::opt_str) == Some("opener_fireball"));
    if (caps.has_eternal_tome || caps.has_heroic_torch) && !has_opener_fireball {
        let tome_when = if let Some(blimp_id) = &blimp_step_id {
            trigger_any(vec![
                trigger_after(blimp_id, 2.5 + 0.5 * react),
                trigger_kv("heavy_fire", string("Battle Blimp")),
                trigger_hp_below("Battle Blimp", 0.72),
            ])
        } else {
            trigger_all(vec![
                trigger_kv("group_inside", string("main")),
                trigger_after(&main_ref, 11.5 * tempo),
                trigger_any(vec![
                    trigger_kv("destruction", Json::Num(28.0)),
                    trigger_near_th("main", 9.5),
                    trigger_after(&main_ref, 14.0 * tempo),
                ]),
            ])
        };
        let step_id = if caps.has_eternal_tome {
            "core_warden_tome"
        } else {
            "core_warden_torch"
        };
        let mut equip_list = Vec::new();
        if caps.has_eternal_tome {
            equip_list.push(string("Eternal Tome"));
        }
        if caps.has_heroic_torch {
            equip_list.push(string("Heroic Torch"));
        }
        let mut tome = step_obj(
            step_id,
            "ability",
            "Grand Warden",
            "group:main",
            "main",
            tome_when,
        );
        put(&mut tome, "equipment", Json::Arr(equip_list));
        put(&mut tome, "skip_if_impossible", Json::Bool(true));
        steps.push(tome);
    }

    // Tactical core equipment activations for BK (EQ Boots + Spiky Ball), MP (Dark Orb),
    // RC (Rocket Spear), and Dragon Duke (Rocket Backpack core dive).
    if caps.has_hero("Barbarian King") && (caps.has_eq_boots || caps.has_spiky_ball) {
        let mut bk_eq = Vec::new();
        if caps.has_eq_boots {
            bk_eq.push(string("Earthquake Boots"));
        }
        if caps.has_spiky_ball {
            bk_eq.push(string("Spiky Ball"));
        }
        let mut bk_ab = step_obj(
            "core_bk_ability",
            "ability",
            "Barbarian King",
            "unit:Barbarian King",
            "main",
            trigger_any(vec![
                trigger_all(vec![
                    trigger_kv("inside", string("Barbarian King")),
                    trigger_after(&main_ref, 7.0 * tempo),
                ]),
                trigger_all(vec![
                    trigger_kv("inside", string("Barbarian King")),
                    trigger_hp_below("Barbarian King", 0.62),
                ]),
                trigger_hp_below("Barbarian King", 0.35),
            ]),
        );
        put(&mut bk_ab, "equipment", Json::Arr(bk_eq));
        put(&mut bk_ab, "skip_if_impossible", Json::Bool(true));
        steps.push(bk_ab);
    }
    if caps.has_hero("Minion Prince") && caps.has_dark_orb {
        let mut mp_ab = step_obj(
            "core_mp_dark_orb",
            "ability",
            "Minion Prince",
            "unit:Minion Prince",
            "main",
            trigger_any(vec![
                trigger_all(vec![
                    trigger_kv("group_inside", string("main")),
                    trigger_after(&main_ref, 7.5 * tempo),
                ]),
                trigger_hp_below("Minion Prince", 0.65),
            ]),
        );
        put(&mut mp_ab, "equipment", array([string("Dark Orb")]));
        put(&mut mp_ab, "skip_if_impossible", Json::Bool(true));
        steps.push(mp_ab);
    }
    if caps.has_hero("Royal Champion") && caps.has_rocket_spear {
        let rc_when = if pending_rc_redeploy {
            trigger_any(vec![
                trigger_after("main_rc_redeploy", 4.0 * tempo),
                trigger_all(vec![
                    trigger_after("main_rc_redeploy", 1.0),
                    trigger_hp_below("Royal Champion", 0.55),
                ]),
            ])
        } else if decision.opener.kind == OpenerKind::RcInvisCharge {
            trigger_any(vec![
                trigger_after(&main_ref, 8.0 * tempo),
                trigger_hp_below("Royal Champion", 0.52),
            ])
        } else {
            trigger_any(vec![
                trigger_all(vec![
                    trigger_kv("group_inside", string("main")),
                    trigger_after(&main_ref, 6.5 * tempo),
                ]),
                trigger_hp_below("Royal Champion", 0.58),
            ])
        };
        let mut rc_ab = step_obj(
            "core_rc_spear",
            "ability",
            "Royal Champion",
            "unit:Royal Champion",
            "main",
            rc_when,
        );
        put(&mut rc_ab, "equipment", array([string("Rocket Spear")]));
        put(&mut rc_ab, "skip_if_impossible", Json::Bool(true));
        steps.push(rc_ab);
    }
    if caps.has_hero("Dragon Duke") && caps.has_rocket_backpack && !duke_backpack_emitted {
        let mut dd_ab = step_obj(
            "core_duke_backpack",
            "ability",
            "Dragon Duke",
            "unit:Dragon Duke",
            "main",
            trigger_any(vec![
                trigger_all(vec![
                    trigger_kv("group_inside", string("main")),
                    trigger_after(&main_ref, 5.5 * tempo),
                ]),
                trigger_hp_below("Dragon Duke", 0.68),
            ]),
        );
        put(&mut dd_ab, "equipment", array([string("Rocket Backpack")]));
        put(&mut dd_ab, "skip_if_impossible", Json::Bool(true));
        steps.push(dd_ab);
    }

    // Clone Spell on actual Blimp landing (`unit:Super Yeti` when Blimp carries Super Yeti,
    // or `group:main` fallback so early Tornado/SAM pops still clone live payload instead
    // of cloning empty air at the Town Hall!).
    if caps.clone_count > 0 {
        let clone_when = if blimp_step_id.is_some() {
            trigger_any(vec![
                trigger_after("blimp_release", 0.35 + 0.5 * react),
                trigger_kv("dead", string("Battle Blimp")),
            ])
        } else {
            trigger_all(vec![
                trigger_kv("group_inside", string("main")),
                trigger_after(&main_ref, 10.5 * tempo),
            ])
        };
        let clone_at = if blimp_step_id.is_some() {
            if caps.blimp_has_super_yeti {
                "unit:Super Yeti"
            } else {
                "group:main"
            }
        } else {
            "group:main"
        };
        for c in 0..caps.clone_count {
            let mut cl = step_obj(
                &format!("core_clone_{c}"),
                "spell",
                "Clone Spell",
                clone_at,
                "main",
                if c == 0 {
                    clone_when.clone()
                } else {
                    trigger_after("core_clone_0", 0.5 * c as f64)
                },
            );
            put(&mut cl, "count", Json::Num(1.0));
            put(&mut cl, "skip_if_impossible", Json::Bool(true));
            steps.push(cl);
        }
    }

    // Flank-only Overgrowth Spell at exact coordinates (never targets TH or main push corridor),
    // held until the main push enters the inner base rather than outer trash ring.
    if let Some(og_dir) = decision
        .spells
        .iter()
        .find(|s| s.spell == "Overgrowth Spell")
    {
        if let Some(og_pos) = og_dir.target_pos {
            let og_anchor = point_anchor(og_pos);
            for idx in 0..og_dir.count.min(2) {
                let when = if idx == 0 {
                    trigger_all(vec![
                        trigger_kv("group_inside", string("main")),
                        trigger_after(&main_ref, 11.0 * tempo),
                    ])
                } else {
                    trigger_after("flank_overgrowth_0", 26.0 * idx as f64 * tempo)
                };
                let mut og = step_obj(
                    &format!("flank_overgrowth_{idx}"),
                    "spell",
                    "Overgrowth Spell",
                    &og_anchor,
                    "main",
                    when,
                );
                put(&mut og, "count", Json::Num(1.0));
                put(&mut og, "skip_if_impossible", Json::Bool(true));
                steps.push(og);
            }
        }
    }

    // Core Rage Spell(s) — held for TH/core push rather than outer trash ring.
    if caps.rage_count > 0 {
        let mut rg = step_obj(
            "core_rage",
            "spell",
            "Rage Spell",
            "group:main",
            "main",
            trigger_any(vec![
                trigger_all(vec![
                    trigger_kv("group_inside", string("main")),
                    trigger_after(&main_ref, 9.5 * tempo),
                    trigger_any(vec![
                        trigger_kv("destruction", Json::Num(28.0)),
                        trigger_after(&main_ref, 12.5 * tempo),
                    ]),
                ]),
                trigger_after(&main_ref, 22.0 * tempo),
            ]),
        );
        put(&mut rg, "every", Json::Num(16.0 * tempo));
        put(&mut rg, "skip_if_impossible", Json::Bool(true));
        steps.push(rg);
    }

    // Core Totem Spell(s) on active high threats once push enters inner compartments.
    if caps.totem_count > 0 {
        let mut tt = step_obj(
            "core_totem",
            "spell",
            "Totem Spell",
            "threat:main",
            "main",
            trigger_any(vec![
                trigger_all(vec![
                    trigger_kv("group_inside", string("main")),
                    trigger_after(&main_ref, 9.5 * tempo),
                ]),
                trigger_after(&main_ref, 20.0 * tempo),
            ]),
        );
        let totem_cadence = if caps.totem_count >= 8 {
            5.0 * tempo
        } else if caps.totem_count >= 5 {
            7.0 * tempo
        } else {
            9.5 * tempo
        };
        put(&mut tt, "every", Json::Num(totem_cadence));
        put(&mut tt, "skip_if_impossible", Json::Bool(true));
        steps.push(tt);
    }

    // Core Freeze Spell(s) on active core threats (TH / Inferno / Monolith).
    if caps.freeze_count > 0 {
        let mut fr = step_obj(
            "core_freeze",
            "spell",
            "Freeze Spell",
            "threat:main",
            "main",
            trigger_any(vec![
                trigger_all(vec![
                    trigger_kv("group_inside", string("main")),
                    trigger_after(&main_ref, 11.5 * tempo),
                    trigger_any(vec![
                        trigger_kv("destruction", Json::Num(28.0)),
                        trigger_near_th("main", 10.5),
                        trigger_after(&main_ref, 14.0 * tempo),
                    ]),
                ]),
                trigger_after(&main_ref, 24.0 * tempo),
            ]),
        );
        put(&mut fr, "every", Json::Num(8.5 * tempo));
        put(&mut fr, "skip_if_impossible", Json::Bool(true));
        steps.push(fr);
    }

    // Poison Spell on defending CC / Heroes (precision delay so Furnace Firemites / Witch
    // Skeletons / Ice Golems cluster into the Poison radius before it lands!).
    if caps.poison_count > 0 {
        let mut po = step_obj(
            "core_poison",
            "spell",
            "Poison Spell",
            "defenders:main",
            "main",
            trigger_kv("defenders_near", string("main")),
        );
        put(&mut po, "count", Json::Num(1.0));
        if caps.poison_count >= 2 {
            put(&mut po, "every", Json::Num(14.0 * tempo));
        }
        put(&mut po, "skip_if_impossible", Json::Bool(true));
        steps.push(po);
    }

    // Healing / Haste / Revive spells.
    if caps.heal_count > 0 {
        let mut hl = step_obj(
            "core_heal",
            "spell",
            "Healing Spell",
            "group:main",
            "main",
            trigger_all(vec![
                trigger_kv("group_inside", string("main")),
                trigger_after(&main_ref, 11.5 * tempo),
            ]),
        );
        put(&mut hl, "every", Json::Num(14.0 * tempo));
        put(&mut hl, "skip_if_impossible", Json::Bool(true));
        steps.push(hl);
    }
    if caps.haste_count > 0 {
        let mut hs = step_obj(
            "core_haste",
            "spell",
            "Haste Spell",
            "group:main",
            "main",
            trigger_after(&main_ref, 6.0 * tempo),
        );
        put(&mut hs, "every", Json::Num(10.0 * tempo));
        put(&mut hs, "skip_if_impossible", Json::Bool(true));
        steps.push(hs);
    }
    if caps.revive_count > 0 {
        let revive_priority = [
            "Royal Champion",
            "Archer Queen",
            "Dragon Duke",
            "Barbarian King",
            "Minion Prince",
            "Grand Warden",
        ];
        let mut revive_heroes: Vec<String> = revive_priority
            .iter()
            .filter(|&&h| caps.has_hero(h))
            .map(|&h| h.to_owned())
            .collect();
        if revive_heroes.is_empty() {
            revive_heroes = caps.heroes.clone();
        }
        if !revive_heroes.is_empty() {
            let dead_any = if revive_heroes.len() == 1 {
                trigger_kv("dead", string(&revive_heroes[0]))
            } else {
                trigger_any(
                    revive_heroes
                        .iter()
                        .map(|h| trigger_kv("dead", string(h)))
                        .collect(),
                )
            };
            // Reserve every Revive Spell in stock with separate steps gated to
            // `after(main_ref, 14.0)` and spaced `>= 8.5s` apart so Revive never
            // fires at t=14s on early funnel deaths or double-casts 0.6s apart.
            for idx in 0..caps.revive_count {
                let id = if idx == 0 {
                    "core_revive".to_owned()
                } else {
                    format!("core_revive_{idx}")
                };
                let when = if idx == 0 {
                    trigger_all(vec![trigger_after(&main_ref, 14.0), dead_any.clone()])
                } else {
                    let prev_id = if idx == 1 {
                        "core_revive".to_owned()
                    } else {
                        format!("core_revive_{}", idx - 1)
                    };
                    trigger_all(vec![
                        trigger_after(&main_ref, 14.0 + 8.5 * idx as f64),
                        trigger_after(&prev_id, 8.5),
                        dead_any.clone(),
                    ])
                };
                let mut rv = step_obj(&id, "spell", "Revive Spell", "group:main", "main", when);
                put(&mut rv, "count", Json::Num(1.0));
                put(&mut rv, "skip_if_impossible", Json::Bool(true));
                steps.push(rv);
            }
        }
    }

    // Ice Block Spell(s) — protective cast during core push on primary carry hero / smash
    // under heavy burst (NEVER emitted pre-Fireball).
    if caps.ice_block_count > 0 {
        let (ib_hero, ib_at) = if caps.has_hero("Dragon Duke") {
            (Some("Dragon Duke"), "unit:Dragon Duke")
        } else if caps.has_hero("Barbarian King") {
            (Some("Barbarian King"), "unit:Barbarian King")
        } else if caps.has_hero("Royal Champion") {
            (Some("Royal Champion"), "unit:Royal Champion")
        } else {
            (None, "group:main")
        };
        for idx in 0..caps.ice_block_count {
            let id = format!("core_ice_block_{idx}");
            let burst_trigger = if let Some(hero) = ib_hero {
                trigger_any(vec![
                    trigger_kv("heavy_fire", string(hero)),
                    trigger_hp_below(hero, 0.58),
                    trigger_after(&main_ref, (16.0 + 10.5 * idx as f64) * tempo),
                ])
            } else {
                trigger_after(&main_ref, (13.0 + 10.5 * idx as f64) * tempo)
            };
            let when = if idx == 0 {
                trigger_all(vec![
                    trigger_kv("group_inside", string("main")),
                    trigger_after(&main_ref, 8.5 * tempo),
                    burst_trigger,
                ])
            } else {
                trigger_all(vec![
                    trigger_kv("group_inside", string("main")),
                    trigger_after(&format!("core_ice_block_{}", idx - 1), 10.0 * tempo),
                    burst_trigger,
                ])
            };
            let mut ib = step_obj(&id, "spell", "Ice Block Spell", ib_at, "main", when);
            put(&mut ib, "count", Json::Num(1.0));
            put(&mut ib, "skip_if_impossible", Json::Bool(true));
            steps.push(ib);
        }
    }

    phases.push(TacticalPhaseSpec {
        window: "0:45–1:45".to_owned(),
        title: "Core Spells & Hero Abilities".to_owned(),
        action: decision
            .spells
            .iter()
            .map(|s| format!("{}x {}: {}", s.count, s.spell, s.trigger))
            .collect::<Vec<_>>()
            .join(" | "),
        trigger: "Reactive mid-core Tome, Rage, Freeze/Totem, Flank Overgrowth, and CC Poison"
            .to_owned(),
    });

    // =========================================================================
    // PHASE 5: ANTI-TIMEFAIL CLEANUP RESERVE (held until >=70% or +52s on safe flanks)
    // =========================================================================
    let cleanup_when = trigger_any(vec![
        trigger_kv(
            "destruction",
            Json::Num(decision.cleanup.trigger_destruction_pct),
        ),
        trigger_after(&main_ref, decision.cleanup.min_delay_after_main_s),
    ]);
    for (idx, (name, count)) in cleanup_reserved
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .enumerate()
    {
        let cleanup_anchor = deploy_point_anchor(decision.cleanup_positions[idx % 2]);
        let mut cu = step_obj(
            &format!("cleanup_{idx}"),
            "deploy",
            &name,
            &cleanup_anchor,
            "cleanup",
            cleanup_when.clone(),
        );
        put(&mut cu, "count", Json::Num(count as f64));
        put(&mut cu, "spread", Json::Num(4.5));
        put(&mut cu, "completion", Json::Bool(true));
        steps.push(cu);
    }
    phases.push(TacticalPhaseSpec {
        window: "1:15–2:30".to_owned(),
        title: "Anti-Timefail Cleanup".to_owned(),
        action: decision.cleanup.rationale.clone(),
        trigger: format!(
            "Deploy held cleanup once destruction >= {:.0}% or {:.0}s after main push",
            decision.cleanup.trigger_destruction_pct, decision.cleanup.min_delay_after_main_s
        ),
    });

    // Finalize required PlaybookPlan runtime fields.
    put(&mut plan, "primary_cohort", Json::Bool(true));
    put(&mut plan, "steps", Json::Arr(steps));
    for key in ["_done", "_next", "_hurt", "_no_target"] {
        put(&mut plan, key, object());
    }
    put(&mut plan, "_cancelled", array([]));
    put(&mut plan, "_entered", array([]));
    put(&mut plan, "_charge_closed", Json::Bool(false));
    put(&mut plan, "log_steps", array([]));

    let archetype = text(build, "archetype", "custom").to_owned();
    let entry_angle_deg = decision.main_angle.rem_euclid(TAU).to_degrees();
    let blueprint = TacticalBlueprint {
        candidate_id: format!(
            "tactical-{candidate_index:02}-{}",
            decision.opener.kind.slug()
        ),
        archetype,
        opener_kind: decision.opener.kind,
        skill_tier,
        entry_angle_rad: decision.main_angle,
        entry_angle_deg,
        compass: compass_label(decision.main_angle).to_owned(),
        charge_side: decision.charge_side.to_owned(),
        flank_offset_rad: decision.flank_offset,
        entry_rationale: decision.entry_rationale.clone(),
        opener: decision.opener.clone(),
        funnel: decision.funnel.clone(),
        breach: decision.breach.clone(),
        spells: decision.spells.clone(),
        cleanup: decision.cleanup.clone(),
        recovery_branches: decision.recovery_branches.clone(),
        phases,
        tactical_score: decision.score,
    };

    put(&mut plan, "tactical_blueprint", blueprint.to_json());
    compiler.require_legal(&mut plan)?;

    Ok(TacticalCandidate {
        blueprint,
        plan,
        tactical_score: decision.score,
    })
}
