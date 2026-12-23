//! Muting one program's notifications, for a while or until it is turned on again.
//!
//! Windows draws the pop-ups, not this app, so the only way to stop one program's is Windows' own per-program switch
//! (`Notifications\Settings\<AppUserModelID>`, value `Enabled` = 0, in the user's registry). A program switched off this way posts
//! nothing at all: no pop-up, and nothing new in Windows' list. What the value was before is kept in a small file next to the settings
//! and put back when the mute ends. A timed mute ends only while the dock is running (or when it next starts).

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The file's name, in the app's settings folder.
pub const FILE: &str = "notification-mutes.json";

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings";
const VALUE: &str = "Enabled";
/// The longest the timer sleeps at once (a timer does not count the time the PC was asleep).
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// One program this app has switched off.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Muted {
    pub aumid: String,
    pub name: String,
    /// When the mute ends (seconds since 1970); `None`: not until the user turns it on.
    pub until: Option<i64>,
    /// What `Enabled` was before (`None`: there was no such value).
    pub previous: Option<u32>,
}

/// Windows' switch of one program. The tests use a made-up one: they never touch the registry.
pub trait Switch {
    fn read(&self, aumid: &str) -> Option<u32>;
    /// `None` removes the value. False: it could not be done.
    fn write(&self, aumid: &str, value: Option<u32>) -> bool;
}

/// Whether a program can be switched off: it has an id that names one registry key.
pub fn mutable(aumid: &str) -> bool {
    !aumid.trim().is_empty() && !aumid.contains('\\')
}

pub fn parse(text: &str) -> Vec<Muted> {
    serde_json::from_str::<Vec<Muted>>(text).map(|v| v.into_iter().filter(|m| mutable(&m.aumid)).collect()).unwrap_or_default()
}

pub fn load(file: &Path) -> Vec<Muted> {
    std::fs::read_to_string(file).map(|t| parse(&t)).unwrap_or_default()
}

/// Written whole, beside the file first, so that a crash leaves the old one.
pub fn save(file: &Path, list: &[Muted]) -> bool {
    let tmp = file.with_extension(format!("json.{}.tmp", std::process::id()));
    let write = || -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&tmp, serde_json::to_vec_pretty(list)?)?;
        std::fs::rename(&tmp, file)
    };
    let ok = write().is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
    ok
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Switches a program off. The list is saved BEFORE Windows' value changes, so there is never a switched-off program nobody
/// remembers. A program already in the list keeps what it was before the first mute.
pub fn mute(list: &mut Vec<Muted>, switch: &dyn Switch, persist: impl Fn(&[Muted]) -> bool, aumid: &str, name: &str, until: Option<i64>) -> bool {
    if !mutable(aumid) {
        return false;
    }
    let old = list.clone();
    let previous = match list.iter().find(|m| same(&m.aumid, aumid)) {
        Some(m) => m.previous,
        None => switch.read(aumid),
    };
    list.retain(|m| !same(&m.aumid, aumid));
    list.push(Muted { aumid: aumid.to_string(), name: name.to_string(), until, previous });
    if !persist(list) {
        *list = old;
        return false;
    }
    if !switch.write(aumid, Some(0)) {
        *list = old;
        persist(list);
        return false;
    }
    true
}

/// Puts Windows' value back. One that is no longer 0 was changed by the user since: it is left as it is.
fn restore(m: &Muted, switch: &dyn Switch) -> bool {
    if switch.read(&m.aumid) != Some(0) {
        return true;
    }
    // ("turn on" of a program that was already off before the mute turns it on)
    let value = m.previous.filter(|v| *v != 0);
    switch.write(&m.aumid, value)
}

/// The user's "unmute" / "turn on".
pub fn unmute(list: &mut Vec<Muted>, switch: &dyn Switch, persist: impl Fn(&[Muted]) -> bool, aumid: &str) -> bool {
    let Some(at) = list.iter().position(|m| same(&m.aumid, aumid)) else { return false };
    if !restore(&list[at], switch) {
        return false;
    }
    list.remove(at);
    persist(list)
}

/// Ends the mutes whose time has come and forgets those the user has turned on in Windows' Settings. True: the list changed.
pub fn expire(list: &mut Vec<Muted>, switch: &dyn Switch, now: i64) -> bool {
    let before = list.len();
    list.retain(|m| {
        if switch.read(&m.aumid) != Some(0) {
            return false;
        }
        match m.until {
            // (kept, and tried again, if Windows' value could not be written)
            Some(t) if t <= now => !switch.write(&m.aumid, m.previous),
            _ => true,
        }
    });
    list.len() != before
}

/// How long to sleep before looking again; `None` when nothing is timed.
pub fn next_wait(list: &[Muted], now: i64) -> Option<Duration> {
    let next = list.iter().filter_map(|m| m.until).min()?;
    let left = next.saturating_sub(now);
    // (one that is overdue could not be put back: not in a tight loop)
    Some(if left <= 0 { LONGEST_WAIT } else { Duration::from_secs(left as u64).min(LONGEST_WAIT) })
}

/// The user's registry.
pub struct Registry;

impl Switch for Registry {
    fn read(&self, aumid: &str) -> Option<u32> {
        windows_registry::CURRENT_USER.open(format!(r"{KEY}\{aumid}")).ok()?.get_u32(VALUE).ok()
    }

    fn write(&self, aumid: &str, value: Option<u32>) -> bool {
        if !mutable(aumid) {
            return false;
        }
        let path = format!(r"{KEY}\{aumid}");
        let done = match value {
            Some(v) => windows_registry::CURRENT_USER.create(&path).and_then(|k| k.set_u32(VALUE, v)),
            None => windows_registry::CURRENT_USER.options().write().open(&path).and_then(|k| k.remove_value(VALUE)),
        };
        // (removing what is not there is done)
        done.is_ok() || (value.is_none() && self.read(aumid).is_none())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::*;

    #[derive(Default)]
    struct Fake {
        values: RefCell<HashMap<String, u32>>,
        fail: std::cell::Cell<bool>,
    }

    impl Switch for Fake {
        fn read(&self, aumid: &str) -> Option<u32> {
            self.values.borrow().get(aumid).copied()
        }

        fn write(&self, aumid: &str, value: Option<u32>) -> bool {
            if self.fail.get() {
                return false;
            }
            match value {
                Some(v) => self.values.borrow_mut().insert(aumid.into(), v),
                None => self.values.borrow_mut().remove(aumid),
            };
            true
        }
    }

    fn saved(_: &[Muted]) -> bool {
        true
    }

    #[test]
    fn a_mute_switches_off_and_puts_back_what_was_there() {
        for before in [None, Some(1)] {
            let f = Fake::default();
            if let Some(v) = before {
                f.values.borrow_mut().insert("a".into(), v);
            }
            let mut list = Vec::new();
            assert!(mute(&mut list, &f, saved, "a", "A", Some(100)));
            assert_eq!(f.read("a"), Some(0));
            // muted again: what was there first is still the thing to put back
            assert!(mute(&mut list, &f, saved, "a", "A", Some(200)));
            assert_eq!((list.len(), list[0].previous), (1, before));
            assert!(!expire(&mut list, &f, 199));
            assert!(expire(&mut list, &f, 200));
            assert_eq!(f.read("a"), before);
            assert!(list.is_empty());
        }
    }

    #[test]
    fn turned_off_stays_until_turned_on() {
        let f = Fake::default();
        let mut list = Vec::new();
        assert!(mute(&mut list, &f, saved, "a", "A", None));
        assert!(!expire(&mut list, &f, i64::MAX));
        assert_eq!(next_wait(&list, 0), None);
        assert!(unmute(&mut list, &f, saved, "a"));
        assert_eq!(f.read("a"), None);
        assert!(list.is_empty());
    }

    #[test]
    fn a_value_the_user_changed_is_left_alone() {
        let f = Fake::default();
        let mut list = Vec::new();
        mute(&mut list, &f, saved, "a", "A", Some(100));
        f.values.borrow_mut().insert("a".into(), 1);
        assert!(expire(&mut list, &f, 0), "turned on in Windows: forgotten");
        assert_eq!(f.read("a"), Some(1));
    }

    #[test]
    fn nothing_changes_when_it_cannot_be_saved_or_written() {
        let f = Fake::default();
        let mut list = Vec::new();
        assert!(!mute(&mut list, &f, |_| false, "a", "A", None));
        assert_eq!((f.read("a"), list.len()), (None, 0));
        f.fail.set(true);
        assert!(!mute(&mut list, &f, saved, "a", "A", None));
        assert!(list.is_empty());
        f.fail.set(false);
        mute(&mut list, &f, saved, "a", "A", Some(1));
        f.fail.set(true);
        assert!(!expire(&mut list, &f, 2), "kept to try again");
        assert_eq!(next_wait(&list, 2), Some(LONGEST_WAIT));
    }

    #[test]
    fn ids_that_are_not_one_key_are_refused_and_the_file_reads_back() {
        assert!(mutable("Chrome") && !mutable(" ") && !mutable(r"a\b"));
        let list = vec![Muted { aumid: "a".into(), name: "A".into(), until: Some(5), previous: None }];
        assert_eq!(parse(&serde_json::to_string(&list).unwrap()), list);
        assert!(parse("not json").is_empty());
        assert_eq!(next_wait(&list, 2), Some(Duration::from_secs(3)));
    }
}
