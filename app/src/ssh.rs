//! Opening an SSH session to a device in a console window of its own, with the client that
//! comes with Windows, and remembering which user name each device was opened with.

use crate::net::{self, Mac};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The longest user name passed on; Linux allows 32.
const USER_MAX: usize = 32;
/// Gives the client a console window of its own (CREATE_NEW_CONSOLE).
const NEW_CONSOLE: u32 = 0x0000_0010;

/// The user name last used for one device, as kept in the settings.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SshUser {
    /// The device's MAC address, as the list shows it.
    pub mac: String,
    pub user: String,
}

/// The user name last used for this device; empty when there is none.
pub fn user_for(list: &[SshUser], mac: &Mac) -> String {
    let mac = net::mac_str(mac);
    list.iter()
        .find(|u| u.mac == mac)
        .map(|u| u.user.clone())
        .unwrap_or_default()
}

/// Keeps `user` for this device; an empty name forgets it.
pub fn remember(list: &mut Vec<SshUser>, mac: &Mac, user: &str) {
    let mac = net::mac_str(mac);
    list.retain(|u| u.mac != mac);
    if !user.is_empty() {
        list.push(SshUser {
            mac,
            user: user.to_owned(),
        });
    }
}

/// Empty, or a name the client cannot mistake for an option or a host.
pub fn valid_user(user: &str) -> bool {
    user.is_empty()
        || (user.len() <= USER_MAX
            && !user.starts_with('-')
            && user
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
}

/// What the client is given: the port unless it is the usual one, then the address with
/// the user in front. Without a user the client uses the Windows one.
fn args(ip: u32, port: u16, user: &str) -> Vec<String> {
    let mut v = Vec::new();
    if port != net::SSH_PORTS[0] {
        v.extend(["-p".to_owned(), port.to_string()]);
    }
    let host = net::ip_str(ip);
    v.push(if user.is_empty() {
        host
    } else {
        format!("{user}@{host}")
    });
    v
}

/// Windows' own client, from the system folder and never from the current one.
fn client() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("WINDIR")?);
    let exe = dir.join("System32").join("OpenSSH").join("ssh.exe");
    exe.is_file().then_some(exe)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Failure {
    BadUser,
    /// The optional OpenSSH Client feature of Windows is not installed.
    NoClient,
    NoStart,
}

impl Failure {
    pub fn text(self) -> &'static str {
        match self {
            Failure::BadUser => "Use only letters, digits, dots, dashes and underscores",
            Failure::NoClient => {
                "The SSH client is not installed: add \"OpenSSH Client\" in Windows' optional features"
            }
            Failure::NoStart => "The SSH client could not be started",
        }
    }
}

/// Opens a console window with an SSH session to `ip`.
pub fn open(ip: u32, port: u16, user: &str) -> Result<(), Failure> {
    if !valid_user(user) {
        return Err(Failure::BadUser);
    }
    let exe = client().ok_or(Failure::NoClient)?;
    use std::os::windows::process::CommandExt;
    std::process::Command::new(exe)
        .args(args(ip, port, user))
        .creation_flags(NEW_CONSOLE)
        .spawn()
        .map(drop)
        .map_err(|_| Failure::NoStart)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IP: u32 = 0xc0a8_0114; // 192.168.1.20

    #[test]
    fn the_usual_port_is_left_out() {
        assert_eq!(args(IP, 22, "pi"), ["pi@192.168.1.20"]);
    }

    #[test]
    fn another_port_is_passed_on() {
        assert_eq!(args(IP, 2222, "pi"), ["-p", "2222", "pi@192.168.1.20"]);
    }

    #[test]
    fn without_a_user_only_the_address_is_given() {
        assert_eq!(args(IP, 22, ""), ["192.168.1.20"]);
    }

    #[test]
    fn user_names_that_could_be_options_or_hosts_are_refused() {
        for bad in [
            "-oProxyCommand=x",
            "a@b",
            "a b",
            "a;b",
            "a\"b",
            "ä",
            &"a".repeat(33),
        ] {
            assert!(!valid_user(bad), "{bad}");
        }
        for good in ["", "pi", "admin", "john.doe", "svc_backup-2"] {
            assert!(valid_user(good), "{good}");
        }
    }

    #[test]
    fn a_device_keeps_the_last_user_name() {
        let (a, b) = ([1, 2, 3, 4, 5, 6], [6, 5, 4, 3, 2, 1]);
        let mut list = Vec::new();
        remember(&mut list, &a, "pi");
        remember(&mut list, &b, "admin");
        remember(&mut list, &a, "root");
        assert_eq!(user_for(&list, &a), "root");
        assert_eq!(user_for(&list, &b), "admin");
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn an_empty_name_forgets_the_device() {
        let a = [1, 2, 3, 4, 5, 6];
        let mut list = Vec::new();
        remember(&mut list, &a, "pi");
        remember(&mut list, &a, "");
        assert!(list.is_empty());
        assert_eq!(user_for(&list, &a), "");
    }
}
