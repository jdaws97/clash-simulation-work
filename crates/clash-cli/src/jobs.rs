//! CLI adapters for prepared jobs, runner benchmarks and battle traces.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use crate::catalog::Catalog;
use crate::json::{self, Json};
use crate::load::Node;
use crate::runner::{Job, PreparedInputs, RunError, Runner};
use crate::state::Battle;
use crate::trace;

fn read(path: &Path) -> Result<Json, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    json::parse(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn build_job(input: &Json, index: usize, catalog: Arc<Catalog>) -> Result<Battle, String> {
    Node::new(input, "jobs").keys(&["layouts", "plans", "jobs"]);
    let jobs = input.at("jobs").arr();
    let job = jobs
        .get(index)
        .unwrap_or_else(|| panic!("job index {index} outside {} jobs", jobs.len()));
    let inputs = PreparedInputs::new(
        input.at("layouts").arr().to_vec(),
        input.at("plans").arr().to_vec(),
    );
    Runner::new(catalog, inputs)
        .build(&Job::from_json(job))
        .map_err(|error| error.to_string())
}

pub fn command(command: &str, paths: &[PathBuf], catalog: Arc<Catalog>) -> Result<(), String> {
    match command {
        "trace-job" if paths.len() == 3 => {
            let input = read(&paths[0])?;
            let index = paths[1]
                .to_str()
                .ok_or("invalid job index")?
                .parse::<usize>()
                .map_err(|_| "invalid job index")?;
            let mut battle = build_job(&input, index, catalog)?;
            let file = File::create(&paths[2])
                .map_err(|error| format!("{}: {error}", paths[2].display()))?;
            let mut out = BufWriter::new(file);
            trace::write_trace(&mut battle, &mut out).map_err(|error| error.to_string())?;
            out.flush().map_err(|error| error.to_string())
        }
        "jobs" if paths.len() == 2 || paths.len() == 4 => {
            let threads = thread_count(paths, 2)?;
            run(&read(&paths[0])?, &paths[1], threads, catalog)
        }
        "bench-runner" if paths.len() == 1 || paths.len() == 3 => {
            let threads = thread_count(paths, 1)?;
            let inputs = PreparedInputs::load(&paths[0])?;
            bench(&Runner::new(catalog, inputs), threads)
        }
        _ => Err("usage: trace-job <jobs.json> <k> <trace.txt> | jobs <jobs.json> <results.jsonl> [--threads N] | bench-runner <jobs.json> [--threads N]".to_owned()),
    }
}

fn thread_count(paths: &[PathBuf], required: usize) -> Result<usize, String> {
    let threads = if paths.len() == required + 2 {
        if paths[required].as_os_str() != "--threads" {
            return Err("expected --threads N".to_owned());
        }
        paths[required + 1]
            .to_str()
            .ok_or("invalid thread count")?
            .parse::<usize>()
            .map_err(|_| "invalid thread count")?
    } else {
        std::thread::available_parallelism().map_or(1, |value| value.get())
    };
    if threads == 0 {
        return Err("thread count must be positive".to_owned());
    }
    Ok(threads)
}

fn report_error(error: RunError) -> String {
    if let RunError::Jobs(failures) = &error {
        for failure in failures {
            eprintln!("job {}: {}", failure.index, failure.message);
        }
    }
    error.to_string()
}

fn run(input: &Json, output: &Path, threads: usize, catalog: Arc<Catalog>) -> Result<(), String> {
    let runner = Runner::new(catalog, PreparedInputs::from_json(input));
    let jobs = &runner.inputs().jobs;
    let count = jobs.len();
    let started = Instant::now();
    let results = runner.run(jobs, threads).map_err(report_error)?;
    let elapsed = started.elapsed().as_secs_f64();
    let file = File::create(output).map_err(|error| format!("{}: {error}", output.display()))?;
    let mut out = BufWriter::new(file);
    for (index, result) in results.into_iter().enumerate() {
        writeln!(
            out,
            "{{\"job\":{index},\"stars\":{},\"destruction\":{},\"th_destroyed\":{},\"time\":{},\"units_left\":{}}}",
            result.stars,
            result.destruction,
            result.th_destroyed,
            trace::py_float_repr(result.time),
            result.units_left,
        )
        .map_err(|error| error.to_string())?;
    }
    out.flush().map_err(|error| error.to_string())?;
    println!(
        "battles={count} wall_seconds={elapsed:.6} battles_per_second={:.3}",
        count as f64 / elapsed,
    );
    Ok(())
}

fn bench(runner: &Runner, threads: usize) -> Result<(), String> {
    let jobs = &runner.inputs().jobs;
    let started = Instant::now();
    let first = runner.run(jobs, threads).map_err(report_error)?;
    let first_elapsed = started.elapsed().as_secs_f64();
    let started = Instant::now();
    let second = runner.run(jobs, threads).map_err(report_error)?;
    let second_elapsed = started.elapsed().as_secs_f64();
    println!(
        "run=1 battles={} wall_seconds={first_elapsed:.6}",
        jobs.len()
    );
    println!(
        "run=2 battles={} wall_seconds={second_elapsed:.6}",
        jobs.len()
    );
    println!("identical={}", first == second);
    Ok(())
}
