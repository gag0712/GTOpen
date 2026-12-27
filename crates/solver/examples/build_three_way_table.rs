//! Count the exact 3-way equity table again and store it, or say that the
//! stored one is right.
//!
//!     cargo run --release -p solver --example build_three_way_table
use solver::preflop::three_way::{ThreeWayTable, EXACT_PATH};

fn main() {
    let start = std::time::Instant::now();
    let table = ThreeWayTable::counted();
    println!("counted in {:.0} s", start.elapsed().as_secs_f64());
    if std::fs::read(EXACT_PATH).is_ok_and(|stored| stored == table.file()) {
        println!("{EXACT_PATH} holds the same numbers");
        return;
    }
    table.save(EXACT_PATH).expect(EXACT_PATH);
    println!("{EXACT_PATH} written");
}
