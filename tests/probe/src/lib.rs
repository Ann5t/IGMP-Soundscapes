//! A fixture never included in the default catalog. Rebuild with a different
//! feature to change its algorithm without rebuilding or restarting IGMP.
use igmp_protocol::*;

#[derive(Default)]
pub struct Probe {
    turn: u64,
}
impl Soundscape for Probe {
    fn handle(&mut self, input: Input) -> Plan {
        if matches!(input.event, Event::Checkpoint) {
            return Plan::default();
        }
        self.turn += 1;
        #[cfg(feature = "alternate")]
        let index = (self.turn + 1) % 2;
        #[cfg(not(feature = "alternate"))]
        let index = self.turn % 2;
        let name = format!("tone-{index}");
        Plan {
            display: Some(Display {
                title: Text::new(&name, &name),
                detail: Text::default(),
                background: String::new(),
            }),
            batches: vec![Batch {
                at_frame: input.frame,
                actions: vec![Action::Play {
                    lane: "music".into(),
                    choices: vec![Choice::new(name, 0.25)],
                    bus: Bus::Music,
                    mode: Mode::Track,
                    offset_frames: 0,
                    fade_frames: 0,
                    speed: 1.0,
                    balance: [1.0; 2],
                    motion: vec![],
                    bed: None,
                }],
            }],
            ..Plan::default()
        }
    }
}
igmp_protocol::export_soundscape!(Probe);
