# Match data: what was measured (2026-12-29)

- Login: lockfile -> `GET /entitlements/v1/token`. 404 while the Riot Client only idles in the tray; works with Valorant open.
- Shard and client version are in `ShooterGame.log` (`https://pd.<shard>.a.pvp.net`, `CI server version`).
- Riot's servers reject Python's default User-Agent (Cloudflare 1010). A plain neutral one works.
- Kills/deaths from `kills[]` equalled the scoreboard in 3 of 3 matches.
- History: 99 matches total; the newest 20 reached back to 2026-12-21. Older pages not tested.

## Timing
`gameStartMillis` + `gameTime` is NOT the wall-clock time of a kill. `gameStartMillis` is around agent select,
so it is early by a different amount each match (66 to 115 s in 10 matches).

Fix: in rounds ended by elimination, `OnRoundEnded` in the log follows the last kill by a constant.
offset = median over those rounds of (log round end - gameStartMillis - last kill gameTime).
Within a match this usually agrees to a few hundredths of a second; worst seen about 1.4 s in one round, so use the median.
Spike rounds count too, from the defuse, or from plant + 45 s.
A match's log window must stop at its own end, or the next match's round 0 gets mixed in (test script bug).

`OnRoundEnded` is written 7.0 s after the round's last kill (the round-won screen), so:

    kill time = gameStartMillis + gameTime + offset - 7.0 s
    video position = kill time - OBS "Recording Start" (OBS log, or the WebSocket event)

Checked on a real recording (2026-12-29, Breeze Swiftplay, recording started before the match):
10 of 10 of the player's kills and deaths matched the kill feed in the video to within about 0.1 s.
Two more live matches the same day (Lotus and Split Swiftplay): 8 of 8 checked kills and deaths were within 0.25 s.
Not checked yet: other modes, recordings of several hours, a paused recording of a real match.

The 7.0 s only holds for Swiftplay. In a Skirmish custom game (2026-12-30) it is about 5.2 s, which put every mark 1.8 s early.
So the round start is used first: the last `Gameplay started` line with a server time above 0 before each `OnRoundEnded`.
It is 0.24 s after the round start in the match data (gameTime - roundTime), in 4 Swiftplays and the Skirmish alike:

    offset = median over rounds of (log round start - gameStartMillis - (gameTime - roundTime) - 0.24 s)
    kill time = gameStartMillis + gameTime + offset

The round end with 7.0 s is only the fallback, for matches saved without round starts whose log is gone.

Match IDs come from the log too: the game fetches `match-details/v1/matches/<id>` itself after every match. The match history is only the fallback.

The log is replaced on every game start; earlier ones are kept as `ShooterGame-backup-*.log`.
Log times are UTC.

## Art and names (valorant-api.com)
Maps by `mapUrl` (last part matches the log: `Bonsai` = Split), agents (`killfeedPortrait`, ability icons), weapons (`killStreamIcon`).

# Playback: what was measured (2026-12-29)
libmpv software renderer -> GPUI image, 1080p60 H.264: 480 of 480 frames shown in 8 s, 0 dropped, about 2 ms per frame.
Exact seeks: 53 to 339 ms. `inactive_frame_interval: None` is required, or GPUI halves the rate when the window isn't focused.

# OBS and the game log (2026-12-29)
- OBS logs `output simple_file_output paused` / `unpaused` to the millisecond. The video skips the pause exactly: 8.9 s between start and stop with a 3 s pause gave a 5.9 s video, so pauses come from the log, no connection needed.
- obs-websocket answers `StartRecord` with success even when recording then fails (bad folder). Only `GetRecordStatus` shows the truth.
- OBS reads `server_enabled` once at start, so ValoClip changes it only while OBS is closed.
- Game states: `Broadcasting state changed to X` with MainMenu, Pregame, TransitionToInGame, InGame. The level name comes one line earlier. A dodge goes from Pregame back to MainMenu. The range is level `Range`.
- Rounds decided by the spike work for timing too: defuse time, or plant + 45 s for a blast.

Try the cards without playing: `VALOCLIP_TEST_LOG` and `VALOCLIP_TEST_OBS` (see `main.rs`), or `cargo run -p valoclip-core --example live_test`.
