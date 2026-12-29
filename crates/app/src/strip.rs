use gpui::RenderImage;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

const QUIET: u32 = 0x0800_0000 | 0x0000_4000;
pub const SMALL: (u32, u32) = (192, 108);

pub const TILE: f64 = 30.0;
pub const RATE: usize = 50;

fn read(ffmpeg: &Path, before: &[&str], video: &Path, after: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new(ffmpeg)
        .creation_flags(QUIET)
        .args(["-v", "error", "-threads", "2"])
        .args(before)
        .arg("-i")
        .arg(video)
        .args(after)
        .arg("-")
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

pub fn picture(ffmpeg: &Path, video: &Path, at: f64, exact: bool, (w, h): (u32, u32)) -> Option<Arc<RenderImage>> {
    let at = format!("{at:.3}");
    let seek: &[&str] = if exact { &["-ss", &at] } else { &["-noaccurate_seek", "-ss", &at] };
    let scale = format!("scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}");
    let raw =
        read(ffmpeg, seek, video, &["-an", "-frames:v", "1", "-vf", &scale, "-pix_fmt", "bgra", "-f", "rawvideo"])?;
    let img = image::RgbaImage::from_raw(w, h, raw)?;
    Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(img)])))
}

pub fn sound(ffmpeg: &Path, video: &Path, from: f64) -> Vec<f32> {
    let seek = ["-ss", &format!("{from:.3}"), "-t", &TILE.to_string()];
    let args = ["-vn", "-map", "0:a:0", "-ac", "1", "-ar", "8000", "-f", "s16le"];
    let raw = read(ffmpeg, &seek, video, &args).unwrap_or_default();
    let levels: Vec<f32> = raw
        .chunks(8000 / RATE * 2)
        .map(|c| {
            c.as_chunks::<2>().0.iter().map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs()).max().unwrap_or(0)
                as f32
                / 32768.0
        })
        .collect();
    if levels.iter().all(|l| *l < 0.002) { vec![] } else { levels }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str, tone: bool) -> std::path::PathBuf {
        let out = std::env::temp_dir().join(name);
        let volume = if tone { "volume=0:enable='lt(t,2)'" } else { "volume=0" };
        let ok = Command::new(crate::bundled("ffmpeg.exe", "ffmpeg/ffmpeg.exe"))
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=red:s=640x360:r=30:d=4",
                "-f",
                "lavfi",
                "-i",
                "sine=d=4",
            ])
            .args(["-af", volume, "-shortest"])
            .arg(&out)
            .status()
            .unwrap();
        assert!(ok.success());
        out
    }

    #[test]
    fn finds_where_the_sound_is() {
        let ff = crate::bundled("ffmpeg.exe", "ffmpeg/ffmpeg.exe");
        let levels = sound(&ff, &sample("valoclip-tone.mp4", true), 0.0);
        assert!((190..=205).contains(&levels.len()), "{}", levels.len());
        assert!(levels[..90].iter().all(|l| *l < 0.01));
        assert!(levels[110..180].iter().all(|l| *l > 0.05));
        assert!(sound(&ff, &sample("valoclip-silent.mp4", false), 0.0).is_empty());
    }

    #[test]
    fn reads_a_frame() {
        let ff = crate::bundled("ffmpeg.exe", "ffmpeg/ffmpeg.exe");
        let file = sample("valoclip-frame.mp4", true);
        assert!(picture(&ff, &file, 1.0, true, SMALL).is_some());
        assert!(picture(&ff, &file, 3.0, false, SMALL).is_some());
        assert!(picture(&ff, &file, 99.0, true, SMALL).is_none());
    }
}
