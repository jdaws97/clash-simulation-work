use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use clash_data::catalog::Catalog;
use clash_data::json::Json;

use crate::scoring::{self, attacker_trophies, defender_trophies, list, put, string};
use crate::scouting::{analyze_visible_geometry, hidden_sample};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn load_catalog() -> Arc<Catalog> {
    let path = repo_root().join("data/generated/catalog.json");
    Arc::new(Catalog::load(&path).expect("load pinned catalog"))
}

fn compartmentalized_layout(th: i64) -> Json {
    let mut walls = Vec::new();
    for x in 10..=34 {
        walls.push(Json::Arr(vec![Json::Num(x as f64), Json::Num(10.0)]));
        walls.push(Json::Arr(vec![Json::Num(x as f64), Json::Num(34.0)]));
    }
    for y in 11..34 {
        walls.push(Json::Arr(vec![Json::Num(10.0), Json::Num(y as f64)]));
        walls.push(Json::Arr(vec![Json::Num(34.0), Json::Num(y as f64)]));
    }
    for x in 11..34 {
        if !(20..=24).contains(&x) {
            walls.push(Json::Arr(vec![Json::Num(x as f64), Json::Num(22.0)]));
        }
    }
    let b = |key: &str, x: i64, y: i64| {
        scoring::object(vec![
            ("key", string(key)),
            ("x", Json::Num(x as f64)),
            ("y", Json::Num(y as f64)),
        ])
    };
    let buildings = vec![
        b("th", 20, 20),
        b("cc", 20, 14),
        b("mono", 20, 26),
        b("scatter", 13, 14),
        b("scatter", 28, 26),
        b("inferno", 14, 26),
        b("inferno", 28, 14),
        b("xbow", 13, 18),
        b("xbow", 28, 18),
        b("ad", 12, 11),
        b("ad", 29, 11),
        b("ad", 12, 30),
        b("ad", 29, 30),
        b("wt", 16, 11),
        b("wt", 25, 30),
        b("bt", 25, 11),
        b("cannon", 16, 30),
        b("camp", 5, 18),
        b("camp", 36, 18),
        b("gm", 6, 12),
        b("ec", 36, 28),
    ];
    let mut layout = Json::Obj(Vec::new());
    put(&mut layout, "town_hall", Json::Num(th as f64));
    put(&mut layout, "walls", Json::Arr(walls));
    put(&mut layout, "buildings", Json::Arr(buildings));
    put(&mut layout, "heroes", Json::Arr(Vec::new()));
    put(&mut layout, "traps", Json::Arr(Vec::new()));
    put(&mut layout, "cc_troops", Json::Arr(Vec::new()));
    layout
}

#[test]
fn legends_trophy_table_matches_exact_boundaries() {
    assert_eq!(attacker_trophies(3, 100.0), 40);
    assert_eq!(defender_trophies(3, 100.0), 0);
    assert_eq!(attacker_trophies(2, 50.0), 16);
    assert_eq!(attacker_trophies(2, 99.0), 32);
    assert_eq!(defender_trophies(2, 80.0), 14);
    assert_eq!(attacker_trophies(1, 50.0), 10);
    assert_eq!(defender_trophies(1, 50.0), 30);
    assert_eq!(attacker_trophies(0, 49.0), 4);
    assert_eq!(defender_trophies(0, 0.0), 40);
}

#[test]
fn hidden_sample_is_strictly_visible_only_and_avoids_outer_grass_for_heavy_traps() {
    let catalog = load_catalog();
    for th in [16, 17, 18] {
        let base = compartmentalized_layout(th);
        let geom = analyze_visible_geometry(&base, &catalog).expect("analyze visible geometry");

        let mut mutated = base.clone();
        let mut mutated_buildings = list(&mutated, "buildings").to_vec();
        mutated_buildings.push(scoring::object(vec![
            ("key", string("tesla")),
            ("x", Json::Num(2.0)),
            ("y", Json::Num(2.0)),
        ]));
        put(&mut mutated, "buildings", Json::Arr(mutated_buildings));
        put(
            &mut mutated,
            "traps",
            Json::Arr(vec![scoring::object(vec![
                ("key", string("giant")),
                ("x", Json::Num(1.0)),
                ("y", Json::Num(1.0)),
            ])]),
        );
        put(
            &mut mutated,
            "cc_troops",
            Json::Arr(vec![string("Dragon"), string("Dragon")]),
        );

        assert_eq!(
            hidden_sample(&base, &catalog, 42).expect("base sample"),
            hidden_sample(&mutated, &catalog, 42).expect("mutated sample"),
            "hidden_sample must never depend on actual traps, teslas, or CC"
        );

        let mut giga_total = 0usize;
        let mut giga_interior = 0usize;
        let mut giant_total = 0usize;
        let mut giant_interior = 0usize;
        let mut interior_teslas = 0usize;
        let mut total_teslas = 0usize;
        let mut tornado_near_th = 0usize;
        let mut tornado_total = 0usize;
        let mut seen_cc_troops = BTreeSet::new();

        for seed in 0..40 {
            let sample = hidden_sample(&base, &catalog, 1000 + seed).expect("sample");
            for trap in list(&sample, "traps") {
                let key = trap.at("key").str();
                let x = trap.at("x").i64();
                let y = trap.at("y").i64();
                match key {
                    "giga" => {
                        giga_total += 1;
                        if geom.interior_coverage(x, y, 2) == 4 {
                            giga_interior += 1;
                        }
                    }
                    "giant" => {
                        giant_total += 1;
                        if geom.interior_coverage(x, y, 2) == 4 {
                            giant_interior += 1;
                        }
                    }
                    "tornado" => {
                        tornado_total += 1;
                        let dist = (x as f64 + 0.5 - geom.th_center.0)
                            .hypot(y as f64 + 0.5 - geom.th_center.1);
                        if dist <= 10.0 {
                            tornado_near_th += 1;
                        }
                    }
                    _ => {}
                }
            }
            for b in list(&sample, "buildings") {
                if b.at("key").str() == "tesla" {
                    total_teslas += 1;
                    if geom.interior_coverage(b.at("x").i64(), b.at("y").i64(), 2) == 4 {
                        interior_teslas += 1;
                    }
                }
            }
            for t in list(&sample, "cc_troops") {
                seen_cc_troops.insert(t.str().to_owned());
            }
        }
        if th >= 17 {
            assert_eq!(giga_interior, giga_total);
        }
        assert!(giant_interior * 100 >= giant_total * 95);
        assert!(interior_teslas * 100 >= total_teslas * 70);
        assert!(tornado_near_th * 100 >= tornado_total * 80);
        assert!(seen_cc_troops.len() >= 4);
    }
}

#[test]
fn visible_giga_is_fixed_and_reserves_all_four_tiles() {
    let catalog = load_catalog();
    let mut base = compartmentalized_layout(17);
    let giga = scoring::object(vec![
        ("key", string("giga")),
        ("x", Json::Num(1.)),
        ("y", Json::Num(3.)),
    ]);
    put(&mut base, "traps", Json::Arr(vec![giga.clone()]));
    for seed in 0..4 {
        let sample = hidden_sample(&base, &catalog, seed).unwrap();
        let traps = list(&sample, "traps");
        assert_eq!(traps[0], giga);
        for t in traps.iter().skip(1).chain(
            list(&sample, "buildings")
                .iter()
                .filter(|b| b.at("key").str() == "tesla"),
        ) {
            assert_ne!(t.at("key").str(), "giga");
            let side = if matches!(t.at("key").str(), "giant" | "tesla") {
                2
            } else {
                1
            };
            let (x, y) = (t.at("x").i64(), t.at("y").i64());
            assert!(x >= 3 || x + side <= 1 || y >= 5 || y + side <= 3);
        }
    }
}
