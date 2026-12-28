//! New versions from the project's GitHub releases. Nothing is replaced while the app is in
//! use: a version is fetched and checked on the side, and put in place when the app closes.
//! Uses the curl that macOS and Windows come with, so no network code has to be built in.

use crate::lang::tr;
use eframe::egui::Context;
use std::error::Error;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;

const RELEASES: &str = "https://github.com/JASDA0000/rspaint/releases";
const FILE: &str = if cfg!(windows) { "RSPaint-windows-x64-setup.exe" } else { "RSPaint-macos.dmg" };

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub struct Version([u32; 3]);

impl Version {
    /// Only plain numbers: this ends up in addresses and file names.
    fn parse(s: &str) -> Option<Self> {
        let parts: Vec<u32> = s.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
        Some(Self(parts.try_into().ok()?))
    }

    fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("a version like 1.2.3")
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

pub enum State {
    Idle,
    /// `asked`: the user wants to hear the answer even if there is nothing new.
    Checking { asked: bool, answer: mpsc::Receiver<Result<Version>> },
    Found(Version),
    Fetching(Version, mpsc::Receiver<Result<Package>>),
    /// Goes in when the app closes.
    Ready(Version, Package),
}

/// What a check or download that just ended has to tell.
pub enum News {
    Newest,
    Found(Version),
    Ready(Version),
    Failed(String),
}

pub struct Updates {
    pub state: State,
    /// Fetch new versions without asking. Otherwise only say that there is one.
    pub auto: bool,
    /// Start the app again after closing.
    pub restart: bool,
    ctx: Context,
}

impl Updates {
    pub fn new(ctx: Context) -> Self {
        Self { state: State::Idle, auto: true, restart: false, ctx }
    }

    /// Does `work` on the side and wakes the window when it is done.
    fn aside<T: Send + 'static>(&self, work: impl FnOnce() -> Result<T> + Send + 'static) -> mpsc::Receiver<Result<T>> {
        let (send, answer) = mpsc::channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(work());
            ctx.request_repaint();
        });
        answer
    }

    pub fn check(&mut self, asked: bool) {
        self.state = State::Checking { asked, answer: self.aside(latest) };
    }

    pub fn fetch(&mut self, version: Version) {
        self.state = State::Fetching(version, self.aside(move || Package::fetch(version)));
    }

    /// Picks up what has finished since the last frame.
    pub fn news(&mut self) -> Option<News> {
        match &self.state {
            State::Checking { asked, answer } => {
                let (asked, answer) = (*asked, answer.try_recv().ok()?);
                self.state = State::Idle;
                match answer {
                    Ok(v) if v > Version::current() => {
                        self.state = State::Found(v);
                        if self.auto && can_install() {
                            self.fetch(v);
                        }
                        asked.then_some(News::Found(v))
                    }
                    Ok(_) => asked.then_some(News::Newest),
                    // No internet is no reason to bother anyone who did not ask.
                    Err(e) => asked.then(|| News::Failed(e.to_string())),
                }
            }
            State::Fetching(version, answer) => {
                let (version, answer) = (*version, answer.try_recv().ok()?);
                match answer {
                    Ok(package) => {
                        self.state = State::Ready(version, package);
                        Some(News::Ready(version))
                    }
                    Err(e) => {
                        self.state = State::Found(version);
                        Some(News::Failed(e.to_string()))
                    }
                }
            }
            _ => None,
        }
    }

    /// For copies that cannot replace themselves.
    pub fn open_page(&self) {
        self.ctx.open_url(eframe::egui::OpenUrl::new_tab(format!("{RELEASES}/latest")));
    }

    /// Puts a fetched version in place. Call when closing: nobody is there to see an error,
    /// and the old version stays if anything fails.
    pub fn finish(&mut self) {
        // A window that is fully covered draws no frames, so a finished download may still wait.
        self.news();
        if let State::Ready(_, package) = std::mem::replace(&mut self.state, State::Idle)
            && let Err(e) = package.install(self.restart)
        {
            eprintln!("update: {e}");
        }
    }
}

/// Runs a system tool and returns what it prints.
fn run(program: &str, args: &[&str]) -> Result<String> {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashing up
    }
    let out = command.args(args).output().map_err(|e| format!("{program}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{program}: {}", String::from_utf8_lossy(&out.stderr).trim()).into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Full paths, so that no other program of that name gets run.
fn system(name: &str) -> String {
    if cfg!(windows) {
        let root = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
        format!(r"{root}\System32\{name}.exe")
    } else {
        format!("/usr/bin/{name}")
    }
}

fn curl(args: &[&str]) -> Result<String> {
    let safe = ["-fsS", "--proto", "=https", "--connect-timeout", "20", "--max-time", "900"];
    run(&system("curl"), &[&safe, args].concat())
}

/// GitHub answers `/releases/latest` with the address of the newest published release.
fn latest() -> Result<Version> {
    let headers = curl(&["-I", &format!("{RELEASES}/latest")])?;
    tagged(&headers).ok_or_else(|| tr("GitHub gave no version", "GitHub ไม่ได้บอกเวอร์ชัน").into())
}

fn tagged(headers: &str) -> Option<Version> {
    let line = headers.lines().find(|l| l.to_ascii_lowercase().starts_with("location:"))?;
    Version::parse(line.trim().rsplit_once("/tag/v")?.1)
}

/// The SHA-256 that `SHA256SUMS.txt` lists for `file`.
fn listed<'a>(sums: &'a str, file: &str) -> Option<&'a str> {
    let sum = sums.lines().filter_map(|l| l.split_once("  ")).find(|l| l.1.trim() == file)?.0;
    (sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit())).then_some(sum)
}

/// The installed copy that can be replaced: the app bundle, or the folder of the Windows
/// installer. None for one built from source, which its owner updates.
fn installed() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if cfg!(target_os = "macos") {
        return exe.ancestors().nth(3).filter(|p| p.extension().is_some_and(|e| e == "app")).map(Into::into);
    }
    exe.parent().filter(|p| cfg!(windows) && p.join("unins000.exe").exists()).map(Into::into)
}

/// Whether this copy can replace itself. Not when it runs from the disk image, say.
pub fn can_install() -> bool {
    let Some(place) = installed() else { return false };
    if cfg!(windows) {
        return true;
    }
    let test = place.with_file_name(format!(".rspaint-{}", std::process::id()));
    std::fs::create_dir(&test).and_then(|()| std::fs::remove_dir(&test)).is_ok()
}

/// A checked download, in a folder of its own that goes away with it.
pub struct Package {
    dir: PathBuf,
}

impl Drop for Package {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Package {
    fn fetch(version: Version) -> Result<Self> {
        let package = Self { dir: std::env::temp_dir().join(format!("rspaint-update-{}", std::process::id())) };
        let _ = std::fs::remove_dir_all(&package.dir);
        std::fs::create_dir(&package.dir)?;
        let from = |name| format!("{RELEASES}/download/v{version}/{name}");
        let path = package.dir.join(FILE);
        let file = path.to_str().ok_or("temp folder")?;
        let sums = curl(&["-L", &from("SHA256SUMS.txt")])?;
        curl(&["-L", "-o", file, &from(FILE)])?;
        let actual = if cfg!(windows) {
            run(&system("certutil"), &["-hashfile", file, "SHA256"])?
        } else {
            run(&system("shasum"), &["-a", "256", file])?
        };
        if !listed(&sums, FILE).is_some_and(|sum| actual.contains(sum)) {
            return Err(tr("The download is damaged. Nothing was changed.", "ไฟล์ที่ดาวน์โหลดไม่สมบูรณ์ ยังไม่มีอะไรถูกเปลี่ยน").into());
        }
        #[cfg(target_os = "macos")]
        {
            let (disk, app) = (package.dir.join("disk"), package.dir.join("RSPaint.app"));
            let (disk, app) = (disk.to_str().ok_or("temp folder")?, app.to_str().ok_or("temp folder")?);
            run("/usr/bin/hdiutil", &["attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint", disk, file])?;
            let copied = run("/usr/bin/ditto", &[&format!("{disk}/RSPaint.app"), app]);
            run("/usr/bin/hdiutil", &["detach", "-quiet", "-force", disk])?;
            copied?;
        }
        Ok(package)
    }

    #[cfg(target_os = "macos")]
    fn install(self, restart: bool) -> Result<()> {
        let app = installed().ok_or("not installed")?;
        let beside = |what| app.with_file_name(format!(".RSPaint-{what}-{}.app", std::process::id()));
        let (new, old) = (beside("new"), beside("old"));
        // Copy first, so that what is left are two renames that cannot stop half-way.
        let copied = run("/usr/bin/ditto", &[&self.dir.join("RSPaint.app").to_string_lossy(), &new.to_string_lossy()]);
        let done = copied.and_then(|_| {
            std::fs::rename(&app, &old)?;
            std::fs::rename(&new, &app).inspect_err(|_| drop(std::fs::rename(&old, &app)))?;
            Ok(())
        });
        let _ = std::fs::remove_dir_all(if done.is_ok() { &old } else { &new });
        if restart {
            Command::new("/usr/bin/open").arg("-n").arg(&app).spawn()?;
        }
        done
    }

    #[cfg(windows)]
    fn install(self, restart: bool) -> Result<()> {
        // A second window may hold unsaved work, so never close it: then this fails and the
        // next start tries again.
        let mut setup = Command::new(self.dir.join(FILE));
        setup.args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOCLOSEAPPLICATIONS"]);
        if restart {
            setup.arg("/RELAUNCH=1");
        }
        setup.spawn()?;
        // It runs from that folder, which Windows cleans up later.
        std::mem::forget(self);
        Ok(())
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn install(self, _: bool) -> Result<()> {
        Err("not installed".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers_and_nothing_else_gets_through() {
        let v = |s| Version::parse(s);
        assert!(v("0.10.0") > v("0.9.9") && v("1.0.0") > v("0.99.0") && v("0.2.0") == v("0.2.0"));
        assert!(["", "1.2", "1.2.3.4", "1.2.3-beta", "1.2.3/../x", "v1.2.3"].iter().all(|s| v(s).is_none()));
        let page = |tag: &str| format!("HTTP/2 302 \r\nserver: github.com\r\nLocation: {RELEASES}{tag}\r\n\r\n");
        assert_eq!(tagged(&page("/tag/v1.2.3")), v("1.2.3"));
        assert_eq!(tagged(&page("")), None, "nothing released yet");
    }

    #[test]
    fn only_the_right_checksum_is_taken() {
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let sums = format!("{a}  RSPaint-macos.dmg\n{b}  RSPaint-windows-x64-setup.exe\n  empty\n");
        assert_eq!(listed(&sums, "RSPaint-windows-x64-setup.exe"), Some(&*b));
        assert_eq!((listed(&sums, "empty"), listed(&sums, "other")), (None, None));
    }
}
