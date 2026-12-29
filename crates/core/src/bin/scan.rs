fn main() -> anyhow::Result<()> {
    let (sessions, problem) = valoclip_core::session::load()?;
    if let Some(p) = problem {
        println!("could not fetch new matches: {p}");
    }
    println!("{} recordings on disk", sessions.len());
    for s in sessions.iter().filter(|s| !s.matches.is_empty()) {
        println!("{}", s.recording.file.display());
        for m in &s.matches {
            println!(
                "  {} {} as {} {}:{} won={} {:?} rounds {}",
                m.map.name,
                m.mode,
                m.agent.name,
                m.score.0,
                m.score.1,
                m.won,
                m.kda,
                m.rounds.len()
            );
            for k in &m.marks {
                println!(
                    "    {:7.2} {:?} R{} streak {} {} ({}) with {}",
                    k.at,
                    k.kind,
                    k.round,
                    k.streak,
                    k.other.name,
                    if k.other_name.is_empty() { "no name" } else { "named" },
                    k.weapon.name
                );
            }
        }
    }
    Ok(())
}
