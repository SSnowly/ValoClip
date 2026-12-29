use std::io::Write;
use std::time::{Duration, Instant};
use valoclip_core::live::{self, Command, Event, Setup};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let auto = a[2] == "auto";
    let log = std::env::temp_dir().join(format!("valoclip-live-{}.log", a[2]));
    let _ = std::fs::remove_file(&log);
    let say = |state: &str, map: &str| {
        let t = jiff::Timestamp::now().strftime("%Y.%m.%d-%H.%M.%S:%3f").to_string();
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&log).unwrap();
        writeln!(f, "[{t}][1]LogMapLoadModel: Update: [Map Name: {map} | Changed: FALSE]\n[{t}][1]X: Broadcasting state changed to {state}").unwrap();
        println!("-- game: {state} {map}");
    };
    say("MainMenu", "MainMenuV2");
    let began = Instant::now();
    let setup = Setup { auto, log: log.clone(), obs_settings: a[1].clone().into(), pretend_running: true };
    let tx = live::watch(setup, move |e| {
        let t = began.elapsed().as_secs_f32();
        match e {
            Event::Card(c) => println!(
                "{t:5.1} card {}",
                c.map_or("none".into(), |c| format!("{c:?}").chars().take(150).collect::<String>())
            ),
            e => println!("{t:5.1} {e:?}"),
        }
    });
    let wait = |s: f32| std::thread::sleep(Duration::from_secs_f32(s));
    wait(6.0);
    say("Pregame", "CharacterSelectPersistentLevel");
    wait(1.0);
    say("TransitionToMainMenu", "MainMenuV2");
    wait(1.0);
    say("InGame", "Range");
    wait(2.0);
    say("TransitionToMainMenu", "MainMenuV2");
    say("TransitionToInGame", "MainMenuV2");
    wait(1.0);
    say("InGame", "Bonsai");
    if !auto {
        wait(3.0);
        println!("-- pressed the button");
        tx.send(Command::Fix).unwrap();
    }
    wait(6.0);
    say("TransitionToMainMenu", "MainMenuV2");
    wait(10.0);
}
