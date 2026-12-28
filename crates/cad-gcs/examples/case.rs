//! One corpus case looked at closely, for finding a generator's mistake or a
//! difference's cause: each relation's residual at the geometry the case was
//! built round and at the engine's solution, and the engine's report.
//!
//!     cargo run -p cad-gcs --example case -- <case name>

use cad_gcs::corpus;

fn main() {
    let name = std::env::args().nth(1).expect("a case's name");
    let cases = corpus::cases();
    let case = cases.iter().find(|c| c.name == name).expect("no such case");
    let engine = corpus::solve(case);
    let at = |geometry: &[cad_protocol::sketch::GeometryItem]| {
        let mut s = case.state.clone();
        s.geometry = geometry.to_vec();
        corpus::residuals(&s)
    };
    let built = case.solution.as_deref().map(at);
    let solved = at(&engine.geometry);
    println!("relation: residual as built, solved");
    for (i, c) in case.state.constraints.iter().enumerate() {
        let show = |v: &Option<Vec<f64>>| {
            v.as_ref()
                .map_or("-".to_owned(), |v| format!("{:.1e}", v[i]))
        };
        println!(
            "{i:3} {:?} {:?} {:?} {:?} {:?}: {} {:.1e}",
            c.kind,
            c.first,
            c.second,
            c.third,
            c.value,
            show(&built),
            solved[i]
        );
    }
    let r = &engine.solve;
    println!("engine: {:?}", r);
}
