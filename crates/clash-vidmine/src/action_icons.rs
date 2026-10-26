//! Offline, reproducible review of saved crops. Audit pixels are reserved before training.

use crate::icons::{self, Library};
use crate::image::Image;
use crate::json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const SEED: u64 = 0x5641_315f_6175_6469;

pub(crate) fn ids(path: &Path) -> io::Result<Vec<(String, String)>> {
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    for line in fs::read_to_string(path)?.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        if fields.len() < 3 || fields[0].is_empty() {
            return Err(io::Error::other(
                "IDs TSV requires video ID, duration, date",
            ));
        }
        if !fields[0]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || !seen.insert(fields[0].to_owned())
        {
            return Err(io::Error::other("invalid or duplicate video ID"));
        }
        result.push((fields[0].to_owned(), fields[2].to_owned()));
    }
    if result.is_empty() {
        return Err(io::Error::other("empty video ID selection"));
    }
    result.sort();
    Ok(result)
}

pub(crate) fn option<'a>(args: &'a [String], name: &str) -> io::Result<&'a str> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].as_str())
        .ok_or_else(|| io::Error::other(format!("missing {name}")))
}

fn sheets(paths: &[PathBuf], out: &Path, prefix: &str) -> io::Result<()> {
    for (page, chunk) in paths.chunks(100).enumerate() {
        let mut sheet = Image::blank(1000, chunk.len().div_ceil(10) * 126);
        for (i, path) in chunk.iter().enumerate() {
            let icon = icons::read(path)?;
            let mut thumb = Image::blank(90, 104);
            for y in 0..thumb.h {
                for x in 0..thumb.w {
                    let j = (y * thumb.w + x) * 3;
                    thumb.data[j..j + 3]
                        .copy_from_slice(&icon.pixel(x * icon.w / thumb.w, y * icon.h / thumb.h));
                }
            }
            sheet.paste(&thumb, i % 10 * 100, i / 10 * 126 + 16, 1);
            icons::digits(
                &mut sheet,
                &(page * 100 + i).to_string(),
                i % 10 * 100,
                i / 10 * 126,
            );
        }
        sheet.save(&out.join(format!("{prefix}-{page:02}.ppm")))?;
    }
    Ok(())
}

fn crops(root: &Path, selected: &[(String, String)]) -> io::Result<Vec<PathBuf>> {
    let mut result = Vec::new();
    for (id, _) in selected {
        for source in ["slots", "army"] {
            for entry in fs::read_dir(root.join(id).join(source))? {
                let path = entry?.path();
                if path.extension().is_some_and(|s| s == "ppm") {
                    result.push(path);
                }
            }
        }
    }
    result.sort();
    Ok(result)
}

fn cluster(root: &Path, selected: &[(String, String)], out: &Path) -> io::Result<()> {
    if out.join("audit.tsv").exists() || out.join("clusters.tsv").exists() {
        return Err(io::Error::other(
            "review already exists; select a fresh output directory",
        ));
    }
    let paths = crops(root, selected)?;
    let features = paths
        .iter()
        .map(|p| Ok(icons::feature(&icons::read(p)?)))
        .collect::<io::Result<Vec<_>>>()?;
    // Uniform random sample of files, without replacement, fixed before viewing labels.
    let mut shuffled: Vec<_> = (0..paths.len()).collect();
    let mut state = SEED;
    for i in (1..shuffled.len()).rev() {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        shuffled.swap(i, (state >> 32) as usize % (i + 1));
    }
    let held: BTreeSet<_> = shuffled.iter().take(200).copied().collect();
    // Exclude exact duplicate portrait features too, so no audit pixel feature is trained.
    let held_features: BTreeSet<_> = held.iter().map(|i| features[*i].clone()).collect();
    let audit_paths: Vec<_> = shuffled
        .iter()
        .take(200)
        .map(|i| paths[*i].clone())
        .collect();
    let mut audit = String::from("sample\tpath\ttruth\n");
    for (i, path) in audit_paths.iter().enumerate() {
        audit.push_str(&format!("{i}\t{}\t\n", path.display()));
    }
    fs::write(out.join("audit.tsv"), audit)?;
    sheets(&audit_paths, out, "audit")?;
    let mut clusters: Vec<(usize, usize)> = Vec::new();
    let mut membership = String::from("path\tcluster\tdistance\n");
    let mut excluded = 0;
    for (i, path) in paths.iter().enumerate() {
        if held_features.contains(&features[i]) {
            excluded += 1;
            continue;
        }
        let source = path.parent().unwrap().file_name();
        let best = clusters
            .iter()
            .enumerate()
            .filter(|(_, (j, _))| paths[*j].parent().unwrap().file_name() == source)
            .map(|(k, (j, _))| (k, icons::distance(&features[i], &features[*j])))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let (cluster, distance) = if let Some((k, d)) = best.filter(|(_, d)| *d < 0.080) {
            clusters[k].1 += 1;
            (k, d)
        } else {
            clusters.push((i, 1));
            (clusters.len() - 1, 0.0)
        };
        membership.push_str(&format!("{}\t{cluster}\t{distance:.5}\n", path.display()));
    }
    let mut manifest = String::from("cluster\tcount\tpath\tname\n");
    let representatives: Vec<_> = clusters.iter().map(|(i, _)| paths[*i].clone()).collect();
    for (k, (i, count)) in clusters.iter().enumerate() {
        manifest.push_str(&format!("{k}\t{count}\t{}\t\n", paths[*i].display()));
    }
    fs::write(out.join("clusters.tsv"), manifest)?;
    fs::write(out.join("membership.tsv"), membership)?;
    sheets(&representatives, out, "clusters")?;
    fs::write(
        out.join("selection.txt"),
        format!("seed={SEED:#x}\ncrops={}\naudit={}\ntraining_features_excluded={excluded}\nclusters={}\ncluster_radius=0.080\n", paths.len(), held.len(), clusters.len()),
    )?;
    eprintln!(
        "{} crops, {} clusters; {} audit pixels/duplicates excluded",
        paths.len(),
        clusters.len(),
        excluded
    );
    Ok(())
}

fn negative(name: &str) -> bool {
    ["Mixed shifted", "Blank", "Unknown"].contains(&name)
}

pub(crate) struct Classifier {
    slots: Library,
    army: Library,
}

impl Classifier {
    pub(crate) fn load(templates: &Path) -> io::Result<Self> {
        Ok(Self {
            slots: Library::load_dir(&templates.join("icons/va1-slots"))?,
            army: Library::load_dir(&templates.join("icons/va1-army"))?,
        })
    }

    pub(crate) fn identify(&self, path: &Path) -> io::Result<(Option<String>, f64)> {
        let library = if path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|s| s == "slots")
        {
            &self.slots
        } else {
            &self.army
        };
        let (name, confidence) = library.identify(&icons::read(path)?);
        Ok((name.filter(|n| !negative(n)), confidence))
    }
}

fn learn(review: &Path, templates: &Path) -> io::Result<()> {
    let audit = fs::read_to_string(review.join("audit.tsv"))?;
    let mut excluded = BTreeSet::new();
    for line in audit.lines().skip(1) {
        let c: Vec<_> = line.split('\t').collect();
        excluded.insert(icons::feature(&icons::read(Path::new(c[1]))?));
    }
    let manifest = fs::read_to_string(review.join("clusters.tsv"))?;
    let mut planned = Vec::new();
    for line in manifest.lines().skip(1) {
        let c: Vec<_> = line.split('\t').collect();
        if c.len() != 4
            || c[3].is_empty()
            || !c[3].bytes().all(|b| b.is_ascii_alphabetic() || b == b' ')
        {
            return Err(io::Error::other(
                "every reviewed cluster needs an explicit name or rejection label",
            ));
        }
        let path = Path::new(c[2]);
        let feature = icons::feature(&icons::read(path)?);
        if excluded.contains(&feature) {
            return Err(io::Error::other("audit feature leaked into training"));
        }
        let source = if path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|s| s == "slots")
        {
            "va1-slots"
        } else {
            "va1-army"
        };
        planned.push((
            templates.join(format!(
                "icons/{source}/{}--va1-{}.txt",
                c[3].replace(' ', "_"),
                c[0]
            )),
            feature,
            c[3].to_owned(),
            source.to_owned(),
            c[0].to_owned(),
        ));
    }
    // Screen the training review itself, before opening the audit. Isolated labels
    // and near-identical pixels with conflicting labels must not become templates.
    let mut accepted = Vec::new();
    let mut screening = String::from("cluster\tlabel\tpeer_distance\tconflict_distance\ttrained\n");
    for (i, (_, feature, name, source, id)) in planned.iter().enumerate() {
        let mut peer: f64 = 1.0;
        let mut conflict: f64 = 1.0;
        for (j, (_, other, label, domain, _)) in planned.iter().enumerate() {
            if i == j || source != domain {
                continue;
            }
            let distance = icons::distance(feature, other);
            if name == label {
                peer = peer.min(distance);
            } else {
                conflict = conflict.min(distance);
            }
        }
        let trained = negative(name) || (peer <= 0.11 && conflict >= 0.055);
        screening.push_str(&format!(
            "{id}\t{name}\t{peer:.5}\t{conflict:.5}\t{trained}\n"
        ));
        accepted.push(trained);
    }
    for source in ["va1-slots", "va1-army"] {
        let dir = templates.join("icons").join(source);
        fs::create_dir_all(&dir)?;
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|s| s == "txt") {
                fs::remove_file(path)?;
            }
        }
    }
    for ((path, feature, _, _, _), accepted) in planned.into_iter().zip(accepted) {
        if accepted {
            let contents = feature
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(" ")
                + "\n";
            fs::write(path, contents)?;
        }
    }
    fs::write(review.join("training-screen.tsv"), screening)?;
    fs::write(templates.join("icons/reviewed-va1-clusters.tsv"), manifest)
}

fn label(review: &Path, audit: bool) -> io::Result<()> {
    let mut labels = BTreeMap::new();
    let codebook: BTreeMap<_, _> = fs::read_to_string(review.join("reviewed-codebook.tsv"))?
        .lines()
        .skip(1)
        .filter_map(|line| {
            line.split_once('\t')
                .map(|(a, b)| (a.to_owned(), b.to_owned()))
        })
        .collect();
    let codes_path = if audit {
        "audit-codes.tsv"
    } else {
        "reviewed-codes.tsv"
    };
    for line in fs::read_to_string(review.join(codes_path))?.lines().skip(1) {
        let (first, codes) = line
            .split_once('\t')
            .ok_or_else(|| io::Error::other("review row requires first ID and codes"))?;
        let first = first.parse::<usize>().map_err(io::Error::other)?;
        for (offset, code) in codes.split_whitespace().enumerate() {
            let name = codebook
                .get(code)
                .ok_or_else(|| io::Error::other(format!("unknown review code {code}")))?;
            if labels.insert(first + offset, name.clone()).is_some() {
                return Err(io::Error::other("duplicate review ID"));
            }
        }
    }
    let manifest_path = if audit { "audit.tsv" } else { "clusters.tsv" };
    let mut manifest = if audit {
        String::from("sample\tpath\ttruth\n")
    } else {
        String::from("cluster\tcount\tpath\tname\n")
    };
    for line in fs::read_to_string(review.join(manifest_path))?
        .lines()
        .skip(1)
    {
        let c: Vec<_> = line.split('\t').collect();
        let id = c[0].parse::<usize>().map_err(io::Error::other)?;
        let name = labels
            .get(&id)
            .ok_or_else(|| io::Error::other(format!("cluster {id} is unreviewed")))?;
        if audit {
            manifest.push_str(&format!("{}\t{}\t{name}\n", c[0], c[1]));
        } else {
            manifest.push_str(&format!("{}\t{}\t{}\t{name}\n", c[0], c[1], c[2]));
        }
    }
    fs::write(review.join(manifest_path), manifest)
}

fn score(review: &Path, templates: &Path) -> io::Result<()> {
    let classifier = Classifier::load(templates)?;
    let mut scores = BTreeMap::<String, [usize; 5]>::new();
    let mut predictions = String::from("sample\tpath\ttruth\tprediction\tconfidence\n");
    for line in fs::read_to_string(review.join("audit.tsv"))?
        .lines()
        .skip(1)
    {
        let c: Vec<_> = line.split('\t').collect();
        if c.len() != 3 || c[2].is_empty() {
            return Err(io::Error::other(
                "audit requires explicit truth on every sample",
            ));
        }
        let path = Path::new(c[1]);
        let (name, confidence) = classifier.identify(path)?;
        let source = path
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        for group in [source.as_str(), "all"] {
            let s = scores.entry(group.to_owned()).or_default();
            s[0] += 1;
            s[1] += usize::from(!negative(c[2]));
            s[2] += usize::from(name.is_some());
            s[3] += usize::from(name.as_deref() == Some(c[2]));
            s[4] += usize::from(name.is_some() && name.as_deref() != Some(c[2]));
        }
        predictions.push_str(&format!(
            "{}\t{}\t{}\t{}\t{confidence:.5}\n",
            c[0],
            c[1],
            c[2],
            name.as_deref().unwrap_or("unknown")
        ));
    }
    fs::write(review.join("audit-predictions.tsv"), predictions)?;
    let mut report = String::from("source\ttotal\tidentifiable\tnamed\tcorrect\twrong\tprecision\tabstention\tidentifiable_recall\n");
    for (group, [n, visible, named, correct, wrong]) in scores {
        report.push_str(&format!(
            "{group}\t{n}\t{visible}\t{named}\t{correct}\t{wrong}\t{:.5}\t{:.5}\t{:.5}\n",
            correct as f64 / named.max(1) as f64,
            (n - named) as f64 / n as f64,
            correct as f64 / visible.max(1) as f64
        ));
    }
    eprint!("{report}");
    fs::write(review.join("audit-score.tsv"), report)
}

fn update(root: &Path, selected: &[(String, String)], templates: &Path) -> io::Result<()> {
    let classifier = Classifier::load(templates)?;
    for (id, _) in selected {
        let dir = root.join(id);
        for path in icons::attack_paths(&dir)? {
            let mut attack = Value::parse(&fs::read_to_string(&path)?)?;
            if attack.get("va1_naming_before") == &Value::Null {
                let mut before = BTreeMap::new();
                for field in ["slots", "army_cards", "deployments"] {
                    let cards = attack.get(field).array();
                    before.insert(format!("{field}_total"), Value::from(cards.len() as f64));
                    before.insert(
                        format!("{field}_named"),
                        Value::from(
                            cards
                                .iter()
                                .filter(|c| c.get("name").string().is_some())
                                .count() as f64,
                        ),
                    );
                }
                attack.set("va1_naming_before", Value::Object(before));
            }
            let mut names = BTreeMap::new();
            for field in ["slots", "army_cards"] {
                if let Some(cards) = attack.object_array_mut(field) {
                    for card in cards {
                        let Some(icon) = card.get("icon").string() else {
                            continue;
                        };
                        let (name, confidence) = classifier.identify(&dir.join(icon))?;
                        if field == "slots" {
                            names.insert(
                                card.get("slot").number().unwrap_or(0.0) as usize,
                                name.clone(),
                            );
                        }
                        card.set("name", name.as_deref().map_or(Value::Null, Value::from));
                        card.set("name_confidence", Value::from(confidence));
                        card.set("name_method", Value::from("VA1 reviewed source-specific portrait templates; rejection templates; held-out audit"));
                    }
                }
            }
            if let Some(events) = attack.object_array_mut("deployments") {
                for event in events {
                    let name = event
                        .get("slot")
                        .number()
                        .and_then(|s| names.get(&(s as usize)))
                        .and_then(|n| n.as_deref());
                    event.set("name", name.map_or(Value::Null, Value::from));
                }
            }
            attack.set(
                "icon_library_version",
                Value::from("va1-source-specific-v1"),
            );
            fs::write(path, attack.encode() + "\n")?;
        }
    }
    Ok(())
}

pub(crate) fn command(args: &[String], templates: &Path) -> io::Result<()> {
    let stage = args.first().map(String::as_str).unwrap_or("");
    let out = Path::new(option(args, "--out")?);
    fs::create_dir_all(out)?;
    match stage {
        "cluster" | "update" => {
            let root = Path::new(option(args, "--in")?);
            let selected = ids(Path::new(option(args, "--ids")?))?;
            if stage == "cluster" {
                cluster(root, &selected, out)
            } else {
                update(root, &selected, templates)
            }
        }
        "learn" => learn(out, templates),
        "label" => label(out, false),
        "label-audit" => label(out, true),
        "crosscheck" => {
            let library = Library::load(templates)?;
            let mut report = String::from("cluster\tcandidates\n");
            for line in fs::read_to_string(out.join("clusters.tsv"))?
                .lines()
                .skip(1)
            {
                let c: Vec<_> = line.split('\t').collect();
                let ranks = library.rank(&icons::read(Path::new(c[2]))?);
                report.push_str(&format!("{}\t{:?}\n", c[0], &ranks[..ranks.len().min(3)]));
            }
            fs::write(out.join("prior-library-crosscheck.tsv"), report)
        }
        "score" => score(out, templates),
        "verify-update" => {
            let root = Path::new(option(args, "--in")?);
            let before = Path::new(option(args, "--before")?);
            let selected = ids(Path::new(option(args, "--ids")?))?;
            let strip_names = |attack: &mut Value| {
                if let Value::Object(fields) = attack {
                    fields.remove("icon_library_version");
                    fields.remove("va1_naming_before");
                }
                for field in ["slots", "army_cards", "deployments"] {
                    if let Some(items) = attack.object_array_mut(field) {
                        for item in items {
                            if let Value::Object(fields) = item {
                                fields.remove("name");
                                if field != "deployments" {
                                    fields.remove("name_confidence");
                                    fields.remove("name_method");
                                }
                            }
                        }
                    }
                }
            };
            let mut checked = 0;
            for (id, _) in selected {
                for path in icons::attack_paths(&root.join(&id))? {
                    let original_path = before.join(&id).join(path.file_name().unwrap());
                    let mut original = Value::parse(&fs::read_to_string(&original_path)?)?;
                    let mut current = Value::parse(&fs::read_to_string(&path)?)?;
                    strip_names(&mut original);
                    strip_names(&mut current);
                    if original != current {
                        return Err(io::Error::other(format!(
                            "non-naming evidence changed: {}",
                            path.display()
                        )));
                    }
                    checked += 1;
                }
            }
            fs::write(out.join("preservation.txt"), format!("{checked} attack JSONs: all non-naming fields equal the pre-VA1 working copy\n"))
        }
        _ => Err(io::Error::other(
            "timeline-icons cluster|learn|score|update --out REVIEW [--in DIR --ids TSV]",
        )),
    }
}
