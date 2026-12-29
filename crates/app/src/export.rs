use anyhow::{Context, Result, bail};
use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const NO_WINDOW: u32 = 0x0800_0000;

pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    (1..)
        .map(|n| dir.join(if n == 1 { format!("{name}.mp4") } else { format!("{name} ({n}).mp4") }))
        .find(|p| !p.exists())
        .unwrap()
}

pub fn clip(ffmpeg: &Path, video: &Path, from: f64, to: f64, out: &Path, progress: impl Fn(f32)) -> Result<()> {
    let dir = out.parent().context("no folder")?;
    std::fs::create_dir_all(dir).with_context(|| format!("{} isn't there", dir.display()))?;
    let part = out.with_extension("part");
    let mut error = String::new();
    for codec in [&["h264_nvenc", "-preset", "p5", "-cq", "20"][..], &["libx264", "-preset", "veryfast", "-crf", "19"]]
    {
        let mut run = Command::new(ffmpeg)
            .creation_flags(NO_WINDOW)
            .args(["-v", "error", "-nostats", "-progress", "pipe:1", "-y", "-ss", &format!("{from:.3}"), "-i"])
            .arg(video)
            .args(["-t", &format!("{:.3}", to - from), "-map", "0:v:0", "-map", "0:a?", "-c:v"])
            .args(codec)
            .args(["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", "-f", "mp4"])
            .arg(&part)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("ffmpeg is missing")?;
        let mut stderr = run.stderr.take().unwrap();
        let errors = std::thread::spawn(move || {
            let mut s = vec![];
            let _ = stderr.read_to_end(&mut s);
            String::from_utf8_lossy(&s).into_owned()
        });
        for line in BufReader::new(run.stdout.take().unwrap()).lines().map_while(Result::ok) {
            if let Some(us) = line.strip_prefix("out_time_us=").and_then(|t| t.parse::<f64>().ok()) {
                progress((us / 1e6 / (to - from)).clamp(0.0, 1.0) as f32);
            }
        }
        if run.wait()?.success() {
            std::fs::rename(&part, out)?;
            return Ok(());
        }
        error = errors.join().unwrap_or_default().lines().last().unwrap_or_default().to_owned();
    }
    let _ = std::fs::remove_file(&part);
    bail!("{error}")
}
