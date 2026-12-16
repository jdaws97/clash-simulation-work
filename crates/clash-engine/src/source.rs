//! Provenance text shared by actors, pending hits and ordered damage counters.

use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

#[derive(Clone)]
pub enum Source {
    Literal(&'static str),
    Shared(Arc<str>),
}

impl Source {
    #[inline]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Literal(text) => text,
            Self::Shared(text) => text,
        }
    }
}

impl From<&str> for Source {
    fn from(text: &str) -> Self {
        match text {
            "spell" => Self::Literal("spell"),
            "trap" => Self::Literal("trap"),
            "poison" => Self::Literal("poison"),
            "eagle" => Self::Literal("eagle"),
            "mortar" => Self::Literal("mortar"),
            "bt" => Self::Literal("bt"),
            "wizard_tower" => Self::Literal("wizard_tower"),
            "wt" => Self::Literal("wt"),
            "th" => Self::Literal("th"),
            "spell_tower" => Self::Literal("spell_tower"),
            "st" => Self::Literal("st"),
            "scatter" => Self::Literal("scatter"),
            "mono" => Self::Literal("mono"),
            "inferno" => Self::Literal("inferno"),
            "xbow" => Self::Literal("xbow"),
            "ad" => Self::Literal("ad"),
            "at" => Self::Literal("at"),
            "cannon" => Self::Literal("cannon"),
            "ric" => Self::Literal("ric"),
            "mat" => Self::Literal("mat"),
            "mgt" => Self::Literal("mgt"),
            "firespitter" => Self::Literal("firespitter"),
            "sweeper" => Self::Literal("sweeper"),
            "tesla" => Self::Literal("tesla"),
            "bh" => Self::Literal("bh"),
            "revenge" => Self::Literal("revenge"),
            "crafting" => Self::Literal("crafting"),
            "cake" => Self::Literal("cake"),
            "Dragon" => Self::Literal("Dragon"),
            "Dragon Rider" => Self::Literal("Dragon Rider"),
            "Balloon" => Self::Literal("Balloon"),
            "Thrower" => Self::Literal("Thrower"),
            "Root Rider" => Self::Literal("Root Rider"),
            "Archer Queen" => Self::Literal("Archer Queen"),
            "Grand Warden" => Self::Literal("Grand Warden"),
            "Royal Champion" => Self::Literal("Royal Champion"),
            "Minion Prince" => Self::Literal("Minion Prince"),
            "Barbarian King" => Self::Literal("Barbarian King"),
            "Dragon Duke" => Self::Literal("Dragon Duke"),
            _ => Self::Shared(Arc::from(text)),
        }
    }
}

impl From<&String> for Source {
    fn from(text: &String) -> Self {
        Self::from(text.as_str())
    }
}

impl From<String> for Source {
    fn from(text: String) -> Self {
        Self::Shared(Arc::from(text))
    }
}

impl Deref for Source {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool {
        if let (Self::Shared(a), Self::Shared(b)) = (self, other) {
            if Arc::ptr_eq(a, b) {
                return true;
            }
        }
        self.as_str() == other.as_str()
    }
}

impl Eq for Source {}

impl PartialEq<&str> for Source {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl fmt::Display for Source {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(self.as_str())
    }
}

// Debug shows the text only: Literal and Shared are storage choices, and
// setup-check compares states through their Debug output.
impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}
