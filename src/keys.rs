//! What a person can do on the canvas by key, and the keys that do it.
//!
//! The canvas reads one key for each thing, the one in [`ACTIONS`]. Which keys
//! a person presses for it is a binding, and a host may say otherwise: it
//! knows which keys reach it, where the canvas cannot. A desktop keeps Tab for
//! its own buttons and holds Enter back after a letter, and says so as data,
//! `select-next=` and `save-name=ctrl+s,enter`, where a flag for each would
//! make the canvas's options a list of what some host got wrong.
//!
//! A bound key is turned into its action's own key before the canvas sees it,
//! so nothing past [`Bindings::bound`] knows a key was ever anything else.

use crate::input::{Event, Mods};

/// Something a key does, the key the canvas reads for it, and whether it is
/// done to a line of text being typed, where a letter is a letter.
pub struct Action {
    pub name: &'static str,
    pub key: &'static str,
    pub typing: bool,
}

const fn on_graph(name: &'static str, key: &'static str) -> Action {
    Action {
        name,
        key,
        typing: false,
    }
}

const fn on_text(name: &'static str, key: &'static str) -> Action {
    Action {
        name,
        key,
        typing: true,
    }
}

/// Every action, by the name a binding gives it.
pub const ACTIONS: &[Action] = &[
    on_graph("add", "a"),
    on_graph("connect", "e"),
    on_graph("reverse", "r"),
    on_graph("group", "g"),
    on_graph("rename", "enter"),
    on_text("save-name", "enter"),
    on_text("cancel", "ctrl+r"),
    on_graph("detail", "d"),
    on_graph("remove", "delete"),
    on_graph("undo", "u"),
    on_graph("redo", "U"),
    on_graph("send", "s"),
    on_graph("close", "q"),
    on_graph("keys", "?"),
    on_graph("select-next", "tab"),
];

/// The key the canvas reads for the action `name`, so the canvas names a key
/// nowhere but here. An action there is none of stops the build.
pub const fn read_for(name: &str) -> &'static str {
    let mut at = 0;
    while at < ACTIONS.len() {
        if is_same(ACTIONS[at].name.as_bytes(), name.as_bytes()) {
            return ACTIONS[at].key;
        }
        at += 1;
    }
    panic!("no such action")
}

const fn is_same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    while at < a.len() {
        if a[at] != b[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// What a row of the listing shows as its key.
enum Shown {
    /// Not a key that is bound: a gesture, or keys the flow itself reads.
    Fixed(&'static str),
    /// The keys of these actions.
    Of(&'static [&'static str]),
    /// The keys of this action, and only when they are not its own: by
    /// default the key that saves a name is the one that opened it, which the
    /// row before already says.
    Rebound(&'static str),
}

/// The listing, with what a person edits by first, since a pane too short for
/// all of it cuts from the end. Sending and closing are the host's to do, and
/// listed because a person does not care whose they are.
const ROWS: &[(Shown, &str)] = &[
    (Shown::Of(&["add"]), "add a node, from the selected one"),
    (Shown::Fixed("click"), "select a node or an edge"),
    (
        Shown::Fixed("drag"),
        "move a node, into a group or out of one",
    ),
    (Shown::Fixed("handle"), "drag from one to connect"),
    (Shown::Of(&["connect"]), "connect from the selected node"),
    (Shown::Of(&["reverse"]), "reverse the selected edge"),
    (Shown::Of(&["group"]), "group the selected nodes"),
    (Shown::Of(&["rename"]), "rename a node, label an edge"),
    (Shown::Rebound("save-name"), "while typing: save"),
    (Shown::Of(&["cancel"]), "while typing: cancel"),
    (Shown::Of(&["detail"]), "read or edit a node's detail"),
    (Shown::Of(&["remove"]), "remove, or ungroup a group"),
    (Shown::Of(&["undo", "redo"]), "undo / redo"),
    (Shown::Of(&["send"]), "send to the prompt"),
    (Shown::Of(&["close"]), "close"),
    (Shown::Fixed("+ - f"), "zoom in, out, fit"),
    (Shown::Fixed("0"), "reset the zoom"),
    (Shown::Fixed("arrows"), "select the nearest"),
    (Shown::Of(&["select-next"]), "select the next"),
    (Shown::Fixed("h j k l"), "pan"),
    (Shown::Fixed("c"), "center on the selection"),
    (Shown::Fixed("m"), "select several nodes, or stop"),
];

/// The keys bound to each action, in [`ACTIONS`]' order.
#[derive(Debug, Clone, PartialEq)]
pub struct Bindings(Vec<Vec<String>>);

impl Default for Bindings {
    fn default() -> Self {
        Self(
            ACTIONS
                .iter()
                .map(|action| vec![action.key.to_string()])
                .collect(),
        )
    }
}

impl Bindings {
    /// The defaults with each of `said` applied, an `action=key,key`: the keys
    /// that do the action from then on, none after the `=` for no key at all.
    ///
    /// Refused, by name, for an action there is none of and for a key given
    /// to two things a person could mean by it at once.
    pub fn with(said: &[String]) -> Result<Self, String> {
        let mut bindings = Self::default();
        for binding in said {
            let (name, keys) = binding
                .split_once('=')
                .ok_or_else(|| format!("`{binding}` is not `action=key`"))?;
            let at = ACTIONS
                .iter()
                .position(|action| action.name == name)
                .ok_or_else(|| {
                    let names: Vec<&str> = ACTIONS.iter().map(|action| action.name).collect();
                    format!("no action `{name}`: there are {}", names.join(", "))
                })?;
            bindings.0[at] = keys
                .split(',')
                .filter(|key| !key.is_empty())
                .map(str::to_string)
                .collect();
        }
        for (i, action) in ACTIONS.iter().enumerate() {
            for (other, keys) in ACTIONS.iter().zip(&bindings.0).skip(i + 1) {
                let shared = bindings.0[i].iter().find(|key| keys.contains(key));
                if let (Some(key), true) = (shared, action.typing == other.typing) {
                    return Err(format!(
                        "`{key}` is bound to both `{}` and `{}`",
                        action.name, other.name
                    ));
                }
            }
        }
        Ok(bindings)
    }

    /// The keys that do an action, the first being the one to tell a person of.
    pub fn of(&self, name: &str) -> &[String] {
        ACTIONS
            .iter()
            .position(|action| action.name == name)
            .map_or(&[], |at| &self.0[at])
    }

    /// An event as the canvas is to read it: a key bound to an action becomes
    /// that action's own key, and an action's own key that is no longer bound
    /// to it is nothing. Every other event is itself.
    ///
    /// `typing` says a line of text is open, where only what is done to text
    /// is bound and every other key is a letter of it.
    pub fn bound(&self, event: Event, typing: bool) -> Option<Event> {
        let Some(chord) = spelled(&event) else {
            return Some(event);
        };
        let here = || {
            ACTIONS
                .iter()
                .zip(&self.0)
                .filter(move |(action, _)| action.typing == typing)
        };
        if let Some((action, _)) = here().find(|(_, keys)| keys.contains(&chord)) {
            return Some(key_of(action.key));
        }
        if here().any(|(action, _)| action.key == chord) {
            return None;
        }
        Some(event)
    }

    /// The rows the canvas lists: a key or keys, and what they do. An action
    /// with no key bound is not listed.
    pub fn listed(&self) -> Vec<(String, String)> {
        let keys_of = |names: &[&str]| -> Vec<String> {
            names
                .iter()
                .flat_map(|name| self.of(name))
                .map(|key| label(key).to_string())
                .collect()
        };
        ROWS.iter()
            .filter_map(|(shown, does)| {
                let keys = match shown {
                    Shown::Fixed(key) => vec![key.to_string()],
                    Shown::Of(names) => keys_of(names),
                    Shown::Rebound(name) => {
                        let own = ACTIONS.iter().find(|action| action.name == *name)?.key;
                        let keys = keys_of(&[name]);
                        if keys == [label(own)] {
                            return None;
                        }
                        keys
                    }
                };
                (!keys.is_empty()).then(|| (keys.join(" / "), does.to_string()))
            })
            .collect()
    }
}

/// A key as the listing names it.
fn label(key: &str) -> &str {
    match key {
        "delete" => "del",
        other => other,
    }
}

/// A key event as a binding spells it: `a`, `enter`, `ctrl+s`.
fn spelled(event: &Event) -> Option<String> {
    let Event::Key { key, mods } = event else {
        return None;
    };
    let held = match (mods.ctrl, mods.alt) {
        (true, true) => "ctrl+alt+",
        (true, false) => "ctrl+",
        (false, true) => "alt+",
        (false, false) => "",
    };
    Some(format!("{held}{key}"))
}

/// The event a spelled key is.
fn key_of(spelled: &str) -> Event {
    let (key, ctrl) = match spelled.strip_prefix("ctrl+") {
        Some(key) => (key, true),
        None => (spelled, false),
    };
    Event::Key {
        key: key.to_string(),
        mods: Mods {
            ctrl,
            ..Mods::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(spelled: &str) -> Event {
        key_of(spelled)
    }

    fn said(bindings: &[&str]) -> Bindings {
        let said: Vec<String> = bindings.iter().map(|b| b.to_string()).collect();
        Bindings::with(&said).unwrap()
    }

    #[test]
    fn with_nothing_said_every_key_is_itself() {
        let keys = Bindings::default();
        for spelled in ["a", "enter", "ctrl+r", "tab", "x", "ctrl+s"] {
            for typing in [false, true] {
                assert_eq!(keys.bound(key(spelled), typing), Some(key(spelled)));
            }
        }
    }

    #[test]
    fn a_bound_key_is_read_as_the_key_of_its_action() {
        let keys = said(&["save-name=ctrl+s,enter", "add=n"]);
        assert_eq!(keys.bound(key("ctrl+s"), true), Some(key("enter")));
        assert_eq!(keys.bound(key("enter"), true), Some(key("enter")));
        assert_eq!(keys.bound(key("n"), false), Some(key("a")));
        // Bound to what is done to text, it is nothing new on the graph, and
        // a key bound on the graph is a letter in a name.
        assert_eq!(keys.bound(key("ctrl+s"), false), Some(key("ctrl+s")));
        assert_eq!(keys.bound(key("n"), true), Some(key("n")));
    }

    #[test]
    fn a_key_its_action_was_taken_from_does_nothing() {
        let keys = said(&["add=n", "select-next="]);
        assert_eq!(keys.bound(key("a"), false), None);
        assert_eq!(keys.bound(key("tab"), false), None);
        assert_eq!(keys.bound(key("a"), true), Some(key("a")), "still a letter");
    }

    #[test]
    fn the_listing_follows_the_bindings() {
        let row = |keys: &Bindings, does: &str| {
            keys.listed()
                .into_iter()
                .find(|(_, d)| d == does)
                .map(|(key, _)| key)
        };
        let own = Bindings::default();
        assert_eq!(
            own.listed().len(),
            ROWS.len() - 1,
            "saving has no row of its own"
        );
        assert_eq!(row(&own, "undo / redo").as_deref(), Some("u / U"));
        assert_eq!(
            row(&own, "remove, or ungroup a group").as_deref(),
            Some("del")
        );
        assert_eq!(row(&own, "while typing: save"), None);

        let desktop = said(&["save-name=ctrl+s,enter", "select-next="]);
        assert_eq!(
            row(&desktop, "while typing: save").as_deref(),
            Some("ctrl+s / enter")
        );
        assert_eq!(row(&desktop, "select the next"), None);
        let listed = desktop.listed();
        let save = listed.iter().position(|(_, d)| d == "while typing: save");
        let cancel = listed.iter().position(|(_, d)| d == "while typing: cancel");
        assert_eq!(save.map(|at| at + 1), cancel, "beside the key that cancels");
    }

    #[test]
    fn a_binding_that_cannot_be_meant_is_refused_by_name() {
        let refused = |binding: &str| Bindings::with(&[binding.to_string()]).unwrap_err();
        assert!(refused("fly=x").contains("no action `fly`"));
        assert!(refused("add").contains("not `action=key`"));
        assert!(refused("add=e").contains("bound to both `add` and `connect`"));
        // One key may save a name and, with none open, rename: only one of
        // the two can be meant at a time.
        assert!(Bindings::with(&["rename=x".to_string(), "save-name=x".to_string()]).is_ok());
    }

    #[test]
    fn a_pointer_is_never_a_key() {
        let press = Event::Pointer {
            action: crate::input::PointerAction::Down,
            button: crate::input::Button::Left,
            x: 1,
            y: 1,
            mods: Mods::default(),
        };
        assert_eq!(Bindings::default().bound(press.clone(), false), Some(press));
    }
}
