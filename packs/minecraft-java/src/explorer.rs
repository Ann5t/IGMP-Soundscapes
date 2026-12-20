//! A single survival listener. The next decision is made when an activity
//! ends. Inventory changes only when the action completes, including on resume.
pub(crate) mod sounds;
use crate::world::EDGES;
use Task::*;
use fastrand::Rng;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Task {
    Look,
    Walk,
    Return,
    Gather,
    Bench,
    Axe,
    Pick,
    Upgrade,
    Mine,
    Coal,
    Forage,
    Eat,
    Build,
    Improve,
    Light,
    Enter,
    Leave,
    Rest,
    Explore,
}

#[derive(Clone, Copy)]
pub(crate) struct Conditions {
    pub tick: u64,
    pub rain: bool,
    pub storm: bool,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Explorer {
    seed: u64,
    origin: u64,
    start: u8,
    pub scene: u8,
    from: u8,
    home: u8,
    goal: Option<u8>,
    task: Task,
    span: u32,
    pub left: u32,
    // Quantities sufficient for deciding which action is possible.
    logs: u8,
    cobble: u8,
    coal: bool,
    apples: u8,
    hunger: u8,
    saturation: u8,
    exhaustion: u16, // 200 units per point
    bench: bool,
    axe: u8,
    pick: u8,
    stone: bool,
    house: bool,
    inside: bool,
    camp: bool,
    worked: bool,
    sprint: bool,
    remaining: u8,
}

// A small directed graph of neighbouring sites, shared with quiet roaming.
// Mark a node on enqueue, so no site appears in the queue twice.
fn step(from: u8, to: u8) -> u8 {
    let mut queue = [(0, 0); 12];
    let mut visited = 1u16 << from;
    queue[0] = (from, from);
    let mut end = 1;
    for i in 0..queue.len() {
        if i == end {
            break;
        }
        let (here, first) = queue[i];
        if here == to {
            return first;
        }
        for &next in EDGES[usize::from(here)] {
            if visited & (1 << next) == 0 {
                queue[end] = (next, if i == 0 { next } else { first });
                visited |= 1 << next;
                end += 1;
            }
        }
    }
    from
}

fn forest(scene: u8) -> bool {
    matches!(scene, 2 | 5 | 6 | 7 | 10)
}
fn surface(scene: u8) -> bool {
    matches!(scene, 0 | 2 | 4..=7 | 10)
}
fn valid_site(s: u8) -> bool {
    s != 1 && (s as usize) < EDGES.len()
}

impl Explorer {
    pub fn new(scene: u8, origin: u64) -> Self {
        let mut rng = Rng::with_seed(origin ^ 0x2c51_6f9d);
        let delay = rng.u32(110..=260) * 50;
        Self {
            seed: rng.get_seed(),
            origin,
            start: scene,
            scene,
            from: scene,
            home: if surface(scene) { scene } else { 2 },
            goal: None,
            task: Look,
            span: delay,
            left: delay,
            logs: 0,
            cobble: 0,
            coal: false,
            apples: 2,
            hunger: 20,
            saturation: 5,
            exhaustion: 0,
            bench: false,
            axe: 0,
            pick: 0,
            stone: false,
            house: false,
            inside: false,
            camp: false,
            worked: false,
            sprint: false,
            remaining: 0,
        }
    }
    pub fn valid(&self) -> bool {
        valid_site(self.scene)
            && valid_site(self.from)
            && valid_site(self.start)
            && self.goal.is_none_or(valid_site)
            && surface(self.home)
            && (1..=self.span).contains(&self.left)
            && (500..=120_000).contains(&self.span)
            && self.hunger <= 20
            && self.saturation <= 20
            && self.exhaustion <= 800
            && self.pick <= 131
            && self.axe <= 59
            && self.logs <= 64
            && self.cobble <= 64
            && self.apples <= 16
            && (!self.inside || self.house && self.scene == self.home)
            && (!matches!(self.task, Walk | Return)
                || EDGES[self.from as usize].contains(&self.scene))
            && match self.task {
                Bench | Pick => self.logs >= 1,
                Axe => self.logs >= 2 && self.bench,
                Upgrade => self.cobble >= 3 && self.logs >= 1,
                Mine | Coal => self.pick > 0 && self.scene == 3,
                Build => self.logs >= 6 && self.scene == self.home,
                Improve => self.inside && (self.cobble >= 4 || self.logs >= 1),
                Light => self.logs >= 4 && self.coal && self.scene == self.home,
                Eat => self.apples > 0,
                Enter | Leave => self.scene == self.home && self.house,
                _ => true,
            }
    }
    pub fn site(&self) -> u64 {
        if self.scene == self.start {
            self.origin
        } else {
            self.origin ^ u64::from(self.scene + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        }
    }
    pub fn rejoin(&mut self, scene: u8) {
        self.scene = scene;
        self.from = scene;
        self.inside = false;
        self.task = Look;
        self.span = 5000;
        self.left = self.span;
    }
    pub fn at_camp(&self) -> bool {
        self.scene == self.home && self.camp
    }
    pub fn sheltered(&self) -> bool {
        self.inside
    }
    pub fn label(&self) -> (&'static str, &'static str) {
        match self.task {
            Look => ("Looking around", "观察四周"),
            Walk => ("On the move", "赶路"),
            Return => ("Heading home", "回营地"),
            Gather => ("Gathering wood", "采木"),
            Bench => ("Placing a crafting table", "放置工作台"),
            Axe => ("Crafting an axe", "制作木斧"),
            Pick | Upgrade => ("Crafting a pickaxe", "制作镐"),
            Mine => ("Mining stone", "采石"),
            Coal => ("Mining coal", "采煤"),
            Forage => ("Foraging", "寻找食物"),
            Eat => ("Eating", "进食"),
            Build => ("Building shelter", "搭建小屋"),
            Improve => ("Improving the shelter", "修整小屋"),
            Light => ("Setting up a campfire", "生起篝火"),
            Enter => ("Going inside", "进屋"),
            Leave => ("Heading out", "出门"),
            Rest => ("Resting", "休整"),
            Explore => ("Exploring", "探索"),
        }
    }
    // A distinct activity token avoids replaying the same footsteps
    // when a track, rain cue or another local source wakes the soundscape.
    pub fn token(&self) -> u64 {
        self.seed
    }

    fn exert(&mut self, amount: u16) {
        self.exhaustion += amount;
        while self.exhaustion > 800 {
            self.exhaustion -= 800;
            if self.saturation > 0 {
                self.saturation -= 1;
            } else {
                self.hunger = self.hunger.saturating_sub(1);
            }
        }
    }
    fn complete(&mut self) {
        match self.task {
            Walk | Return => {
                // Walking is free. Sprint costs 0.1/block. Count the occasional
                // one-block climb, not every step, as a jump.
                if self.sprint {
                    self.exert(24 * 20);
                }
                if matches!(self.scene, 3 | 4 | 10 | 11) {
                    self.exert(10);
                }
            }
            Gather => {
                self.exert(1);
                self.axe = self.axe.saturating_sub(1);
                self.logs = (self.logs + 1).min(64);
            }
            Bench => {
                self.logs -= 1;
                self.bench = true;
            }
            Axe => {
                self.logs -= 2;
                self.axe = 59;
            }
            Pick | Upgrade => {
                self.logs -= 1;
                self.stone = self.task == Upgrade;
                if self.stone {
                    self.cobble -= 3;
                }
                self.pick = if self.stone { 131 } else { 59 };
            }
            Mine | Coal => {
                self.exert(1);
                self.pick -= 1;
                if self.task == Mine {
                    self.cobble = (self.cobble + 1).min(64);
                } else {
                    self.coal = true;
                }
                self.remaining = self.remaining.saturating_sub(1);
            }
            Forage => {
                self.exert(3);
                self.apples = (self.apples + 1).min(16);
            }
            Eat => {
                self.apples -= 1;
                self.hunger = (self.hunger + 4).min(20);
                self.saturation = (self.saturation + 2).min(self.hunger);
            }
            Build => {
                self.logs -= 6;
                self.house = true;
            }
            Improve => {
                if self.cobble >= 4 {
                    self.cobble -= 4;
                } else {
                    self.logs -= 1;
                }
                self.worked = true;
            }
            Light => {
                self.logs -= 4;
                self.coal = false;
                self.camp = true;
            }
            Enter => {
                self.inside = true;
                self.worked = false;
            }
            Leave => self.inside = false,
            Explore => self.goal = None,
            Rest | Look => {}
        }
    }
    fn travel(&mut self, goal: u8, back: bool, rng: &mut Rng) -> Task {
        self.from = self.scene;
        self.scene = step(self.scene, goal);
        self.sprint = self.hunger > 6 && (back || rng.u8(0..3) == 0);
        if back { Return } else { Walk }
    }
    fn decide(&mut self, weather: Conditions, rng: &mut Rng) -> Task {
        let home = self.scene == self.home;
        let dark = (12500..23000).contains(&weather.tick);
        let seek_cover = dark || weather.storm || weather.rain && self.hunger < 17;
        if self.hunger <= 16 && self.apples > 0 {
            return Eat;
        }
        if self.house && seek_cover && (!self.inside || !home) {
            return if home {
                Enter
            } else {
                self.travel(self.home, true, rng)
            };
        }
        if self.inside && !seek_cover {
            return Leave;
        }
        if self.inside
            && self.camp
            && !self.worked
            && self.task == Rest
            && (self.cobble >= 4 || self.logs > 0)
            && rng.bool()
        {
            return Improve;
        }
        // A time-limited trip always has an attainable prerequisite. A
        // thunderstorm can divert the traveller; the destination is preserved.
        if self.hunger <= 16 && self.apples == 0 && !self.inside {
            return if self.scene == 2 {
                Forage
            } else {
                self.travel(2, false, rng)
            };
        }
        let wood = if !self.bench {
            3
        } else if self.axe == 0 && !self.house {
            2
        } else if !self.house {
            6
        } else if self.pick == 0 || !self.stone && self.cobble >= 3 {
            1
        } else if !self.camp {
            4
        } else {
            0
        };
        if self.logs < wood {
            if self.inside {
                return Rest;
            }
            return if forest(self.scene) {
                Gather
            } else {
                self.travel(2, false, rng)
            };
        }
        let craft = if !self.bench {
            Some(Bench)
        } else if self.axe == 0 && !self.house {
            Some(Axe)
        } else if !self.house {
            Some(Build)
        } else if (!self.stone || self.pick == 0) && self.cobble >= 3 {
            Some(Upgrade)
        } else if self.pick == 0 {
            Some(Pick)
        } else if self.coal && !self.camp {
            Some(Light)
        } else {
            None
        };
        if let Some(task) = craft {
            if !home {
                return self.travel(self.home, true, rng);
            }
            if task == Light && self.inside {
                return Rest;
            }
            return task;
        }
        if self.inside {
            return Rest;
        }
        // Depleted building supplies motivate another trip. Don't throw
        // away an existing plan when a storm interrupts it.
        if self.camp && self.worked && self.cobble < 4 && self.logs == 0 && self.remaining == 0 {
            self.remaining = rng.u8(4..=7);
        }
        if !self.camp || self.remaining > 0 {
            if self.scene != 3 {
                return self.travel(3, false, rng);
            }
            if !self.stone && self.cobble < 3 {
                return Mine;
            }
            if !self.coal && !self.camp {
                return Coal;
            }
            return Mine;
        }
        let goal = *self.goal.get_or_insert_with(|| {
            let i = rng.u8(0..11);
            if i == 0 { 0 } else { i + 1 }
        });
        if self.scene != goal {
            return self.travel(goal, false, rng);
        }
        if self.scene == 3 {
            self.remaining = rng.u8(3..=8);
            self.goal = None;
            return Mine;
        }
        if forest(self.scene) && self.logs < 4 && rng.bool() {
            return Gather;
        }
        Explore
    }
    pub fn next(&mut self, weather: Conditions) {
        let last = self.task;
        self.complete();
        let mut rng = Rng::with_seed(self.seed);
        // Tool use and trips have natural pauses. Avoid an uninterrupted
        // metronome while still letting one chore lead to the next.
        self.task = if last == Light
            || matches!(
                last,
                Gather
                    | Mine
                    | Coal
                    | Build
                    | Bench
                    | Axe
                    | Pick
                    | Upgrade
                    | Eat
                    | Walk
                    | Return
                    | Forage
            ) && rng.u8(0..4) != 0
        {
            Look
        } else {
            self.decide(weather, &mut rng)
        };
        let ticks = match self.task {
            Walk | Return => 160, // same 24-block, eight-second crossing as the ambient mixer
            Gather if self.axe > 0 => 38, // 30 ticks by wooden axe plus pickup
            Gather => 68,         // 60 ticks by hand plus pickup
            Mine => {
                if self.stone {
                    20
                } else {
                    31
                }
            } // 12 or 23 ticks plus pickup
            Coal => {
                if self.stone {
                    31
                } else {
                    53
                }
            }
            Forage => 64,
            Eat => 36,
            Build => 164,
            Improve => 104,
            Bench | Light => 32,
            Enter | Leave => 44,
            Axe | Pick | Upgrade => rng.u32(70..=125),
            Rest => {
                let pause = rng.u32(800..=2200);
                if (12500..23000).contains(&weather.tick) {
                    pause.min((23000 - weather.tick) as u32).max(10)
                } else {
                    pause
                }
            }
            Explore => rng.u32(800..=1900),
            Look if self.camp => rng.u32(130..=420),
            Look => rng.u32(55..=210),
        };
        self.span = ticks * 50;
        self.left = self.span;
        // Always use a new identity, even when the next task is deterministic.
        self.seed = rng.u64(..);
    }
}

#[cfg(test)]
mod tests;
