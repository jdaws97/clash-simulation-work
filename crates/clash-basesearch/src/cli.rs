use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clash_armysearch::{account::AccountRules, genome::ArmyGenome};
use clash_plans::compile::Compiler;

use crate::archive::DescriptorDefinition;
use crate::eval::{Budget, Evaluator, Manifest};
use crate::generate::{Style, TownHallZone};
use crate::json::Json;
use crate::layout::{model::AdmissionPolicy, BaseRules};
use crate::oracle::{self, OracleContext};
use crate::search::{self, Settings, State};
use crate::util::{fingerprint, num, object, read, source_identity, string, write};
use crate::Context;

const USAGE: &str = concat!(
    "clash basesearch run --config RUN.json --out DIR [--threads N --resume CHECKPOINT]\n",
    "clash basesearch smoke --out /tmp/NAME [--threads N --resume CHECKPOINT]\n",
    "clash basesearch proof-completion --out DIR\n",
    "RUN fields: root, synthetic_account:true or account:path, town_hall (16..18), ",
    "mode (ranked|war), modifier, seed, waves, batch, physical_battles, screen_groups, ",
    "confirm_groups, gate_groups, final_groups, oracle_budget, oracle_every, archive_groups, ",
    "polish_attempts, racing, immigrant_every, crossover_every, operator_weights, ",
    "optional population:[{genome,weight}]. Counts are complete seven-battle visible scouting groups. ",
    "Budgets include oracle and diagnostic battles. All input/plan/profile identities are frozen. ",
    "Final data never ranks winners.",
);

pub(crate) fn default_operators() -> Vec<(crate::operators::Operator, usize)> {
    use crate::operators::Operator;
    [
        Operator::Swap,
        Operator::Nudge,
        Operator::TrapRelocate,
        Operator::BuildingMode,
        Operator::WallRunShift,
        Operator::AirDefenseSpread,
        Operator::StrongestInward,
        Operator::CoreRotation,
        Operator::HeroPermutation,
        Operator::CcPackage,
        Operator::SkeletonMode,
        Operator::OuterScreen,
        Operator::Declump,
    ]
    .into_iter()
    .map(|operator| (operator, 1))
    .collect()
}

/// Derive a declared synthetic maximum account from the frozen public catalog.
/// No personal profile or memory-derived inventory is used for smoke/proofs.
pub fn synthetic_account(catalog: &crate::catalog::Catalog, th: i64) -> Json {
    let levels = [
        ("th", "Town Hall"),
        ("camp", "Army Camp"),
        ("sf", "Spell Factory"),
        ("dsf", "Dark Spell Factory"),
        ("cc", "Clan Castle"),
        ("lab", "Laboratory"),
        ("barracks", "Barracks"),
        ("dbarracks", "Dark Barracks"),
        ("workshop", "Workshop"),
        ("pethouse", "Pet House"),
        ("herohall", "Hero Hall"),
        ("smith", "Blacksmith"),
    ]
    .iter()
    .map(|(key, name)| {
        (
            (*key).to_owned(),
            Json::Num(if *key == "th" {
                th
            } else {
                catalog.stats.max_level(name, th).unwrap_or(1)
            } as f64),
        )
    })
    .collect();
    let mut fields = BTreeMap::<&str, Vec<(String, Json)>>::new();
    for (name, record) in catalog.stats.registry.obj() {
        if record.get("seasonal").is_some_and(Json::bool) {
            continue;
        }
        // These supported event spells require an explicit dated event
        // version. The permanent-content synthetic preset supplies none.
        if matches!(
            name.as_str(),
            "Santa's Surprise" | "Bag of Frostmites" | "Birthday Boom" | "Yellow Card"
        ) {
            continue;
        }
        let kind = record.get("kind").and_then(Json::opt_str).unwrap_or("");
        if matches!(kind, "troop" | "super_troop" | "siege" | "siege_machine")
            && !catalog.units.contains_key(name)
        {
            continue;
        }
        if kind == "spell" && crate::plans::spell_key(name).is_none() {
            continue;
        }
        if kind == "equipment" && !crate::content::equipment(name) {
            continue;
        }
        if kind == "pet" && !crate::content::pet(name) {
            continue;
        }
        let target = match record.get("kind").and_then(Json::opt_str) {
            Some("hero") => "hero_levels",
            Some("equipment") => "equipment_levels",
            Some("pet") => "pet_levels",
            Some("troop" | "super_troop" | "spell" | "siege" | "siege_machine") => "attack_levels",
            _ => continue,
        };
        if let Some(level) = catalog.stats.max_level(name, th) {
            fields
                .entry(target)
                .or_default()
                .push((name.clone(), Json::Num(level as f64)));
        }
    }
    object([
        (
            "source",
            string("declared synthetic fully researched account; public frozen catalog"),
        ),
        ("levels", Json::Obj(levels)),
        (
            "hero_levels",
            Json::Obj(fields.remove("hero_levels").unwrap_or_default()),
        ),
        (
            "attack_levels",
            Json::Obj(fields.remove("attack_levels").unwrap_or_default()),
        ),
        (
            "equipment_levels",
            Json::Obj(fields.remove("equipment_levels").unwrap_or_default()),
        ),
        (
            "pet_levels",
            Json::Obj(fields.remove("pet_levels").unwrap_or_default()),
        ),
    ])
}

pub fn manifests(
    context: &OracleContext<'_, '_>,
    population: &[(ArmyGenome, f64)],
    namespace: &str,
    groups: usize,
    seed: i64,
    modifier: Option<String>,
) -> Result<Manifest, String> {
    if population.is_empty() || groups / 5 < population.len() {
        return Err(
            "group budget must cover all five skill bins for every population entry".to_owned(),
        );
    }
    let mut rows = Vec::new();
    let stream = crate::eval::manifest_seed(namespace, seed);
    for index in 0..groups {
        let (genome, weight) = &population[index % population.len()];
        let mut group = oracle::group_for(
            context,
            genome,
            namespace,
            (stream + index as i64).rem_euclid(1 << 48),
            *weight,
            modifier.clone(),
        )?;
        // Cross army identity with skill: each complete population pass
        // advances one bin, even when the population size is divisible by five.
        let skill_bin = (seed.rem_euclid(5) + (index / population.len()) as i64) % 5;
        for plan in &mut group.plans {
            clash_plans::armies::put(
                plan,
                "strength",
                Json::Num(clash_scoring::scoring::skill(skill_bin)),
            );
        }
        rows.push(group);
    }
    let manifest = Manifest {
        id: namespace.to_owned(),
        groups: rows,
    };
    manifest.validate()?;
    Ok(manifest)
}

fn integer(config: &Json, key: &str, default: usize) -> Result<usize, String> {
    if config.get(key).is_none() {
        return Ok(default);
    }
    crate::util::usize_field(config, key)
}

pub fn main(args: &[PathBuf]) -> Result<(), String> {
    if args
        .iter()
        .any(|arg| arg == Path::new("--help") || arg == Path::new("-h"))
    {
        println!("{USAGE}");
        return Ok(());
    }
    let args = if args
        .first()
        .is_some_and(|arg| arg == Path::new("basesearch"))
    {
        &args[1..]
    } else {
        args
    };
    let command = args.first().and_then(|arg| arg.to_str()).ok_or(USAGE)?;
    let mut options = BTreeMap::new();
    let mut cursor = 1;
    while cursor < args.len() {
        let flag = args[cursor].to_str().ok_or("non-UTF8 option")?;
        if !matches!(
            flag,
            "--config" | "--out" | "--threads" | "--resume" | "--root" | "--layouts" | "--refs"
        ) {
            return Err(format!("unknown basesearch option {flag}"));
        }
        let value = args
            .get(cursor + 1)
            .ok_or_else(|| format!("{flag} requires a value"))?;
        if options.insert(flag, value.clone()).is_some() {
            return Err(format!("duplicate {flag}"));
        }
        cursor += 2;
    }
    let out = options.get("--out").ok_or("--out is required")?;
    std::fs::create_dir_all(out).map_err(|error| error.to_string())?;
    if command == "proof-completion" {
        let receipt = crate::completion_proof::run()?;
        write(&out.join("proof-completion.json"), &receipt)?;
        println!("{}", crate::util::encode(&receipt));
        return Ok(());
    }
    if !matches!(
        command,
        "run" | "smoke" | "score" | "mutate" | "novelty" | "generate" | "traps" | "survival"
    ) {
        return Err(USAGE.to_owned());
    }
    let config = if command == "smoke" {
        object([
            ("synthetic_account", Json::Bool(true)),
            ("town_hall", num(16)),
            ("waves", num(2)),
            ("batch", num(3)),
            ("physical_battles", num(2400)),
            ("screen_groups", num(10)),
            ("confirm_groups", num(10)),
            ("gate_groups", num(10)),
            ("final_groups", num(10)),
            ("oracle_budget", num(28)),
            ("archive_groups", num(2)),
            ("polish_attempts", num(1)),
        ])
    } else {
        read(
            options
                .get("--config")
                .ok_or("run requires --config; use smoke for a short synthetic run")?,
        )?
    };
    let root = options
        .get("--root")
        .cloned()
        .or_else(|| {
            config
                .get("root")
                .and_then(Json::opt_str)
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .to_owned()
        });
    let catalog_path = config
        .get("catalog")
        .and_then(Json::opt_str)
        .map(PathBuf::from)
        .unwrap_or_else(|| clash_data::catalog::path(&root));
    let catalog = Arc::new(crate::catalog::Catalog::load(&catalog_path)?);
    let context = Context {
        rules: Arc::new(BaseRules::load(
            &root.join("data/generated/base_rules.json"),
        )?),
        catalog: catalog.clone(),
    };
    let th = integer(&config, "town_hall", 16)? as i64;
    if command == "novelty" {
        return novelty(&context, &options);
    }
    if command == "generate" {
        // From-scratch presets of every style x zone x seed, for inspection.
        // `generate_style` keeps one style; Design ignores the zone.
        let seeds = integer(&config, "generate_seeds", 5)?;
        let only = config.get("generate_style").and_then(Json::opt_str);
        // Optional Design choices: {"anchors":[min,max],"inside_scale":x,"th_offset":r,"gap":g,"pad":p}.
        if let Some(design) = config.get("design") {
            let mut params = crate::design::DesignParams::default();
            if let Some(anchors) = design.get("anchors") {
                params.anchors = (
                    anchors.arr()[0].f64() as usize,
                    anchors.arr()[1].f64() as usize,
                );
            }
            if let Some(scale) = design.get("inside_scale") {
                params.inside_scale = scale.f64();
            }
            params.th_offset = design.get("th_offset").map(Json::f64);
            params.gap = design.get("gap").map_or(0, |v| v.f64() as i32);
            params.pad = design.get("pad").map_or(0, |v| v.f64() as i32);
            params.keep = design.get("keep").map_or(0, |v| v.f64() as usize);
            params.pillars = design.get("pillars").map_or(0, |v| v.f64() as usize);
            // `template_layout` lends its inventory, levels, defending heroes and
            // CC troops (an account's own base); every position is re-placed.
            let template = match config.get("template_layout").and_then(Json::opt_str) {
                Some(path) => seed_layout(&context, th, path)?,
                None => crate::generate::template(&context, th).map_err(|e| format!("{e:?}"))?,
            };
            let first = integer(&config, "generate_first_seed", 0)?;
            for seed in first..first + seeds {
                let name = format!("Design-{seed}");
                match crate::design::design_with(&context, &template, seed as u64, &params) {
                    Ok(proposal) => {
                        let base = proposal.candidate;
                        write(&out.join(format!("{name}.json")), &base.engine_json())?;
                        println!("{name}: holes {}", base.hole_tiles());
                    }
                    Err(error) => println!("{name}: {error:?}"),
                }
            }
            return Ok(());
        }
        for style in Style::ALL {
            if only.is_some_and(|name| name != format!("{style:?}")) {
                continue;
            }
            for zone in TownHallZone::ALL {
                if style == Style::Design && zone != TownHallZone::Central {
                    continue;
                }
                for seed in 0..seeds {
                    let name = format!("{style:?}-{zone:?}-{seed}");
                    match crate::generate::preset(&context, th, style, zone, seed as u64) {
                        Ok(base) => {
                            write(&out.join(format!("{name}.json")), &base.engine_json())?;
                            println!("{name}: holes {}", base.hole_tiles());
                        }
                        Err(error) => println!("{name}: {error:?}"),
                    }
                }
            }
        }
        return Ok(());
    }
    let mut compiler = Compiler::load(&root, &catalog.stats)?;
    // Ranked matches a base against higher-TH attackers; war needs equal THs.
    let attacker_th = integer(&config, "attacker_town_hall", th as usize)? as i64;
    compiler.library.user = if config.get("synthetic_account") == Some(&Json::Bool(true)) {
        synthetic_account(&catalog, attacker_th)
    } else {
        let path = config
            .get("account")
            .and_then(Json::opt_str)
            .ok_or("select an explicit account path or synthetic_account:true")?;
        read(Path::new(path))?
    };
    compiler
        .playbooks
        .retain(|(name, _)| !name.starts_with("test-"));
    // Freeze options rather than consulting pace/gaps environment on resume.
    compiler.pace = config.get("pace").map_or(1.0, Json::f64);
    compiler.gaps = Some((0.0, 0.0));
    let account = AccountRules::load(&catalog, &compiler)?;
    let (mut seeds, rejections) =
        clash_armysearch::operators::seeds(&root, &account, &compiler, &catalog)?;
    seeds.sort_by(|a, b| {
        a.plan
            .family
            .cmp(&b.plan.family)
            .then(a.identity().cmp(&b.identity()))
    });
    if seeds.is_empty() {
        return Err("no native account-legal attack seeds".to_owned());
    }
    // Logged armies (when given) replace the population for score/traps/survival.
    let observed = match config.get("population_battlelog") {
        Some(log) => battlelog_armies(&root, log)?,
        None => Vec::new(),
    };
    let population = if let Some(population) = config.get("population") {
        population
            .arr()
            .iter()
            .map(|entry| {
                let mut genome = ArmyGenome::from_json(entry.at("genome"))?;
                clash_armysearch::operators::admit(&account, &compiler, &catalog, &mut genome)?;
                Ok((genome, entry.at("weight").f64()))
            })
            .collect::<Result<Vec<_>, String>>()?
    } else {
        let cited: Vec<_> = seeds
            .iter()
            .filter(|genome| genome.plan.family != "generic")
            .collect();
        let selected: Vec<_> = if cited.is_empty() {
            seeds.iter().take(2).collect()
        } else if config.get("population_per_family") == Some(&Json::Bool(true)) {
            // One seed per cited family (the first by identity), equally weighted.
            let mut families = std::collections::BTreeSet::new();
            cited
                .into_iter()
                .filter(|genome| families.insert(genome.plan.family.clone()))
                .collect()
        } else {
            cited
                .into_iter()
                .take(integer(&config, "population_size", 2)?)
                .collect()
        };
        // `family_weights` ({family: weight}) matches the attacks a base really
        // faces; families it leaves out are dropped.
        let weights = config.get("family_weights");
        selected
            .into_iter()
            .map(|genome| {
                let weight =
                    weights.map_or(1.0, |w| w.get(&genome.plan.family).map_or(0.0, Json::f64));
                (genome.clone(), weight)
            })
            .filter(|(_, weight)| *weight > 0.0)
            .collect()
    };
    let mut corpus = Vec::new();
    let mut corpus_attempts = Vec::new();
    for (style_index, style) in [Style::Grid, Style::Wide, Style::Scatter]
        .into_iter()
        .enumerate()
    {
        for (zone_index, zone) in TownHallZone::ALL.into_iter().enumerate() {
            let seed = 600 + (3 * style_index + zone_index) as u64;
            let result = crate::generate::preset(&context, th, style, zone, seed);
            corpus_attempts.push(object([
                ("style", string(format!("{style:?}"))),
                ("zone", string(format!("{zone:?}"))),
                ("seed", string(seed.to_string())),
                (
                    "result",
                    string(match &result {
                        Ok(base) => base.physical_identity().to_owned(),
                        Err(error) => format!("rejected: {error:?}"),
                    }),
                ),
            ]));
            if let Ok(base) = result {
                corpus.push(base);
            }
        }
    }
    let (mut descriptors, corpus_values) = DescriptorDefinition::from_corpus(&context, &corpus)?;
    let descriptor_corpus = object([
        ("recipe", string("TH-specific Grid/Wide/Scatter x Central/Mid/Edge; fixed seeds 600..608; admitted members only")),
        ("attempts", Json::Arr(corpus_attempts)),
        ("values", corpus_values),
    ]);
    descriptors.corpus_identity = fingerprint(&descriptor_corpus);
    let operator_weights = if let Some(weights) = config.get("operator_weights") {
        weights
            .obj()
            .iter()
            .map(|(name, weight)| {
                let operator = crate::operators::Operator::ALL
                    .into_iter()
                    .find(|operator| operator.name() == *name)
                    .ok_or_else(|| format!("unknown proposal operator {name}"))?;
                let value = object([("weight", weight.clone())]);
                Ok((operator, crate::util::usize_field(&value, "weight")?))
            })
            .collect::<Result<Vec<_>, String>>()?
    } else {
        default_operators()
    };
    let settings = Settings {
        town_hall: th,
        mode: config
            .get("mode")
            .and_then(Json::opt_str)
            .unwrap_or("ranked")
            .to_owned(),
        modifier: config
            .get("modifier")
            .and_then(Json::opt_str)
            .map(str::to_owned),
        hole_penalty: config.get("hole_penalty").and_then(Json::opt_f64),
        seed: integer(&config, "seed", 137)? as u64,
        batch: integer(&config, "batch", 12)?,
        oracle_budget: integer(&config, "oracle_budget", 112)?,
        oracle_every: integer(&config, "oracle_every", 1)?,
        archive_groups: integer(&config, "archive_groups", 4)?,
        polish_attempts: integer(&config, "polish_attempts", 4)?,
        alpha: 0.05,
        descriptors,
        racing: config.get("racing") != Some(&Json::Bool(false)),
        operator_weights,
        immigrant_every: integer(&config, "immigrant_every", 5)?,
        crossover_every: integer(&config, "crossover_every", 7)?,
        seed_layouts: seed_layouts(&context, th, &config)?,
        template: config
            .get("template_layout")
            .and_then(Json::opt_str)
            .map(|path| seed_layout(&context, th, path))
            .transpose()?,
        immigrant_styles: match config.get("immigrant_styles") {
            Some(names) => names
                .arr()
                .iter()
                .map(|name| {
                    Style::ALL
                        .into_iter()
                        .find(|style| format!("{style:?}") == name.str())
                        .ok_or_else(|| format!("unknown generator style {}", name.str()))
                })
                .collect::<Result<Vec<_>, String>>()?,
            None => Style::ALL.to_vec(),
        },
    };
    settings.validate()?;
    if settings.mode == "war" && account.town_hall != th {
        return Err("war attacker TH must equal the defender/run TH".to_owned());
    }
    let oracle_context = OracleContext {
        account: &account,
        compiler: &compiler,
        catalog: &catalog,
    };
    let battle_seed = integer(&config, "battle_seed", 8191)? as i64;
    if command == "mutate" {
        // Single-operator mutations of each seed layout, for paired scoring:
        // writes the seed as seed-K.json and mutations as K-OPERATOR-I.json.
        let per = integer(&config, "mutations_per_operator", 3)?;
        for (k, parent) in settings.seed_layouts.iter().enumerate() {
            write(&out.join(format!("seed-{k}.json")), &parent.engine_json())?;
            for (operator, _) in &settings.operator_weights {
                let mut made = 0;
                let mut last = String::new();
                for attempt in 0..per * 8 {
                    if made == per {
                        break;
                    }
                    let seed = (k * 1_000_003 + attempt * 7919 + operator.name().len()) as u64;
                    match crate::operators::propose(
                        &context,
                        parent,
                        *operator,
                        seed,
                        None,
                        crate::repair::RepairLimits::default(),
                    ) {
                        Ok(proposal) => {
                            write(
                                &out.join(format!("{k}-{}-{made}.json", operator.name())),
                                &proposal.candidate.engine_json(),
                            )?;
                            made += 1;
                        }
                        Err(error) => last = format!("{error:?}"),
                    }
                }
                println!("seed {k} {}: {made} mutations {last}", operator.name());
            }
        }
        // Spatial crossovers of every ordered seed pair: x-A-B-I.json.
        let crossovers = integer(&config, "crossovers_per_pair", 0)?;
        for (a, first) in settings.seed_layouts.iter().enumerate() {
            for (b, second) in settings.seed_layouts.iter().enumerate() {
                if a == b || crossovers == 0 {
                    continue;
                }
                let mut made = 0;
                let mut last = String::new();
                for attempt in 0..crossovers * 8 {
                    if made == crossovers {
                        break;
                    }
                    let seed = (a * 1_000_003 + b * 10_007 + attempt * 7919) as u64;
                    match crate::crossover::crossover(
                        &context,
                        first,
                        second,
                        seed,
                        crate::repair::RepairLimits::default(),
                    ) {
                        Ok(proposal) => {
                            write(
                                &out.join(format!("x-{a}-{b}-{made}.json")),
                                &proposal.candidate.engine_json(),
                            )?;
                            made += 1;
                        }
                        Err(error) => last = format!("{error:?}"),
                    }
                }
                println!("crossover {a}x{b}: {made} children {last}");
            }
        }
        return Ok(());
    }
    if command == "traps" {
        // Trap plans from each layout's own traffic on this manifest; score
        // the results on a different battle_seed to avoid fitting noise.
        let layouts = options
            .get("--layouts")
            .and_then(|value| value.to_str())
            .ok_or("traps requires --layouts A.json,B.json,...")?;
        let manifest = scoring_manifest(
            &oracle_context,
            &population,
            &observed,
            "traps",
            integer(&config, "score_groups", 110)?,
            battle_seed,
            settings.modifier.clone(),
        )?;
        let mut evaluator = Evaluator {
            context: &context,
            identity: "traps".to_owned(),
            threads: options
                .get("--threads")
                .and_then(|value| value.to_str())
                .and_then(|value| value.parse().ok())
                .unwrap_or(4),
            budget: Budget {
                limit: usize::MAX,
                ..Budget::default()
            },
            cache: BTreeMap::new(),
            scout: clash_scoring::scouting::ScoutPolicy::Visible,
        };
        for path in layouts.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let layout = crate::layout::Layout::load(Path::new(path))
                .map_err(|error| format!("{path}: {}", crate::util::encode(&error.to_json())))?;
            let base = crate::layout::admit(
                layout,
                &context.rules,
                context.catalog.clone(),
                &AdmissionPolicy::default(),
            )
            .map_err(|error| format!("{path}: {}", crate::util::encode(&error.to_json())))?;
            let rows = evaluator.assess(&base, &manifest, 0)?;
            let diagnosis =
                crate::diagnostics::collect(&context, &base, &rows, "traps", &mut evaluator)?;
            let runner = crate::runner::Runner::new(
                context.catalog.clone(),
                crate::runner::PreparedInputs::new(
                    vec![base.engine_json()],
                    vec![rows[0].plan.clone()],
                ),
            );
            let battle = runner
                .build(&crate::runner::Job::new(
                    0,
                    0,
                    rows[0].scenario.seed,
                    base.layout().town_hall,
                    rows[0].scenario.modifier.clone(),
                ))
                .map_err(|error| error.to_string())?;
            let mut shown = std::collections::BTreeSet::new();
            for t in &battle.traps {
                if shown.insert((t.key.clone(), t.mode.clone())) {
                    println!(
                        "  engine trap {} mode {:?} level {:?} trigger {} radius {} damage {} air {} ground {}",
                        t.key, t.mode, t.level, t.trigger, t.radius, t.damage, t.air, t.ground
                    );
                }
            }
            let reach: crate::trapplan::TrapReach = battle
                .traps
                .iter()
                .map(|t| (t.key.clone(), (t.trigger, t.ground, t.air)))
                .collect();
            let proposal =
                crate::trapplan::plan(&context, &base, &diagnosis, &reach, battle_seed as u64)
                    .map_err(|error| format!("{path}: {error:?}"))?;
            let stem = Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("layout");
            write(
                &out.join(format!("{stem}-traps.json")),
                &proposal.candidate.engine_json(),
            )?;
            println!("{path}: trap plan from {} traced attacks", rows.len());
        }
        return Ok(());
    }
    if command == "survival" {
        // Which buildings attacks fail to reach: per-building survival over a
        // manifest's battles, TH survival by army, and a digit map (0-9 =
        // survival in tenths) of each layout.
        let layouts = options
            .get("--layouts")
            .and_then(|value| value.to_str())
            .ok_or("survival requires --layouts A.json,B.json,...")?;
        let manifest = scoring_manifest(
            &oracle_context,
            &population,
            &observed,
            "survival",
            integer(&config, "score_groups", 110)?,
            battle_seed,
            settings.modifier.clone(),
        )?;
        let mut evaluator = Evaluator {
            context: &context,
            identity: "survival".to_owned(),
            threads: options
                .get("--threads")
                .and_then(|value| value.to_str())
                .and_then(|value| value.parse().ok())
                .unwrap_or(4),
            budget: Budget {
                limit: usize::MAX,
                ..Budget::default()
            },
            cache: BTreeMap::new(),
            scout: clash_scoring::scouting::ScoutPolicy::Visible,
        };
        for path in layouts.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let layout = crate::layout::Layout::load(Path::new(path))
                .map_err(|error| format!("{path}: {}", crate::util::encode(&error.to_json())))?;
            let base = crate::layout::admit(
                layout,
                &context.rules,
                context.catalog.clone(),
                &AdmissionPolicy::default(),
            )
            .map_err(|error| format!("{path}: {}", crate::util::encode(&error.to_json())))?;
            let rows = evaluator.assess(&base, &manifest, 0)?;
            let diagnosis =
                crate::diagnostics::collect(&context, &base, &rows, "survival", &mut evaluator)?;
            let mut by_family: BTreeMap<String, (usize, usize)> = BTreeMap::new();
            for row in &rows {
                let family = row
                    .stratum
                    .split(':')
                    .next()
                    .unwrap_or(&row.stratum)
                    .to_owned();
                let entry = by_family.entry(family).or_default();
                entry.0 += usize::from(!row.outcome.th_destroyed);
                entry.1 += 1;
            }
            println!(
                "{path}: TH survives by army: {}",
                by_family
                    .iter()
                    .map(|(f, (a, n))| format!("{f} {}/{n}", a))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            let n = diagnosis.battles.max(1) as f64;
            let mut grid = vec![b' '; 44 * 44];
            for w in &base.layout().walls {
                grid[(w.position.1 * 44 + w.position.0) as usize] = b'#';
            }
            let mut table = Vec::new();
            for b in &base.layout().buildings {
                let s = crate::spatial::size(&context, &b.key, false)
                    .map_err(|error| format!("{error:?}"))?;
                let alive = 1.0 - *diagnosis.fell.get(&b.id).unwrap_or(&0) as f64 / n;
                let digit = if b.key == "th" {
                    b'T'
                } else {
                    b'0' + ((alive * 10.0).floor() as u8).min(9)
                };
                for dy in 0..s {
                    for dx in 0..s {
                        grid[((b.position.1 + dy) * 44 + b.position.0 + dx) as usize] = digit;
                    }
                }
                table.push(object([
                    ("key", string(&b.key)),
                    ("x", num(b.position.0 as usize)),
                    ("y", num(b.position.1 as usize)),
                    ("survival", Json::Num(alive)),
                ]));
            }
            for row in grid.chunks(44) {
                println!("  {}", String::from_utf8_lossy(row));
            }
            let stem = Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("layout");
            write(
                &out.join(format!("{stem}-survival.json")),
                &object([
                    ("battles", num(diagnosis.battles)),
                    ("buildings", Json::Arr(table)),
                ]),
            )?;
        }
        return Ok(());
    }
    if command == "score" {
        let layouts = options
            .get("--layouts")
            .and_then(|value| value.to_str())
            .ok_or("score requires --layouts A.json,B.json,...")?;
        return score(
            &context,
            &settings,
            &oracle_context,
            &population,
            layouts,
            integer(&config, "score_groups", 100)?,
            battle_seed,
            &options,
            out,
            clash_scoring::scouting::ScoutPolicy::parse(
                config
                    .get("scout_policy")
                    .and_then(Json::opt_str)
                    .unwrap_or("visible"),
            )?,
            &observed,
        );
    }
    let screen = manifests(
        &oracle_context,
        &population,
        "screen-development",
        integer(&config, "screen_groups", 20)?,
        battle_seed,
        settings.modifier.clone(),
    )?;
    let confirmation = manifests(
        &oracle_context,
        &population,
        "confirmation-development",
        integer(&config, "confirm_groups", 68)?,
        battle_seed + (1 << 40),
        settings.modifier.clone(),
    )?;
    let gate = manifests(
        &oracle_context,
        &population,
        "finalist-gate-development",
        integer(&config, "gate_groups", 400)?,
        battle_seed + (2 << 40),
        settings.modifier.clone(),
    )?;
    let final_manifest = manifests(
        &oracle_context,
        &population,
        "final-untouched",
        integer(&config, "final_groups", 400)?,
        integer(&config, "final_seed", 99823)? as i64 + (3 << 40),
        settings.modifier.clone(),
    )?;
    let waves = integer(&config, "waves", 4)?;
    let wave_screens = (0..waves)
        .map(|wave| {
            manifests(
                &oracle_context,
                &population,
                &format!("screen-development/wave/{wave}"),
                screen.groups.len(),
                battle_seed,
                settings.modifier.clone(),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    Manifest::ensure_disjoint(
        &[&screen, &confirmation, &gate, &final_manifest]
            .into_iter()
            .chain(wave_screens.iter())
            .collect::<Vec<_>>(),
    )?;
    let limit = integer(&config, "physical_battles", 100_000)?;
    // Final manifests have a separate identity and never enter development
    // selection or checkpoint compatibility. Their outcomes are report-only.
    let executable = std::fs::read(std::env::current_exe().map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let identity = fingerprint(&object([
        ("schema", num(crate::checkpoint::SCHEMA)),
        ("settings", settings.to_json()),
        (
            "catalog_bytes",
            string(crate::layout::json::identity(
                &std::fs::read(&catalog_path).map_err(|e| e.to_string())?,
            )),
        ),
        ("rules", string(&context.rules.identity)),
        ("source", string(source_identity(&root)?)),
        (
            "executable",
            string(crate::layout::json::identity(&executable)),
        ),
        ("account", compiler.library.user.clone()),
        ("compiler_policy", compiler.library.policy.clone()),
        ("compiler_pace", Json::Num(compiler.pace)),
        ("playbooks", Json::Obj(compiler.playbooks.clone())),
        (
            "castle",
            read(&root.join("data/generated/clan_castle.json"))?,
        ),
        ("screen", screen.to_json()),
        ("confirmation", confirmation.to_json()),
        ("gate", gate.to_json()),
        (
            "oracle_seeds",
            Json::Arr(seeds.iter().map(ArmyGenome::to_json).collect()),
        ),
        ("limit", num(limit)),
    ]));
    let checkpoint = out.join("checkpoint.json");
    let policy = AdmissionPolicy {
        require_all_walls: true,
        ..AdmissionPolicy::default()
    };
    let (mut state, budget, cache) = if let Some(path) = options.get("--resume") {
        crate::checkpoint::resume(path, &identity, &context, &settings, &policy)?
    } else {
        if checkpoint.exists() || checkpoint.with_extension("json.bak").exists() {
            return Err("output contains a checkpoint; use --resume".to_owned());
        }
        (
            State::new(settings.seed),
            Budget {
                limit,
                ..Budget::default()
            },
            BTreeMap::new(),
        )
    };
    if state.completed_waves > waves {
        return Err("requested waves precede checkpoint progress".to_owned());
    }
    if state.polished && state.completed_waves < waves {
        return Err("cannot extend a polished run; resume only its original wave count".to_owned());
    }
    for attack in state.attacks.entries.values() {
        account.check(&attack.genome)?;
    }
    let threads = options
        .get("--threads")
        .map(|value| {
            value
                .to_str()
                .ok_or("invalid workers")?
                .parse::<usize>()
                .map_err(|_| "invalid workers")
        })
        .transpose()?
        .unwrap_or(4);
    if threads == 0 {
        return Err("workers must be positive".to_owned());
    }
    let mut evaluator = Evaluator {
        context: &context,
        identity: identity.clone(),
        threads,
        budget,
        cache,
        scout: clash_scoring::scouting::ScoutPolicy::Visible,
    };
    write(&out.join("run-manifest.json"), &object([
        ("identity", string(&identity)), ("config", config.clone()), ("settings", settings.to_json()),
        ("descriptor_corpus", descriptor_corpus),
        ("account", compiler.library.user.clone()), ("population", Json::Arr(population.iter().map(|(genome, weight)| object([
            ("genome", genome.to_json()), ("weight", Json::Num(*weight)),
        ])).collect())),
        ("screen", screen.to_json()), ("confirmation", confirmation.to_json()), ("gate", gate.to_json()), ("final", final_manifest.to_json()),
        ("seed_rejections", Json::Arr(rejections.iter().map(string).collect())),
        ("evidence", string("declared synthetic generator layouts; selected population is a model scenario set, not observed prevalence")),
    ]))?;
    let proof = crate::completion_proof::run()?;
    write(&out.join("proof-completion.json"), &proof)?;
    while state.completed_waves < waves {
        let wave_screen = &wave_screens[state.completed_waves];
        write(
            &out.join(format!("screen-wave-{}.json", state.completed_waves)),
            &wave_screen.to_json(),
        )?;
        search::wave(
            &context,
            &settings,
            &mut state,
            &mut evaluator,
            wave_screen,
            &confirmation,
            &oracle_context,
            &seeds,
        )?;
        crate::checkpoint::save(&checkpoint, &identity, &state, &evaluator)?;
        write(&out.join("archive.json"), &state.archive.to_json())?;
        write(&out.join("attack-archive.json"), &state.attacks.to_json())?;
        eprintln!(
            "basesearch wave {waves_done}/{waves}: {} cells, {} attacks, {} physical battles",
            state.archive.cells.len(),
            state.attacks.entries.len(),
            evaluator.budget.used(),
            waves_done = state.completed_waves
        );
    }
    if !state.polished {
        if let Some(elite) = state.archive.ranked().first() {
            let initial = elite.base.clone();
            let (base, log) = crate::diagnostics::polish(
                &context,
                &initial,
                &mut evaluator,
                &screen,
                &confirmation,
                &settings,
                state.attacks.version,
            )?;
            state.polish_log = log;
            if base.physical_identity() != initial.physical_identity() {
                let mut elite = state.archive.ranked()[0].clone();
                elite.base = base;
                elite.descriptor = settings.descriptors.describe(&context, &elite.base)?;
                elite.screen = evaluator.assess(&elite.base, &screen, state.attacks.version)?;
                elite.confirmation =
                    evaluator.assess(&elite.base, &confirmation, state.attacks.version)?;
                crate::archive::score(&mut elite, &settings.mode, settings.hole_penalty)?;
                elite.robustness = search::evaluate_attacks(
                    &settings,
                    &mut state.attacks,
                    &elite.base,
                    &mut evaluator,
                    &oracle_context,
                )?;
                state.archive.insert(elite)?;
            }
        }
        state.polished = true;
        crate::checkpoint::save(&checkpoint, &identity, &state, &evaluator)?;
        write(&out.join("archive.json"), &state.archive.to_json())?;
        write(&out.join("attack-archive.json"), &state.attacks.to_json())?;
    }
    let reference = crate::generate::preset(&context, th, Style::Grid, TownHallZone::Central, 73)
        .map_err(|error| format!("reference: {error:?}"))?;
    match crate::report::finish(
        out,
        &context,
        &settings,
        &state,
        &mut evaluator,
        &gate,
        &final_manifest,
        &reference,
        &oracle_context,
    ) {
        Ok(report) => println!(
            "{}",
            crate::util::encode(&object([
                ("report", string(out.join("report.md").to_string_lossy())),
                ("status", report.at("status").clone()),
                ("budget", evaluator.budget.to_json()),
            ]))
        ),
        Err(error) => {
            write(
                &out.join("report.json"),
                &object([
                    ("status", string("incomplete")),
                    ("error", string(&error)),
                    ("budget", evaluator.budget.to_json()),
                ]),
            )?;
            return Err(error);
        }
    }
    Ok(())
}

/// Score fixed layouts on one shared manifest (paired: every layout meets the
/// same armies, sides, skills and scouting seeds) and compare each with the
/// first by the per-group utility difference (mean and 95% normal interval).
#[allow(clippy::too_many_arguments)]
fn score(
    context: &Context,
    settings: &Settings,
    oracle_context: &OracleContext<'_, '_>,
    population: &[(ArmyGenome, f64)],
    layouts: &str,
    groups: usize,
    battle_seed: i64,
    options: &BTreeMap<&str, PathBuf>,
    out: &Path,
    scout: clash_scoring::scouting::ScoutPolicy,
    observed: &[(Json, String)],
) -> Result<(), String> {
    if observed.is_empty() {
        for (genome, weight) in population {
            println!(
                "attacker: {} family {} weight {weight}",
                genome.identity(),
                genome.plan.family
            );
        }
    } else {
        for (build, family) in observed {
            println!("attacker: logged {family} TH{}", build.at("th").f64());
        }
    }
    let manifest = scoring_manifest(
        oracle_context,
        population,
        observed,
        "score",
        groups,
        battle_seed,
        settings.modifier.clone(),
    )?;
    let threads = options
        .get("--threads")
        .and_then(|value| value.to_str())
        .map_or(Ok(4), |value| {
            value.parse::<usize>().map_err(|_| "invalid workers")
        })?;
    let mut evaluator = Evaluator {
        context,
        identity: "score".to_owned(),
        threads: threads.max(1),
        budget: Budget {
            limit: usize::MAX,
            ..Budget::default()
        },
        cache: BTreeMap::new(),
        scout,
    };
    let policy = AdmissionPolicy::default();
    let mut first: Option<Vec<f64>> = None;
    let mut table = Vec::new();
    for path in layouts.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let layout = crate::layout::Layout::load(Path::new(path))
            .map_err(|error| format!("{path}: {}", crate::util::encode(&error.to_json())))?;
        let base = crate::layout::admit(layout, &context.rules, context.catalog.clone(), &policy)
            .map_err(|error| format!("{path}: {}", crate::util::encode(&error.to_json())))?;
        let rows = evaluator.assess(&base, &manifest, 0)?;
        let summary = crate::eval::summarise(&rows)?;
        let objective = clash_scoring::scoring::objective(
            &summary,
            &settings.mode,
            base.hole_tiles(),
            settings.hole_penalty,
        );
        let utilities: Vec<f64> = rows
            .iter()
            .map(|row| crate::eval::utility(row.outcome, &settings.mode))
            .collect();
        let paired = first.as_ref().map(|reference| {
            let d: Vec<f64> = utilities
                .iter()
                .zip(reference)
                .map(|(a, b)| a - b)
                .collect();
            // Rows weigh as the summary does: population weight shared within
            // the army's stratum (equal weights reduce to the plain mean).
            let mut counts = BTreeMap::<&str, f64>::new();
            for row in &rows {
                *counts.entry(&row.stratum).or_default() += 1.0;
            }
            let w: Vec<f64> = rows
                .iter()
                .map(|row| row.population_weight / counts[row.stratum.as_str()])
                .collect();
            let total: f64 = w.iter().sum();
            let n = d.len() as f64;
            let mean = d.iter().zip(&w).map(|(x, w)| x * w).sum::<f64>() / total;
            let variance = d
                .iter()
                .zip(&w)
                .map(|(x, w)| (w * (x - mean)).powi(2))
                .sum::<f64>()
                / (total * total)
                * n
                / (n - 1.0).max(1.0);
            (mean, 1.96 * variance.sqrt())
        });
        if first.is_none() {
            first = Some(utilities.clone());
        }
        // Three-star rate by attack family, to see which armies beat a base.
        let mut families: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for row in &rows {
            let family = row
                .stratum
                .split('|')
                .next()
                .unwrap_or(&row.stratum)
                .to_owned();
            let entry = families.entry(family).or_default();
            entry.0 += usize::from(row.outcome.stars == 3);
            entry.1 += 1;
        }
        // Star outcomes and TH survival: ranked pays 25 for a 95% one-star but
        // 9 for a 95% two-star, so keeping the TH is worth the most.
        let mut stars = [0usize; 4];
        let mut th_alive = 0;
        for row in &rows {
            stars[row.outcome.stars.clamp(0, 3) as usize] += 1;
            th_alive += usize::from(!row.outcome.th_destroyed);
        }
        let n = rows.len().max(1) as f64;
        println!(
            "  stars 0/1/2/3: {:.0}% {:.0}% {:.0}% {:.0}%  TH survives {:.0}%",
            100.0 * stars[0] as f64 / n,
            100.0 * stars[1] as f64 / n,
            100.0 * stars[2] as f64 / n,
            100.0 * stars[3] as f64 / n,
            100.0 * th_alive as f64 / n
        );
        println!(
            "  3-star by family: {}",
            families
                .iter()
                .map(|(f, (three, n))| format!("{f} {:.0}%", 100.0 * *three as f64 / *n as f64))
                .collect::<Vec<_>>()
                .join(", ")
        );
        println!(
            "{path}: objective {objective:.3}  three-star {:.3}  stars {:.2}  destruction {:.1}  holes {}{}",
            summary.three_star_rate,
            summary.avg_stars,
            summary.avg_destruction,
            base.hole_tiles(),
            paired.map_or(String::new(), |(m, h)| format!(
                "  vs first {m:+.3} [{:+.3}, {:+.3}]",
                m - h,
                m + h
            ))
        );
        table.push(object([
            ("layout", string(path)),
            ("identity", string(base.physical_identity())),
            ("objective", Json::Num(objective)),
            ("three_star_rate", Json::Num(summary.three_star_rate)),
            ("avg_stars", Json::Num(summary.avg_stars)),
            ("avg_destruction", Json::Num(summary.avg_destruction)),
            ("ranked_trophies", Json::Num(summary.ranked_trophies)),
            ("holes", num(base.hole_tiles())),
            (
                "paired_vs_first",
                paired.map_or(Json::Null, |(m, h)| {
                    object([("mean", Json::Num(m)), ("half_width_95", Json::Num(h))])
                }),
            ),
            (
                "utilities",
                Json::Arr(utilities.into_iter().map(Json::Num).collect()),
            ),
        ]));
    }
    write(
        &out.join("score.json"),
        &object([
            ("mode", string(&settings.mode)),
            ("groups", num(groups)),
            ("budget", evaluator.budget.to_json()),
            ("layouts", Json::Arr(table)),
        ]),
    )
}

/// Distance of each `--layouts` file to its nearest `--refs` file (building
/// displacement in tiles, wall mismatch fraction), best of 8 symmetries.
fn novelty(context: &Context, options: &BTreeMap<&str, PathBuf>) -> Result<(), String> {
    let load = |key: &str| -> Result<Vec<(String, crate::novelty::Shape)>, String> {
        let list = options
            .get(key)
            .and_then(|value| value.to_str())
            .ok_or_else(|| format!("novelty requires {key} A.json,B.json,..."))?;
        list.split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|path| {
                let layout = crate::layout::Layout::load(Path::new(path)).map_err(|error| {
                    format!("{path}: {}", crate::util::encode(&error.to_json()))
                })?;
                let shape = crate::novelty::Shape::of(context, &layout)
                    .map_err(|error| format!("{path}: {error:?}"))?;
                Ok((path.to_owned(), shape))
            })
            .collect()
    };
    let (layouts, refs) = (load("--layouts")?, load("--refs")?);
    for (path, shape) in &layouts {
        let mut rows: Vec<_> = refs
            .iter()
            .filter(|(r, _)| r != path)
            .map(|(r, other)| (r, crate::novelty::distance(shape, other)))
            .collect();
        rows.sort_by(|a, b| a.1 .0.total_cmp(&b.1 .0));
        if let Some((nearest, (moved, walls))) = rows.first() {
            println!(
                "{path}: nearest {nearest}  buildings moved {moved:.2} tiles  walls differ {:.0}%",
                walls * 100.0
            );
        }
    }
    Ok(())
}

/// Human seed layouts (`seed_layouts`: paths). A transcription often misses a
/// few walls; the missing ones go on free tiles of the map's border rows, where
/// the generator also parks spare walls, so the seed admits under the search's
/// all-walls policy without changing its structure.
fn seed_layouts(
    context: &Context,
    th: i64,
    config: &Json,
) -> Result<Vec<crate::layout::AdmittedLayout>, String> {
    let Some(paths) = config.get("seed_layouts") else {
        return Ok(Vec::new());
    };
    paths
        .arr()
        .iter()
        .map(|path| seed_layout(context, th, path.str()))
        .collect()
}

/// One layout admitted under the search's all-walls policy, missing walls
/// completed on the map's border rows (also used for `template_layout`).
fn seed_layout(
    context: &Context,
    th: i64,
    path: &str,
) -> Result<crate::layout::AdmittedLayout, String> {
    let want = context
        .rules
        .town_halls
        .get(&th)
        .ok_or("seed layouts need a TH16-18 run")?
        .walls;
    let policy = AdmissionPolicy {
        require_all_walls: true,
        ..AdmissionPolicy::default()
    };
    {
        let mut value = read(Path::new(path))?;
        let mut taken = std::collections::BTreeSet::new();
        for b in value.at("buildings").arr() {
            let key = b.at("key").str();
            let size = context
                .rules
                .document
                .at("buildings")
                .get(key)
                .map_or(1, |rule| rule.at("size").f64() as i64);
            let (x, y) = (b.at("x").f64() as i64, b.at("y").f64() as i64);
            for dx in 0..size {
                for dy in 0..size {
                    taken.insert((x + dx, y + dy));
                }
            }
        }
        for t in value.get("traps").map_or(&[][..], Json::arr) {
            let size = context
                .rules
                .document
                .get("traps")
                .and_then(|traps| traps.get(t.at("key").str()))
                .map_or(2, |rule| rule.at("size").f64() as i64);
            let (x, y) = (t.at("x").f64() as i64, t.at("y").f64() as i64);
            for dx in 0..size {
                for dy in 0..size {
                    taken.insert((x + dx, y + dy));
                }
            }
        }
        let mut walls: Vec<Json> = value.at("walls").arr().to_vec();
        for w in &walls {
            taken.insert((w.arr()[0].f64() as i64, w.arr()[1].f64() as i64));
        }
        let mut added = 0;
        'fill: for row in [0, 43, 1, 42] {
            for col in 0..44 {
                for (x, y) in [(col, row), (row, col)] {
                    if walls.len() >= want {
                        break 'fill;
                    }
                    if taken.insert((x, y)) {
                        walls.push(Json::Arr(vec![num(x as usize), num(y as usize)]));
                        added += 1;
                    }
                }
            }
        }
        if let Json::Obj(fields) = &mut value {
            // Explicit IDs no longer match once walls are added or pieces
            // re-sorted; positional defaults are regenerated on load.
            fields.retain(|(key, _)| key != "instance_ids");
            for (key, field) in fields.iter_mut() {
                if key == "walls" {
                    *field = Json::Arr(walls.clone());
                }
                // IDs follow list order; sorting by key gives seeds with the
                // same inventory the same owned IDs, so crossover can mix them.
                if key == "buildings" || key == "traps" {
                    if let Json::Arr(items) = field {
                        items.sort_by(|a, b| a.at("key").str().cmp(b.at("key").str()));
                    }
                }
            }
        }
        let layout = crate::layout::Layout::from_json(&value)
            .map_err(|error| format!("{path}: {}", crate::util::encode(&error.to_json())))?;
        let base = crate::layout::admit(layout, &context.rules, context.catalog.clone(), &policy)
            .map_err(|error| format!("{path}: {}", crate::util::encode(&error.to_json())))?;
        println!("seed layout {path}: {added} border walls added");
        Ok(base)
    }
}

/// The armies that actually attacked: ranked defenses in a battle log
/// (`{"path": "battles.jsonl", "town_halls": [17]}`), each decoded from its
/// share code into a build at the attacker's Town Hall, with its playbook
/// family. They are compiled as logged armies, not admitted as search genomes.
fn battlelog_armies(root: &Path, log: &Json) -> Result<Vec<(Json, String)>, String> {
    let decoder = clash_data::battlelog::Decoder::load(root)?;
    let path = log.at("path").str();
    let town_halls: Vec<i64> = log.get("town_halls").map_or_else(Vec::new, |v| {
        v.arr().iter().map(|t| t.f64() as i64).collect()
    });
    let text = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let mut armies = Vec::new();
    for (index, line) in text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .enumerate()
    {
        let battle = crate::json::parse(line).map_err(|error| format!("{path}: {error}"))?;
        let th = battle
            .get("opponentTownHallLevel")
            .map_or(0, |v| v.f64() as i64);
        if battle.get("attack").is_some_and(Json::bool)
            || battle.get("battleType").and_then(Json::opt_str) != Some("ranked")
            || (!town_halls.is_empty() && !town_halls.contains(&th))
        {
            continue;
        }
        let code = battle
            .get("armyShareCode")
            .and_then(Json::opt_str)
            .unwrap_or("");
        let army = decoder.decode(code)?;
        let pairs = |key: &str| -> Vec<(String, Json)> {
            let mut out: Vec<(String, Json)> = Vec::new();
            for pair in army.get(key).map_or(&[][..], Json::arr) {
                let (count, name) = (pair.arr()[0].f64(), pair.arr()[1].str().to_owned());
                match out.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, total)) => *total = Json::Num(total.f64() + count),
                    None => out.push((name, Json::Num(count))),
                }
            }
            out
        };
        let mut cc = pairs("cc_troops");
        cc.extend(pairs("cc_spells"));
        let mut heroes = Vec::new();
        let mut loadouts = Vec::new();
        for hero in army.get("heroes").map_or(&[][..], Json::arr) {
            let name = hero.at("hero").str().to_owned();
            let mut parts: Vec<Json> = hero.get("equipment").map_or(&[][..], Json::arr).to_vec();
            parts.resize(2, Json::Null);
            parts.push(hero.get("pet").cloned().unwrap_or(Json::Null));
            loadouts.push((name.clone(), Json::Arr(parts)));
            heroes.push(string(&name));
        }
        let build = object([
            ("archetype", string(format!("log-{index}"))),
            ("build", num(1)),
            ("th", num(th as usize)),
            ("share", num(1)),
            ("three_star", num(0)),
            ("observed", Json::Bool(true)),
            ("troops", Json::Obj(pairs("troops"))),
            ("spells", Json::Obj(pairs("spells"))),
            ("cc", Json::Obj(cc)),
            ("heroes", Json::Arr(heroes)),
            ("loadouts", Json::Obj(loadouts)),
        ]);
        let family = clash_plans::armies::family_of(&build)
            .unwrap_or("generic")
            .to_owned();
        armies.push((build, family));
    }
    if armies.is_empty() {
        return Err("no battle-log armies for these Town Halls".to_owned());
    }
    Ok(armies)
}

/// The scoring manifest: logged armies when given, else the genome population.
#[allow(clippy::too_many_arguments)]
fn scoring_manifest(
    context: &OracleContext<'_, '_>,
    population: &[(ArmyGenome, f64)],
    observed: &[(Json, String)],
    namespace: &str,
    groups: usize,
    seed: i64,
    modifier: Option<String>,
) -> Result<Manifest, String> {
    if observed.is_empty() {
        return manifests(context, population, namespace, groups, seed, modifier);
    }
    if groups / 5 < observed.len() {
        return Err(format!(
            "group budget must cover all five skill bins for every logged army ({} armies)",
            observed.len()
        ));
    }
    let stream = crate::eval::manifest_seed(namespace, seed);
    let mut rows = Vec::new();
    for index in 0..groups {
        let (build, family) = &observed[index % observed.len()];
        let mut group = oracle::group_for_build(
            context,
            build,
            family,
            namespace,
            (stream + index as i64).rem_euclid(1 << 48),
            1.0,
            modifier.clone(),
        )?;
        let skill_bin = (seed.rem_euclid(5) + (index / observed.len()) as i64) % 5;
        for plan in &mut group.plans {
            clash_plans::armies::put(
                plan,
                "strength",
                Json::Num(clash_scoring::scoring::skill(skill_bin)),
            );
        }
        rows.push(group);
    }
    let manifest = Manifest {
        id: namespace.to_owned(),
        groups: rows,
    };
    manifest.validate()?;
    Ok(manifest)
}
