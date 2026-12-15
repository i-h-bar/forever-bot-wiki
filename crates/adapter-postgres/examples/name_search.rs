//! Times fuzzy name searches over a real catalog; fails at 10 ms or more.
//!
//! `BOT_DATABASE_URL=postgres://… cargo run --release -p wowbot-adapter-postgres --example name_search`

use std::error::Error;
use std::hint::black_box;
use std::time::{Duration, Instant};

use wowbot_adapter_postgres::PgReader;
use wowbot_app::Names;
use wowbot_domain::{Matches, NameIndex, NameQuery};

const TARGET: Duration = Duration::from_millis(10);
const ROUNDS: usize = 200;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let reader = PgReader::connect(&std::env::var("BOT_DATABASE_URL")?).await?;
    let start = Instant::now();
    let names = reader.names().await?;
    let read = start.elapsed();
    let start = Instant::now();
    let index = NameIndex::new(names);
    println!(
        "{} names: read in {read:.0?}, prepared in {:.0?}",
        index.len(),
        start.elapsed()
    );

    let long = "the long road ".repeat(6);
    let mut slow = false;
    for text in [
        "sword",
        "crual barb",
        "tunderfurry",
        "smites mighty hamer",
        "signet ring of the bronze dragonflight",
        long.get(..80).unwrap_or(&long),
    ] {
        let query = NameQuery::new(text, None).ok_or("empty query")?;
        let mut times = Vec::with_capacity(ROUNDS);
        let mut found = Matches::Nothing;
        for _ in 0..ROUNDS {
            let start = Instant::now();
            found = black_box(index.search(black_box(&query)));
            times.push(start.elapsed());
        }
        times.sort();
        let at = |i: usize| times.get(i).copied().unwrap_or_default();
        let (median, p99) = (at(ROUNDS / 2), at(ROUNDS * 99 / 100));
        slow |= p99 >= TARGET;
        let found = match found {
            Matches::Nothing => 0,
            Matches::One(_) => 1,
            Matches::Choice { total, .. } => total,
        };
        println!("{median:>9.2?} median {p99:>9.2?} p99 {found:>3} found  {text}");
    }
    if slow {
        return Err(format!("a search took {TARGET:?} or more").into());
    }
    Ok(())
}
