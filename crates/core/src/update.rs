use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const UPDATER: &str = "Update.exe";
pub const APP: &str = "app/valoclip.exe";
pub const LIST: &str = "files.json";
const INSTALLED: &str = "installed.json";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub files: Vec<File>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct File {
    pub path: String,
    pub asset: String,
    pub size: u64,
    pub packed: u64,
    pub sha256: String,
}

fn feed() -> String {
    std::env::var("VALOCLIP_FEED")
        .unwrap_or_else(|_| "https://github.com/SSnowly/ValoClip/releases/latest/download".into())
}

pub fn root() -> PathBuf {
    let other = std::env::var_os("VALOCLIP_ROOT").map(PathBuf::from);
    other.unwrap_or_else(|| crate::local_app_data().join("Programs").join("ValoClip"))
}

pub fn installed_root() -> Option<PathBuf> {
    let root = std::env::current_exe().ok()?.parent()?.parent()?.to_owned();
    root.join(UPDATER).exists().then_some(root)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent("ValoClip")
        .timeout_resolve(Some(Duration::from_secs(8)))
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .build()
        .into()
}

fn plain(path: &str) -> bool {
    let name = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && !s.ends_with('.')
            && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    };
    match path.split_once('/') {
        Some((dir, file)) => dir == "app" && name(file),
        None => name(path),
    }
}

pub fn latest() -> Result<Release> {
    let r: Release = agent().get(format!("{}/{LIST}", feed())).call()?.body_mut().read_json()?;
    ensure!(
        r.files.iter().all(|f| plain(&f.path) && plain(&f.asset) && !f.asset.contains('/')),
        "the list of files is broken"
    );
    ensure!(r.files.iter().any(|f| f.path == APP), "the list of files has no app");
    Ok(r)
}

pub fn installed(root: &Path) -> Option<Release> {
    serde_json::from_slice(&std::fs::read(root.join(INSTALLED)).ok()?).ok()
}

pub fn newer(root: &Path) -> Option<String> {
    let (have, new) = (installed(root)?, latest().ok()?);
    (have != new).then_some(new.version)
}

pub fn hash(file: &Path) -> Result<String> {
    let mut h = Sha256::new();
    std::io::copy(&mut std::fs::File::open(file)?, &mut h)?;
    Ok(hex(h))
}

fn hex(h: Sha256) -> String {
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

pub fn needed(root: &Path, new: &Release) -> Vec<File> {
    let have = installed(root);
    let same = |f: &&File| {
        let here = root.join(&f.path);
        if here.metadata().map(|m| m.len()).ok() != Some(f.size) {
            return false;
        }
        match &have {
            Some(h) => h.files.iter().any(|o| o.path == f.path && o.sha256 == f.sha256),
            None => hash(&here).is_ok_and(|h| h == f.sha256),
        }
    };
    new.files.iter().filter(|f| !same(f)).cloned().collect()
}

fn beside(file: &Path, end: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(end);
    name.into()
}

struct Count<'a, R> {
    from: R,
    done: &'a mut u64,
    tell: &'a mut dyn FnMut(u64),
}

impl<R: Read> Read for Count<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.from.read(buf)?;
        *self.done += n as u64;
        (self.tell)(*self.done);
        Ok(n)
    }
}

pub fn download(root: &Path, files: &[File], mut progress: impl FnMut(f32)) -> Result<()> {
    std::fs::create_dir_all(root.join("app"))?;
    let all = files.iter().map(|f| f.packed).sum::<u64>().max(1);
    let mut done = 0;
    let mut tell = |n: u64| progress((n as f32 / all as f32).min(1.0));
    let agent = agent();
    for f in files {
        let mut answer = agent
            .get(format!("{}/{}", feed(), f.asset))
            .call()
            .with_context(|| format!("couldn't download {}", f.asset))?;
        let packed = answer.body_mut().with_config().limit(1 << 30).reader();
        let mut from =
            flate2::read::GzDecoder::new(Count { from: packed, done: &mut done, tell: &mut tell }).take(f.size + 1);
        let part = beside(&root.join(&f.path), ".new");
        let mut to = std::fs::File::create(&part)?;
        let (mut h, mut buf) = (Sha256::new(), vec![0; 1 << 18]);
        loop {
            let n = from.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
            to.write_all(&buf[..n])?;
        }
        if hex(h) != f.sha256 {
            drop(to);
            let _ = std::fs::remove_file(&part);
            bail!("{} arrived damaged", f.asset);
        }
    }
    Ok(())
}

pub fn replace(root: &Path, files: &[File], new: &Release) -> Result<()> {
    let list = root.join(INSTALLED);
    let _ = std::fs::remove_file(&list);
    let mut moved: Vec<PathBuf> = vec![];
    let mut swap = || -> Result<()> {
        for f in files {
            let here = root.join(&f.path);
            let old = beside(&here, ".old");
            let _ = std::fs::remove_file(&old);
            if here.exists() {
                std::fs::rename(&here, &old).with_context(|| format!("{} is in use", f.path))?;
            }
            moved.push(here.clone());
            std::fs::rename(beside(&here, ".new"), &here)?;
        }
        Ok(())
    };
    if let Err(e) = swap() {
        for here in moved.iter().rev() {
            let old = beside(here, ".old");
            if old.exists() {
                let _ = std::fs::remove_file(here);
                let _ = std::fs::rename(old, here);
            }
        }
        return Err(e);
    }
    std::fs::write(list, serde_json::to_vec_pretty(new)?)?;
    Ok(())
}

pub fn tidy(root: &Path) {
    for dir in [root.to_owned(), root.join("app")] {
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if f.path().extension().is_some_and(|e| e == "old" || e == "new") {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
}

pub fn remove(root: &Path) -> Result<()> {
    if let Some(r) = installed(root) {
        for f in r.files.iter().filter(|f| plain(&f.path)) {
            let here = root.join(&f.path);
            if here.exists() {
                std::fs::remove_file(&here).with_context(|| format!("{} is in use", f.path))?;
            }
        }
    }
    tidy(root);
    let _ = std::fs::remove_file(root.join(UPDATER));
    let _ = std::fs::remove_file(root.join(INSTALLED));
    let _ = std::fs::remove_dir(root.join("app"));
    let _ = std::fs::remove_dir(root);
    Ok(())
}

pub fn pack(from: &Path, to: &Path, version: &str) -> Result<Release> {
    let mut paths = vec![];
    for dir in ["", "app/"] {
        for f in std::fs::read_dir(from.join(dir))?.flatten().filter(|f| f.path().is_file()) {
            let path = format!("{dir}{}", f.file_name().to_string_lossy());
            ensure!(plain(&path), "{path} can't be in a release");
            paths.push(path);
        }
    }
    paths.sort();
    let one = |path: &String| -> Result<File> {
        let source = from.join(path);
        let asset = format!("{}.gz", path.trim_start_matches("app/"));
        let mut gz =
            flate2::write::GzEncoder::new(std::fs::File::create(to.join(&asset))?, flate2::Compression::best());
        let size = std::io::copy(&mut std::fs::File::open(&source)?, &mut gz)?;
        let packed = gz.finish()?.metadata()?.len();
        Ok(File { path: path.clone(), asset, size, packed, sha256: hash(&source)? })
    };
    let files = std::thread::scope(|s| {
        let all: Vec<_> = paths.iter().map(|p| s.spawn(|| one(p))).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect::<Result<Vec<_>>>()
    })?;
    let r = Release { version: version.into(), files };
    std::fs::write(to.join(LIST), serde_json::to_vec_pretty(&r)?)?;
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("valoclip-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("app")).unwrap();
        d
    }

    fn file(path: &str, text: &str) -> File {
        let sha256 = hex(Sha256::new_with_prefix(text));
        File { path: path.into(), asset: "x.gz".into(), size: text.len() as u64, packed: 1, sha256 }
    }

    #[test]
    fn a_list_cannot_write_elsewhere() {
        for bad in ["../a", "app/../a", "C:/a", "app/b/c", "\\a", "app\\a", "", "app/", "a:b", "..", "/a", "other/a"] {
            assert!(!plain(bad), "{bad}");
        }
        assert!(plain("Update.exe") && plain("app/libmpv-2.dll"));
    }

    #[test]
    fn replaces_all_or_nothing_and_repairs() {
        let d = folder("replace");
        std::fs::write(d.join("app/a"), "one").unwrap();
        std::fs::write(d.join("app/b"), "one").unwrap();
        let old = Release { version: "1".into(), files: vec![file("app/a", "one"), file("app/b", "one")] };
        assert_eq!(needed(&d, &old), vec![]);
        let new = Release {
            version: "2".into(),
            files: vec![file("app/a", "two"), file("app/b", "two"), file("app/c", "new")],
        };
        let need = needed(&d, &new);
        assert_eq!(need.len(), 3);

        std::fs::write(d.join("app/a.new"), "two").unwrap();
        assert!(replace(&d, &need, &new).is_err());
        assert_eq!(std::fs::read_to_string(d.join("app/a")).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(d.join("app/b")).unwrap(), "one");

        for (f, t) in [("a", "two"), ("b", "two"), ("c", "new")] {
            std::fs::write(d.join(format!("app/{f}.new")), t).unwrap();
        }
        replace(&d, &need, &new).unwrap();
        assert_eq!(needed(&d, &new), vec![]);
        assert_eq!(installed(&d), Some(new.clone()));

        std::fs::remove_file(d.join("app/b")).unwrap();
        assert_eq!(needed(&d, &new).len(), 1);

        std::fs::write(d.join("mine.txt"), "x").unwrap();
        remove(&d).unwrap();
        assert!(!d.join("app").exists() && d.join("mine.txt").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
