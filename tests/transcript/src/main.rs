//! Store native decisions. Replaying these events on another CPU must be equivalent.
use igmp_protocol::*;
use std::{
    fs,
    io::{self, Write},
    path::Path,
    time::Instant,
};

fn record<G: Soundscape>(root: &Path, name: &str, seed: u64, until: u64) -> io::Result<()> {
    let mut g = G::default();
    let mut file = io::BufWriter::new(fs::File::create(root.join(format!("{name}.jsonl")))?);
    let mut now = 0;
    let mut finish = None;
    let mut event = Event::Open {
        seed,
        settings: Settings::new(),
        state: None,
    };
    let mut times = Vec::new();
    let mut actions = 0;
    while now <= until {
        let input = Input {
            now_ms: now,
            frame: now * 24,
            rate: 24000,
            event,
        };
        let to_guest = input.clone();
        let start = Instant::now();
        let plan = g.handle(to_guest);
        times.push(start.elapsed().as_nanos());
        serde_json::to_writer(&mut file, &(&input, &plan))?;
        file.write_all(b"\n")?;
        for a in plan.batches.iter().flat_map(|b| &b.actions) {
            actions += 1;
            if let Action::Play {
                mode: Mode::Track,
                lane,
                ..
            } = a
            {
                finish = Some((now + 158000, lane.clone()));
            }
        }
        let due = plan.wake_ms.map_or(u64::MAX, |d| now + d);
        if finish.as_ref().is_some_and(|(t, _)| *t <= due) {
            let (t, lane) = finish.take().unwrap();
            now = t;
            event = Event::Ended { lane };
        } else {
            now = due;
            event = Event::Wake;
        }
        assert!(times.len() < 100000, "unexpected event storm");
    }
    file.flush()?;
    let first = times[0];
    times.sort_unstable();
    println!(
        "native name={name} events={} actions={actions} open_us={} p50_ns={} p99_ns={} total_us={}",
        times.len(),
        first / 1000,
        times[times.len() / 2],
        times[times.len() * 99 / 100],
        times.iter().sum::<u128>() / 1000
    );
    Ok(())
}
fn main() -> io::Result<()> {
    let path = std::path::PathBuf::from(std::env::args_os().nth(1).expect("trace folder"));
    fs::create_dir_all(&path)?;
    record::<igmp_world::Landscape>(&path, "world", 383, 8 * 3600000)?;
    record::<igmp_stage::Stage>(&path, "stage", 298, 8 * 3600000)?;
    record::<igmp_probe::Probe>(&path, "probe", 298, 3600000)
}
