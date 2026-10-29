//! Shared harness: run a model exhaustively (BFS), say how big it was and how long it took, and
//! print each property's counterexample one step per line.
//!
//! Stateright's BFS keeps the path of the *last* violating state it looked at before it stops
//! (`checker/bfs.rs`: `discoveries.insert` overwrites), so with several properties in one run a
//! counterexample can be longer than needed. The harness therefore checks everything once (for
//! the counts), then each discovered property alone (`only`), which stops at its first, shortest,
//! discovery.

pub mod real;

use std::fmt::Debug;
use std::hash::Hash;
use std::sync::Mutex;
use std::time::Instant;

use stateright::{Checker, Model, Property};

static ONLY: Mutex<Option<&'static str>> = Mutex::new(None);

/// A model's properties, as the harness asks for them: all, or the one being shortened.
pub fn only<M: Model>(properties: Vec<Property<M>>) -> Vec<Property<M>> {
    match *ONLY.lock().unwrap() {
        None => properties,
        Some(name) => properties.into_iter().filter(|p| p.name == name).collect(),
    }
}

/// Checks `model` exhaustively; prints states, time and every discovery (for `always` and
/// `eventually`: a counterexample; for `sometimes`: an example). Returns the discoveries' names.
pub fn check<M>(label: &str, model: M) -> Vec<&'static str>
where
    M: Model + Clone + Send + Sync + 'static,
    M::State: Hash + Send + Sync + Clone + PartialEq + Debug + 'static,
    M::Action: Clone + PartialEq + Debug,
{
    check_to(label, model, None)
}

/// As `check`, to at most `depth` steps when given.
pub fn check_to<M>(label: &str, model: M, depth: Option<usize>) -> Vec<&'static str>
where
    M: Model + Clone + Send + Sync + 'static,
    M::State: Hash + Send + Sync + Clone + PartialEq + Debug + 'static,
    M::Action: Clone + PartialEq + Debug,
{
    let run = |model: M| {
        let builder = model.checker().threads(1);
        match depth {
            Some(depth) => builder.target_max_depth(depth).spawn_bfs().join(),
            None => builder.spawn_bfs().join(),
        }
    };
    *ONLY.lock().unwrap() = None;
    let started = Instant::now();
    let checker = run(model.clone());
    let took = started.elapsed();
    println!(
        "== {label}: {} states ({} unique), depth {}, {:.3} s",
        checker.state_count(),
        checker.unique_state_count(),
        checker.max_depth(),
        took.as_secs_f64()
    );
    let mut names: Vec<&'static str> = checker.discoveries().into_keys().collect();
    names.sort();
    for &name in &names {
        *ONLY.lock().unwrap() = Some(name);
        let alone = run(model.clone());
        let path = alone.discovery(name).expect("found alone as with the others");
        println!("  {name}:");
        for (i, (state, action)) in path.into_vec().into_iter().enumerate() {
            match action {
                Some(action) => println!("    {i:>2}. {state:?}\n        -> {action:?}"),
                None => println!("    {i:>2}. {state:?}"),
            }
        }
    }
    *ONLY.lock().unwrap() = None;
    names
}
