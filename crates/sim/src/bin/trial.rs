//! Flies the automatic test flights of the aircraft in the packs and prints the results. Exits with an error when a goal is missed.

use anyhow::{Context, Result, bail};
use kazakiri_data::{Id, Library};
use kazakiri_sim::{Kinds, trial};
use std::path::Path;

fn main() -> Result<()> {
    let mut arguments = std::env::args().skip(1);
    let Some(packs) = arguments.next() else { bail!("usage: trial <packs folder> [<unit>...]; without units, all aircraft are tested") };
    let library = Library::load(Path::new(&packs))?;
    let kinds = Kinds::new(&library)?;
    let named: Vec<Id> = arguments.map(Id).collect();
    let chosen = if named.is_empty() { kinds.iter().filter(|k| k.aircraft.is_some()).cloned().collect() } else { named.iter().map(|id| kinds.get(id).cloned()).collect::<Result<Vec<_>>>()? };
    let mut missed = 0;
    for kind in chosen {
        let craft = kind.aircraft.as_ref().with_context(|| format!("unit \"{}\" is not an aircraft", kind.id))?;
        println!("{} ({})", kind.id, kind.def.name.get("en"));
        println!("  {:#.3?}", craft.c);
        println!("  corner speed {:.0} m/s", trial::corner_speed(craft));
        for r in trial::measure(craft) {
            println!("  {:<5} {:<26} goal {:8.2} measured {:8.2} {}", if r.passed() { "ok" } else { "MISS" }, r.name, r.goal, r.measured, r.unit);
            missed += !r.passed() as usize;
        }
    }
    if missed > 0 {
        bail!("{missed} goals missed");
    }
    Ok(())
}
