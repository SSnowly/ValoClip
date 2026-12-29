<div align="center">

<img src="docs/images/hero.webp" width="1000" alt="ValoClip: your kills are already on the timeline. A 4K selected in a recorded match.">

# ValoClip

Records your Valorant matches with OBS and marks every kill, death and ace in the video.<br>
Click one, save it, paste it into Discord.

**[Download for Windows](https://github.com/SSnowly/ValoClip/releases/latest/download/ValoClip-Setup.exe)**

</div>

## What it does

- Starts and stops OBS for every match
- Marks your kills, deaths, 2Ks, 3Ks, 4Ks and aces in the recording
- Shows who you killed and who killed you
- Cuts clips of any length
- Keeps every match with its recording and clips

<div align="center">
<img src="docs/images/matches.webp" width="1000" alt="The first page, with the latest match on top and older ones below">
</div>

## While you play

<div align="center">
<img src="docs/images/cards.webp" width="1000" alt="Three cards over the game: ready to record, recording Split, and the result with 3 kills, 6 deaths and 6 assists">
</div>

The cards are hidden from recordings and streams. They need windowed or borderless fullscreen.

## Getting started

You need Windows 10 or 11 and [OBS Studio](https://obsproject.com) 28 or newer, set up to capture your game.

1. Run [ValoClip-Setup.exe](https://github.com/SSnowly/ValoClip/releases/latest/download/ValoClip-Setup.exe). If Windows warns about an unknown publisher, choose **More info**, then **Run anyway**.
2. Open the settings in ValoClip and press **Open OBS** or **Connect**.
3. Play.

Clips are saved to `Documents\ValoClip`. You can change that in the settings.

## Shortcuts

| Key | Does |
| --- | --- |
| <kbd>Space</kbd> | Play or pause |
| <kbd>←</kbd> <kbd>→</kbd> | 5 seconds back or forward |
| <kbd>,</kbd> <kbd>.</kbd> | One frame back or forward |
| <kbd>↑</kbd> <kbd>↓</kbd> | Previous or next moment |
| <kbd>I</kbd> <kbd>O</kbd> | Start or end the clip here |
| <kbd>E</kbd> | Save the clip |
| <kbd>L</kbd> | Repeat the clip |
| <kbd>M</kbd> | Mute |
| <kbd>F</kbd> | Fullscreen |
| <kbd>Esc</kbd> | Back to all matches |

## Questions

**Does it touch the game?**
No. It reads Valorant's log file and gets your match results through the Riot Client on your PC. It doesn't read the game's memory or inject anything. This isn't an official Riot API, so use it at your own judgement.

**Where does my data go?**
Recordings and clips stay on your PC. There is no account and no tracking. ValoClip only talks to Riot, [valorant-api.com](https://valorant-api.com) and GitHub.

**Something wrong?**
So far it has only been tried with Swiftplay. [Report it here](https://github.com/SSnowly/ValoClip/issues).

## Building it

You need [Rust](https://rustup.rs), the Visual Studio C++ build tools and [Git for Windows](https://git-scm.com). In Git Bash:

```sh
sh tools/fetch.sh
cargo run --release -p valoclip
```

| Folder | What's in it |
| --- | --- |
| `crates/core` | Matches, recordings, OBS, updates |
| `crates/app` | The program, made with [GPUI](https://www.gpui.rs) |
| `crates/setup` | The installer and updater |

To release, change `version` in `Cargo.toml`, commit, and push a tag with the same number:

```sh
git tag v2.0.1
git push origin main v2.0.1
```

## License

[GPL-3.0](LICENSE). ValoClip comes with [FFmpeg](https://ffmpeg.org) and [mpv](https://mpv.io), which belong to their authors.

ValoClip isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games and all associated properties are trademarks or registered trademarks of Riot Games, Inc.
