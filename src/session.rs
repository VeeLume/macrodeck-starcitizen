//! What the player earned and spent since the game was started.
//!
//! The telemetry only tells the balance; gains and spending are the steps it
//! takes, counted apart so a purchase does not hide a payout. A session begins
//! when the game's stream comes up, and goes on when it comes back within
//! [`CRASH_GAP`]: a crash or a restart does not reset it. It is kept in a file,
//! so restarting Macro Deck does not either.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

/// Back within this long, the session goes on.
const CRASH_GAP: u64 = 15 * 60_000;
/// A longer pause between two frames is not counted as play.
const LONGEST_STEP: u64 = 5_000;
/// How often it is written while nothing but the time changes.
const SAVE_EVERY: u64 = 60_000;
/// Less play than this gives no useful rate.
const RATE_AFTER: u64 = 10 * 60_000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Money {
    /// The last balance the game sent.
    pub balance: Option<i64>,
    pub earned: i64,
    pub spent: i64,
    pub last_payout: Option<i64>,
    /// Time in the game world, in ms.
    pub played: u64,
    /// The last frame, in Unix ms.
    pub last_seen: u64,
}

impl Money {
    /// Earned per hour, to the hundred; `None` in the first minutes.
    pub fn per_hour(&self) -> Option<i64> {
        if self.balance.is_none() || self.played < RATE_AFTER {
            return None;
        }
        let rate = self.earned as f64 * 3_600_000.0 / self.played as f64;
        Some((rate / 100.0).round() as i64 * 100)
    }

    /// The time played, `1:05` for an hour and five minutes.
    pub fn time(&self) -> String {
        let minutes = self.played / 60_000;
        format!("{}:{:02}", minutes / 60, minutes % 60)
    }
}

#[derive(Debug, Default)]
struct State {
    money: Money,
    /// The stream is up.
    running: bool,
    /// The next balance is where counting starts.
    rebase: bool,
    /// When a frame last showed the player in the world.
    in_world: Option<u64>,
    saved: u64,
}

impl State {
    /// A frame arrived; `balance` when it shows the player. True when it is
    /// time to save.
    fn frame(&mut self, now: u64, balance: Option<i64>) -> bool {
        if !self.running {
            self.running = true;
            self.in_world = None;
            // What changed meanwhile is not counted: it may be another
            // server's balance (PTU).
            self.rebase = true;
            if now.saturating_sub(self.money.last_seen) > CRASH_GAP {
                self.money = Money {
                    balance: self.money.balance,
                    ..Money::default()
                };
                info!("new session");
            } else {
                info!("session goes on");
            }
        }
        self.money.last_seen = now;
        let last = std::mem::replace(&mut self.in_world, balance.map(|_| now));
        if let (Some(_), Some(last)) = (balance, last) {
            let step = now.saturating_sub(last);
            if step <= LONGEST_STEP {
                self.money.played += step;
            }
        }
        // The game sends 0 for moments while it loads.
        let changed = match balance.filter(|b| *b > 0) {
            Some(balance) => self.count(balance),
            None => false,
        };
        let save = changed || now.saturating_sub(self.saved) >= SAVE_EVERY;
        if save {
            self.saved = now;
        }
        save
    }

    fn count(&mut self, balance: i64) -> bool {
        let before = self.money.balance.replace(balance);
        let rebase = std::mem::take(&mut self.rebase);
        let step = match before {
            Some(before) if !rebase => balance - before,
            _ => return before != Some(balance),
        };
        if step > 0 {
            self.money.earned += step;
            self.money.last_payout = Some(step);
        } else {
            self.money.spent -= step;
        }
        step != 0
    }
}

/// The running session, and the file it is kept in.
pub struct Session {
    state: Mutex<State>,
    file: Option<PathBuf>,
}

impl Session {
    /// The session last written to `file`.
    pub fn load(file: Option<PathBuf>) -> Self {
        let money = file.as_deref().and_then(read).unwrap_or_default();
        Self {
            state: Mutex::new(State {
                money,
                ..State::default()
            }),
            file,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn money(&self) -> Money {
        self.state().money.clone()
    }

    /// A frame arrived at `now` (Unix ms), with the balance when it shows the
    /// player.
    pub fn frame(&self, now: u64, balance: Option<i64>) {
        let mut state = self.state();
        if state.frame(now, balance) {
            let money = state.money.clone();
            drop(state);
            self.save(&money);
        }
    }

    /// The stream is gone.
    pub fn ended(&self) {
        let mut state = self.state();
        if std::mem::take(&mut state.running) {
            let money = state.money.clone();
            drop(state);
            self.save(&money);
        }
    }

    fn save(&self, money: &Money) {
        let Some(file) = &self.file else { return };
        if let Err(e) = write(file, money) {
            warn!("session not saved: {e}");
        }
    }
}

fn read(file: &Path) -> Option<Money> {
    let text = std::fs::read_to_string(file).ok()?;
    serde_json::from_str(&text)
        .inspect_err(|e| debug!("session file ignored: {e}"))
        .ok()
}

/// Written beside and renamed, so a crash leaves the old one.
fn write(file: &Path, money: &Money) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let new = file.with_extension("json.new");
    std::fs::write(&new, serde_json::to_vec(money)?)?;
    std::fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: u64 = 60_000;

    fn session() -> Session {
        Session::load(None)
    }

    #[test]
    fn gains_and_spending_are_counted_apart() {
        let s = session();
        let t = 100 * MINUTE;
        s.frame(t, None);
        s.frame(t + 1, Some(1_000));
        assert_eq!((s.money().earned, s.money().spent), (0, 0));
        s.frame(t + 2, Some(1_500));
        s.frame(t + 3, Some(1_200));
        // A zero while loading is not a loss.
        s.frame(t + 4, Some(0));
        s.frame(t + 5, Some(1_200));
        s.frame(t + 6, None);
        s.frame(t + 7, Some(1_250));
        let m = s.money();
        assert_eq!((m.earned, m.spent), (550, 300));
        assert_eq!((m.last_payout, m.balance), (Some(50), Some(1_250)));
    }

    #[test]
    fn a_crash_does_not_reset_it_a_new_start_does() {
        let s = session();
        let t = 100 * MINUTE;
        s.frame(t, Some(1_000));
        s.frame(t + 1, Some(1_500));
        s.ended();
        // Back soon, with another balance: goes on, the gap is not counted.
        s.frame(t + 10 * MINUTE, Some(9_000));
        s.frame(t + 10 * MINUTE + 1, Some(9_100));
        assert_eq!(s.money().earned, 600);
        s.ended();
        assert_eq!(s.money().balance, Some(9_100), "kept while closed");
        s.frame(t + 30 * MINUTE, None);
        let m = s.money();
        assert_eq!((m.earned, m.spent, m.last_payout), (0, 0, None));
        assert_eq!(m.balance, Some(9_100), "until the game sends one");
    }

    #[test]
    fn the_rate_needs_some_play() {
        let s = session();
        let t = 100 * MINUTE;
        for i in 0..=(30 * 60) {
            s.frame(t + i * 1_000, Some(if i < 5 { 1_000 } else { 51_000 }));
            if i == 60 {
                assert_eq!(s.money().per_hour(), None);
            }
        }
        assert_eq!(s.money().per_hour(), Some(100_000));
        assert_eq!(s.money().time(), "0:30");
        // A pause is no play.
        s.frame(t + 90 * MINUTE, Some(51_000));
        assert_eq!(s.money().time(), "0:30");
    }

    #[test]
    fn it_survives_a_restart_of_the_plugin() {
        let dir = std::env::temp_dir().join(format!("sc-session-{}", std::process::id()));
        let file = dir.join("session.json");
        let t = 100 * MINUTE;
        let s = Session::load(Some(file.clone()));
        s.frame(t, Some(1_000));
        s.frame(t + 1, Some(3_000));
        let again = Session::load(Some(file.clone()));
        again.frame(t + MINUTE, Some(3_000));
        assert_eq!(again.money().earned, 2_000);
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(Session::load(Some(file)).money(), Money::default());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
