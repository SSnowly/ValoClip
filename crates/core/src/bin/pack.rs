fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [from, to] = a.as_slice() else { anyhow::bail!("pack <from> <to>") };
    std::fs::create_dir_all(to)?;
    let version = std::env::var("VALOCLIP_VERSION").unwrap_or(env!("CARGO_PKG_VERSION").into());
    let r = valoclip_core::update::pack(from.as_ref(), to.as_ref(), &version)?;
    for f in &r.files {
        println!("{:>6.1} MB  {}", f.packed as f64 / 1e6, f.path);
    }
    println!("ValoClip {}", r.version);
    Ok(())
}
