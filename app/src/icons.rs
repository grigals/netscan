//! The icons a user can give a device in place of the one that was guessed.
//!
//! They are kept with the settings by MAC address, like tags.

use crate::net::{self, Mac};
use std::collections::BTreeMap;

/// One icon to pick. The key is what the settings file says, so it never changes.
pub struct Choice {
    pub key: &'static str,
    pub title: &'static str,
    /// From the icon font that comes with Windows, both the old and the new one.
    pub glyph: char,
}

const fn choice(key: &'static str, title: &'static str, glyph: char) -> Choice {
    Choice { key, title, glyph }
}

/// Network gear first, then computers, things around the house and the rest.
pub const CHOICES: [Choice; 37] = [
    choice("router", "Router", '\u{E968}'),
    choice("switch", "Switch", '\u{E8CE}'),
    choice("access-point", "Access point", '\u{E704}'),
    choice("modem", "Modem", '\u{E967}'),
    choice("firewall", "Firewall", '\u{EA18}'),
    choice("server", "Server", '\u{E965}'),
    choice("nas", "NAS / storage", '\u{EDA2}'),
    choice("database", "Database", '\u{EE94}'),
    choice("cloud", "Cloud", '\u{E753}'),
    choice("virtual-machine", "Virtual machine", '\u{F158}'),
    choice("desktop", "Desktop computer", '\u{E977}'),
    choice("laptop", "Laptop", '\u{E7F8}'),
    choice("tablet", "Tablet", '\u{E70A}'),
    choice("phone", "Mobile phone", '\u{E8EA}'),
    choice("desk-phone", "Desk phone", '\u{E717}'),
    choice("printer", "Printer", '\u{E749}'),
    choice("scanner", "Scanner", '\u{E8FE}'),
    choice("projector", "Projector", '\u{E95D}'),
    choice("tv", "TV / monitor", '\u{E7F4}'),
    choice("media-player", "Media player", '\u{E953}'),
    choice("speaker", "Speaker", '\u{E7F5}'),
    choice("headphones", "Headphones", '\u{E7F6}'),
    choice("game-console", "Game console", '\u{E7FC}'),
    choice("camera", "Camera", '\u{E722}'),
    choice("video-camera", "Video camera", '\u{E714}'),
    choice("webcam", "Webcam", '\u{E960}'),
    choice("smart-home", "Smart home hub", '\u{E80F}'),
    choice("light", "Light", '\u{EA80}'),
    choice("thermostat", "Thermostat", '\u{E9CA}'),
    choice("plug", "Smart plug", '\u{E95F}'),
    choice("meter", "Power / meter", '\u{E945}'),
    choice("lock", "Lock", '\u{E72E}'),
    choice("sensor", "Sensor / board", '\u{E950}'),
    choice("iot", "IoT device", '\u{F22C}'),
    choice("headset-vr", "VR headset", '\u{F119}'),
    choice("car", "Car", '\u{E804}'),
    choice("device", "Other device", '\u{E839}'),
];

pub fn find(key: &str) -> Option<&'static Choice> {
    CHOICES.iter().find(|c| c.key == key)
}

/// The icon the user gave this device.
pub fn chosen(icons: &BTreeMap<String, String>, mac: &Mac) -> Option<&'static Choice> {
    icons.get(&net::mac_str(mac)).and_then(|key| find(key))
}

/// Gives all of these devices the icon; `None` goes back to the guessed one.
pub fn set(icons: &mut BTreeMap<String, String>, macs: &[Mac], key: Option<&str>) {
    for mac in macs.iter().map(net::mac_str) {
        match key.and_then(find) {
            Some(c) => icons.insert(mac, c.key.to_owned()),
            None => icons.remove(&mac),
        };
    }
}

/// Makes sense of icons edited into the file by hand.
pub fn tidy(icons: &mut BTreeMap<String, String>) {
    *icons = std::mem::take(icons)
        .into_iter()
        .filter(|(_, key)| find(key).is_some())
        .filter_map(|(mac, key)| {
            let mac = net::parse_mac(&mac.replace(':', "-"))?;
            Some((net::mac_str(&mac), key))
        })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_its_own_key_and_glyph() {
        for (i, a) in CHOICES.iter().enumerate() {
            let same = |b: &Choice| a.key == b.key || a.glyph == b.glyph;
            assert!(!CHOICES[i + 1..].iter().any(same), "{}", a.key);
        }
    }

    #[test]
    fn automatic_takes_the_chosen_icon_away() {
        let mut icons = BTreeMap::new();
        set(&mut icons, &[[1; 6], [2; 6]], Some("nas"));
        set(&mut icons, &[[1; 6]], None);
        assert!(chosen(&icons, &[1; 6]).is_none());
        assert_eq!(chosen(&icons, &[2; 6]).map(|c| c.key), Some("nas"));
    }

    #[test]
    fn hand_edited_icons_are_put_right() {
        let entry = |m: &str, k: &str| (m.to_owned(), k.to_owned());
        let mut icons = BTreeMap::from([
            entry("0a:01:01:01:01:01", "tv"),
            entry("02-02-02-02-02-02", "toaster"),
            entry("nonsense", "tv"),
        ]);
        tidy(&mut icons);
        assert_eq!(
            icons,
            BTreeMap::from([entry(&net::mac_str(&[10, 1, 1, 1, 1, 1]), "tv")])
        );
    }
}
