//! Opening an SSH session to a device in a terminal of its own, with the client that comes
//! with Windows.

use crate::net;
use std::path::PathBuf;

/// Gives the terminal a window of its own (CREATE_NEW_CONSOLE).
const NEW_CONSOLE: u32 = 0x0000_0010;

/// What the client is given: the port unless it is the usual one, then the address.
fn args(ip: u32, port: u16) -> Vec<String> {
    let mut v = Vec::new();
    if port != net::SSH_PORTS[0] {
        v.extend(["-p".to_owned(), port.to_string()]);
    }
    v.push(net::ip_str(ip));
    v
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Failure {
    /// The optional OpenSSH Client feature of Windows is not installed.
    NoClient,
    NoStart,
}

impl Failure {
    pub fn text(self) -> &'static str {
        match self {
            Failure::NoClient => {
                "The SSH client is not installed: add \"OpenSSH Client\" in Windows' optional features"
            }
            Failure::NoStart => "The terminal could not be started",
        }
    }
}

/// Opens a terminal with an SSH session to `ip`. The terminal stays open when the session
/// ends, so a refusal can be read and the command typed again with a user name.
pub fn open(ip: u32, port: u16) -> Result<(), Failure> {
    // Both from the system folder, never from the current one.
    let system = std::env::var_os("WINDIR")
        .map(|w| PathBuf::from(w).join("System32"))
        .ok_or(Failure::NoStart)?;
    let client = system.join("OpenSSH").join("ssh.exe");
    if !client.is_file() {
        return Err(Failure::NoClient);
    }
    use std::os::windows::process::CommandExt;
    std::process::Command::new(system.join("cmd.exe"))
        .arg("/k")
        .arg(client)
        .args(args(ip, port))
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
        assert_eq!(args(IP, 22), ["192.168.1.20"]);
    }

    #[test]
    fn another_port_is_passed_on() {
        assert_eq!(args(IP, 2222), ["-p", "2222", "192.168.1.20"]);
    }
}
