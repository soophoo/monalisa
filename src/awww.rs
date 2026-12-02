//! Thin wrapper around the awww command-line client (`awww`, `awww-daemon`).
//!
//! awww itself is the source of truth for which image each screen shows
//! (`awww query`), and it caches the last image per screen so it can restore
//! them at login (`awww restore`). monalisa keeps no wallpaper state of its own.

use std::fmt;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// How long to wait for a freshly started daemon to answer.
const DAEMON_STARTUP: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub enum Error {
    NotInstalled,
    Spawn(&'static str, io::Error),
    /// The command ran but failed; holds its stderr (or stdout).
    Failed(String),
    DaemonTimeout,
    Parse(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotInstalled => {
                write!(
                    f,
                    "awww is not installed (install it with: sudo pacman -S awww)"
                )
            }
            Error::Spawn(cmd, e) => write!(f, "couldn't run {cmd}: {e}"),
            Error::Failed(msg) => write!(f, "awww: {}", msg.trim()),
            Error::DaemonTimeout => write!(f, "awww-daemon didn't start within 5 seconds"),
            Error::Parse(msg) => write!(f, "unexpected output from awww query: {msg}"),
        }
    }
}

impl std::error::Error for Error {}

/// What one screen is showing, according to awww.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    /// Connector name, e.g. `eDP-1`.
    pub name: String,
    /// The image file, or `None` when it shows a plain colour.
    pub image: Option<PathBuf>,
}

/// Run `awww <args>` and return stdout.
fn awww(args: &[&str]) -> Result<String, Error> {
    let out = Command::new("awww")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => Error::NotInstalled,
            _ => Error::Spawn("awww", e),
        })?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let msg = if stderr.trim().is_empty() {
            String::from_utf8_lossy(&out.stdout).into_owned()
        } else {
            stderr.into_owned()
        };
        Err(Error::Failed(msg))
    }
}

/// Whether the `awww` client is on `PATH`.
pub fn installed() -> bool {
    !matches!(awww(&["--version"]), Err(Error::NotInstalled))
}

/// What every screen shows. Fails if the daemon isn't running.
pub fn query() -> Result<Vec<Output>, Error> {
    parse_query(&awww(&["query", "--json"])?)
}

/// Start `awww-daemon` in its own process group (so it outlives monalisa and
/// isn't hit by a Ctrl-C in monalisa's terminal), then wait until it answers.
pub fn start_daemon() -> Result<(), Error> {
    Command::new("awww-daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => Error::NotInstalled,
            _ => Error::Spawn("awww-daemon", e),
        })?;
    let deadline = Instant::now() + DAEMON_STARTUP;
    while Instant::now() < deadline {
        if query().is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(Error::DaemonTimeout)
}

/// Show `image` on the given screens, or on every screen if `outputs` is
/// empty. Starts the daemon first if it isn't running.
pub fn set_image(image: &Path, outputs: &[String]) -> Result<(), Error> {
    if query().is_err() {
        start_daemon()?;
    }
    let image = image.to_string_lossy();
    let joined = outputs.join(",");
    let mut args = vec!["img", image.as_ref()];
    if !outputs.is_empty() {
        args.extend(["--outputs", joined.as_str()]);
    }
    awww(&args).map(drop)
}

/// Parse `awww query --json`: an object mapping each namespace to a list of
/// `{ "name": ..., "displaying": { "image": ... } | { "color": ... }, ... }`.
pub fn parse_query(json: &str) -> Result<Vec<Output>, Error> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| Error::Parse(e.to_string()))?;
    let lists: Vec<&serde_json::Value> = match &value {
        serde_json::Value::Object(namespaces) => namespaces.values().collect(),
        list @ serde_json::Value::Array(_) => vec![list],
        _ => return Err(Error::Parse("expected an object or a list".into())),
    };
    let mut outputs = Vec::new();
    for entry in lists.into_iter().filter_map(|l| l.as_array()).flatten() {
        let name = entry["name"]
            .as_str()
            .ok_or_else(|| Error::Parse(format!("output without a name: {entry}")))?;
        let image = entry["displaying"]["image"].as_str().map(PathBuf::from);
        // The same screen can appear once per namespace; the first wins.
        if !outputs.iter().any(|o: &Output| o.name == name) {
            outputs.push(Output {
                name: name.to_string(),
                image,
            });
        }
    }
    Ok(outputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_images_and_colours() {
        let json = r##"{"": [
            {"name": "eDP-1", "width": 1366, "height": 768, "scale": 1.0,
             "displaying": {"image": "/home/me/Pictures/Wallpapers/a.jpg"}},
            {"name": "HDMI-A-1", "width": 1920, "height": 1200, "scale": 1.0,
             "displaying": {"color": "#000000ff"}}
        ]}"##;
        assert_eq!(
            parse_query(json).unwrap(),
            vec![
                Output {
                    name: "eDP-1".into(),
                    image: Some("/home/me/Pictures/Wallpapers/a.jpg".into()),
                },
                Output {
                    name: "HDMI-A-1".into(),
                    image: None,
                },
            ]
        );
    }

    #[test]
    fn accepts_a_bare_list() {
        let json = r#"[{"name": "eDP-1", "displaying": {"image": "/a.png"}}]"#;
        assert_eq!(parse_query(json).unwrap()[0].image, Some("/a.png".into()));
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_query("eDP-1: 1366x768").is_err());
    }
}
