//! Talking to a running Hyprland instance over its IPC socket.

use std::env;
use std::fmt;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use crate::monitor::{self, Monitor};

#[derive(Debug)]
pub enum Error {
    /// `HYPRLAND_INSTANCE_SIGNATURE` or `XDG_RUNTIME_DIR` is not set.
    NotRunning(&'static str),
    Io(PathBuf, io::Error),
    Parse(serde_json::Error),
    /// Hyprland answered a command with something other than `ok`.
    Rejected {
        command: String,
        reply: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotRunning(var) => {
                write!(
                    f,
                    "{var} is not set; is this running inside a Hyprland session?"
                )
            }
            Error::Io(path, e) => write!(f, "Hyprland socket {}: {e}", path.display()),
            Error::Parse(e) => write!(f, "unexpected monitor data from Hyprland: {e}"),
            Error::Rejected { command, reply } => {
                write!(f, "Hyprland rejected `{command}`: {}", reply.trim())
            }
        }
    }
}

impl std::error::Error for Error {}

/// Path of the command socket (`.socket.sock`) for the current instance.
fn command_socket() -> Result<PathBuf, Error> {
    let runtime = env::var_os("XDG_RUNTIME_DIR").ok_or(Error::NotRunning("XDG_RUNTIME_DIR"))?;
    let signature = env::var_os("HYPRLAND_INSTANCE_SIGNATURE")
        .ok_or(Error::NotRunning("HYPRLAND_INSTANCE_SIGNATURE"))?;
    Ok(PathBuf::from(runtime)
        .join("hypr")
        .join(signature)
        .join(".socket.sock"))
}

/// Send one request (same syntax as `hyprctl`, e.g. `j/monitors all`) and
/// return the full reply. Hyprland closes the connection after replying.
fn request(command: &str) -> Result<String, Error> {
    let path = command_socket()?;
    let io_err = |e| Error::Io(path.clone(), e);
    let mut stream = UnixStream::connect(&path).map_err(io_err)?;
    stream.write_all(command.as_bytes()).map_err(io_err)?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply).map_err(io_err)?;
    Ok(reply)
}

/// All monitors Hyprland knows about, including disabled ones.
pub fn monitors() -> Result<Vec<Monitor>, Error> {
    let reply = request("j/monitors all")?;
    monitor::parse_monitors(&reply).map_err(Error::Parse)
}

/// Run Lua in Hyprland, like `hyprctl eval <code>`. Hyprland 0.57 uses a Lua
/// config and no longer accepts `keyword monitor`. Changes made this way are
/// lost when Hyprland reloads its config.
pub fn eval(code: &str) -> Result<(), Error> {
    let command = format!("eval {code}");
    let reply = request(&command)?;
    if reply.trim() == "ok" {
        Ok(())
    } else {
        Err(Error::Rejected { command, reply })
    }
}
