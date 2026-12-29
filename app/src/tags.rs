//! The user's own tags: their names, colours and the devices that carry them.
//!
//! They are kept with the settings, by MAC address, so a device keeps its tags when its
//! address changes or when it is forgotten and found again.

use crate::net::{self, Mac};
use serde::{Deserialize, Serialize};

/// Characters of a name; longer ones would not fit a column.
pub const NAME_LONGEST: usize = 24;
/// More tags than this were not made by hand, and would not fit a menu.
pub const MOST_TAGS: usize = 64;
/// For a colour that can't be read.
const USUAL_COLOR: &str = "#5B8CFF";

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tag {
    pub name: String,
    /// Such as "#5B8CFF".
    pub color: String,
    /// MAC addresses of the devices that carry it.
    pub devices: Vec<String>,
}

/// A name as it is kept: no line breaks or commas, which would blur where one tag ends.
pub fn clean_name(text: &str) -> Option<String> {
    let plain: String = text
        .chars()
        .filter(|c| !c.is_control() && *c != ',')
        .collect();
    let short: String = plain.trim().chars().take(NAME_LONGEST).collect();
    let name = short.trim_end();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Where the tag of this name is, whatever the case of its letters.
pub fn position(list: &[Tag], name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    list.iter().position(|t| t.name.to_lowercase() == name)
}

/// The tag of this name, made now when there is none yet.
pub fn add(list: &mut Vec<Tag>, name: &str, color: &str) -> Option<usize> {
    let name = clean_name(name)?;
    if let Some(at) = position(list, &name) {
        return Some(at);
    }
    if list.len() >= MOST_TAGS {
        return None;
    }
    list.push(Tag {
        name,
        color: color.to_owned(),
        devices: Vec::new(),
    });
    Some(list.len() - 1)
}

/// False when the name is empty or belongs to another tag.
pub fn rename(list: &mut [Tag], at: usize, name: &str) -> bool {
    let Some(name) = clean_name(name) else {
        return false;
    };
    if position(list, &name).is_some_and(|other| other != at) {
        return false;
    }
    let Some(tag) = list.get_mut(at) else {
        return false;
    };
    tag.name = name;
    true
}

pub fn carries(tag: &Tag, mac: &Mac) -> bool {
    tag.devices.contains(&net::mac_str(mac))
}

/// Gives the tag to all of these devices.
pub fn give(tag: &mut Tag, macs: &[Mac]) {
    for mac in macs.iter().map(net::mac_str) {
        if !tag.devices.contains(&mac) {
            tag.devices.push(mac);
        }
    }
}

/// Takes the tag away when every one of these devices carries it, else gives it to all.
pub fn toggle(tag: &mut Tag, macs: &[Mac]) {
    if macs.iter().all(|m| carries(tag, m)) {
        let gone: Vec<String> = macs.iter().map(net::mac_str).collect();
        tag.devices.retain(|d| !gone.contains(d));
    } else {
        give(tag, macs);
    }
}

/// The names of the tags a device carries, in the order of the list of tags.
pub fn names_of(list: &[Tag], mac: &Mac) -> Vec<String> {
    let mac = net::mac_str(mac);
    list.iter()
        .filter(|t| t.devices.contains(&mac))
        .map(|t| t.name.clone())
        .collect()
}

/// Makes sense of tags edited into the file by hand.
pub fn tidy(list: &mut Vec<Tag>) {
    let mut kept: Vec<Tag> = Vec::new();
    for mut tag in list.drain(..) {
        let Some(name) = clean_name(&tag.name) else {
            continue;
        };
        if kept.len() >= MOST_TAGS || position(&kept, &name).is_some() {
            continue;
        }
        tag.name = name;
        let digits = tag.color.strip_prefix('#').unwrap_or_default();
        if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            tag.color = USUAL_COLOR.to_owned();
        }
        let mut macs: Vec<String> = Vec::new();
        for mac in tag
            .devices
            .iter()
            .filter_map(|d| net::parse_mac(&d.replace(':', "-")))
        {
            let mac = net::mac_str(&mac);
            if !macs.contains(&mac) {
                macs.push(mac);
            }
        }
        tag.devices = macs;
        kept.push(tag);
    }
    *list = kept;
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Mac = [1; 6];
    const TWO: Mac = [2; 6];

    #[test]
    fn a_name_is_made_only_once_whatever_its_case() {
        let mut list = Vec::new();
        assert_eq!(add(&mut list, " Server ", "#112233"), Some(0));
        assert_eq!(add(&mut list, "server", "#445566"), Some(0));
        assert_eq!(add(&mut list, " , ", "#445566"), None);
        assert_eq!((list.len(), list[0].name.as_str()), (1, "Server"));
    }

    #[test]
    fn a_tag_is_taken_away_only_when_every_device_has_it() {
        let mut tag = Tag::default();
        toggle(&mut tag, &[ONE]);
        toggle(&mut tag, &[ONE, TWO]);
        assert!(carries(&tag, &ONE) && carries(&tag, &TWO));
        assert_eq!(tag.devices.len(), 2);
        toggle(&mut tag, &[ONE, TWO]);
        assert!(tag.devices.is_empty());
    }

    #[test]
    fn a_rename_keeps_the_devices_and_refuses_a_taken_name() {
        let mut list = Vec::new();
        add(&mut list, "iot", "#112233");
        add(&mut list, "lab", "#112233");
        give(&mut list[0], &[ONE]);
        assert!(!rename(&mut list, 0, "LAB"));
        assert!(rename(&mut list, 0, "IoT"));
        assert_eq!(names_of(&list, &ONE), ["IoT"]);
    }

    #[test]
    fn hand_edited_tags_are_put_right() {
        let tag = |name: &str, color: &str, devices: &[&str]| Tag {
            name: name.into(),
            color: color.into(),
            devices: devices.iter().map(|d| (*d).to_owned()).collect(),
        };
        let mut list = vec![
            tag(
                "nas",
                "red",
                &["01:01:01:01:01:01", "01-01-01-01-01-01", "x"],
            ),
            tag("", "#000000", &[]),
            tag("NAS", "#000000", &[]),
        ];
        tidy(&mut list);
        assert_eq!(list, [tag("nas", USUAL_COLOR, &["01-01-01-01-01-01"])]);
    }
}
