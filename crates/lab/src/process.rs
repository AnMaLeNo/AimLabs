//! Un programme lancé par le labo, avec tous ceux qu'il lance à son tour : ils s'arrêtent ensemble, et aucun ne survit
//! au labo.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::process::Command;
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, timeout};

use crate::api::LogSource;
use crate::cargo;
use family::Family;

/// Le temps laissé à un programme pour finir après qu'on le lui a demandé.
const GRACE: Duration = Duration::from_secs(3);
/// Le temps laissé à ses dernières lignes pour arriver, une fois qu'il est fini.
const LAST_LINES: Duration = Duration::from_millis(500);
/// Une ligne plus longue arrive en plusieurs morceaux.
const LINE_BYTES: u64 = 64 << 10;

pub struct Launch {
    /// Le programme et ses arguments.
    pub command: Vec<OsString>,
    pub dir: PathBuf,
    pub env: Vec<(&'static str, OsString)>,
    /// Il laisse le processeur au jeu : une compilation, un entraînement.
    pub background: bool,
}

/// Un programme et sa descendance.
pub struct Tree {
    family: Family,
    readers: JoinSet<()>,
}

impl Tree {
    /// `on_line` reçoit chaque ligne écrite, sans code de couleur.
    pub async fn launch(
        launch: &Launch,
        on_line: impl Fn(LogSource, String) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let (program, arguments) = launch.command.split_first().ok_or(io::ErrorKind::InvalidInput)?;
        let search_path = cargo::search_path();
        let mut command = Command::new(located(Path::new(program), &launch.dir, &search_path));
        command
            .args(arguments)
            .current_dir(&launch.dir)
            .env("PATH", search_path)
            .envs(launch.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let (family, output, error) = Family::launch(command, launch.background).await?;
        let on_line = Arc::new(on_line);
        let mut readers = JoinSet::new();
        if let Some(output) = output {
            let on_line = on_line.clone();
            readers.spawn(read_lines(output, move |line| on_line(LogSource::Output, line)));
        }
        if let Some(error) = error {
            readers.spawn(read_lines(error, move |line| on_line(LogSource::Error, line)));
        }
        Ok(Self { family, readers })
    }

    /// Attend que le programme finisse de lui-même et rend son code. Il peut laisser derrière lui des programmes qu'il a
    /// lancés : [`Tree::stop`] les emporte.
    pub async fn ended(&mut self) -> Option<i32> {
        self.family.leader().await
    }

    /// Demande à tous de finir, puis tue ceux qui restent. Au retour, plus rien ne tourne et tout ce qu'ils ont écrit a
    /// été lu.
    pub async fn stop(mut self) {
        if self.family.ask() {
            let deadline = Instant::now() + GRACE;
            while !self.family.gone() && Instant::now() < deadline {
                sleep(Duration::from_millis(20)).await;
            }
        }
        self.family.end().await;
        // Un descendant qui s'est détaché exprès peut tenir les tuyaux ouverts : on ne l'attend pas.
        let _ = timeout(LAST_LINES, async { while self.readers.join_next().await.is_some() {} }).await;
    }
}

/// Un programme désigné par un chemin se cherche depuis le dossier où on le lance, sur tous les systèmes ; un nom seul,
/// dans le `PATH` qu'il aura.
fn located(program: &Path, dir: &Path, search_path: &OsStr) -> PathBuf {
    if program.components().count() > 1 {
        return dir.join(program);
    }
    family::find(program, search_path).unwrap_or_else(|| program.to_owned())
}

/// Une commande telle qu'on la taperait.
pub fn shown(command: &[OsString]) -> String {
    format!("$ {}", command.join(OsStr::new(" ")).display())
}

/// Pourquoi un programme n'a pas pu être lancé.
pub fn explain(command: &[OsString], error: &io::Error) -> String {
    let program = command.first().cloned().unwrap_or_default();
    if error.kind() == io::ErrorKind::NotFound && cargo::is_cargo(&program) {
        return cargo::MISSING.into();
    }
    let program = program.to_string_lossy();
    match error.kind() {
        io::ErrorKind::NotFound => format!("`{program}` est introuvable : est-il installé, et dans le PATH ?"),
        io::ErrorKind::PermissionDenied => format!("`{program}` ne peut pas être lancé : il n'est pas exécutable."),
        _ => format!("`{program}` n'a pas pu être lancé : {error}"),
    }
}

async fn read_lines(source: impl AsyncRead + Unpin, on_line: impl Fn(String)) {
    let mut source = BufReader::new(source);
    let mut line = Vec::new();
    while let Ok(1..) = (&mut source).take(LINE_BYTES).read_until(b'\n', &mut line).await {
        on_line(readable(&line));
        line.clear();
    }
}

/// Ce qu'un terminal finirait par montrer de cette ligne : sans couleurs, et sans ce qu'un retour chariot a recouvert.
pub fn readable(line: &[u8]) -> String {
    let text = String::from_utf8_lossy(line);
    let plain = anstream::adapter::strip_str(&text).to_string();
    let plain = plain.trim_end_matches(['\r', '\n']);
    plain.rsplit('\r').next().unwrap_or(plain).to_owned()
}

#[cfg(unix)]
mod family {
    use std::env::split_paths;
    use std::ffi::OsStr;
    use std::io;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::Stdio;
    use std::time::Duration;

    use rustix::process::{Pid, Signal, kill_process_group, setpriority_pgrp, test_kill_process_group};
    use tokio::process::{Child, ChildStderr, ChildStdout, Command};
    use tokio::time::timeout;

    /// Un programme cherché dans un `PATH` qui n'est pas le nôtre. La bibliothèque standard sait le faire, mais en copiant
    /// d'abord tout le processus du jeu (`fork`) ; avec un chemin entier, elle n'a rien à copier (`posix_spawn`).
    pub fn find(program: &Path, search_path: &OsStr) -> Option<PathBuf> {
        let folders = split_paths(search_path).filter(|folder| folder.is_absolute());
        folders.map(|folder| folder.join(program)).find(|place| {
            place.metadata().is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        })
    }

    /// Un groupe de processus, surveillé avant même que le programme y naisse : le labo peut être tué net à n'importe
    /// quel instant (un plantage du jeu, un `kill -9`), rien ne lui survit.
    pub struct Family {
        leader: Child,
        /// Donne son numéro au groupe, et attend. Une demande de finir l'emporte avec les autres.
        anchor: Child,
        group: Pid,
        /// Hors du groupe, le tue quand le labo disparaît.
        guardian: Child,
        ended: bool,
    }

    /// Personne n'écrit jamais dans l'entrée de ces deux-là : `read` ne finit que si le labo n'est plus là pour la tenir.
    const ANCHOR: &str = "read -r line";
    const GUARDIAN: &str = r#"read -r line; kill -s KILL -- "-$1""#;

    fn watch(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script, "aimlabs-gardien"]);
        command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        // Chacun son groupe : un Ctrl-C au terminal du labo ne touche ni eux ni le programme.
        command.process_group(0).kill_on_drop(true);
        command
    }

    impl Family {
        pub async fn launch(
            mut command: Command,
            background: bool,
        ) -> io::Result<(Self, Option<ChildStdout>, Option<ChildStderr>)> {
            let mut anchor = watch(ANCHOR).spawn()?;
            let group = anchor.id().and_then(|id| Pid::from_raw(id as i32)).ok_or(io::ErrorKind::NotFound)?;
            let mut guardian = watch(GUARDIAN).arg(group.to_string()).spawn()?;
            let mut leader = match command.process_group(group.as_raw_pid()).kill_on_drop(true).spawn() {
                Ok(leader) => leader,
                Err(error) => {
                    // Relever leur fin nous-mêmes : à défaut, tokio attraperait `SIGCHLD` dans tout le processus du jeu.
                    let _ = tokio::join!(anchor.kill(), guardian.kill());
                    return Err(error);
                }
            };
            if background {
                // Au pire, il tourne avec la priorité de tout le monde.
                let _ = setpriority_pgrp(Some(group), 10);
            }
            let (output, error) = (leader.stdout.take(), leader.stderr.take());
            Ok((Self { leader, anchor, group, guardian, ended: false }, output, error))
        }

        pub async fn leader(&mut self) -> Option<i32> {
            self.leader.wait().await.ok()?.code()
        }

        /// Demande à tous de finir. `false` : il n'y a aucun moyen de le demander.
        pub fn ask(&self) -> bool {
            kill_process_group(self.group, Signal::TERM).is_ok()
        }

        pub fn gone(&mut self) -> bool {
            // Nos enfants d'abord : tant qu'on n'a pas relevé leur code, ils comptent encore dans le groupe.
            let ours = [&mut self.leader, &mut self.anchor].map(|child| !matches!(child.try_wait(), Ok(None)));
            ours == [true, true] && test_kill_process_group(self.group).is_err()
        }

        pub async fn end(&mut self) {
            if !self.gone() {
                let _ = kill_process_group(self.group, Signal::KILL);
                // Un processus bloqué dans un pilote ne meurt qu'en en sortant : le labo n'attend pas après lui.
                let _ = timeout(Duration::from_secs(1), self.leader.wait()).await;
                let _ = self.anchor.wait().await;
            }
            let _ = self.guardian.kill().await;
            self.ended = true;
        }
    }

    impl Drop for Family {
        fn drop(&mut self) {
            if !self.ended {
                let _ = kill_process_group(self.group, Signal::KILL);
            }
        }
    }
}

#[cfg(windows)]
mod family {
    use std::ffi::OsStr;
    use std::io;
    use std::path::{Path, PathBuf};

    use process_wrap::tokio::{ChildWrapper, CommandWrap, CreationFlags, JobObject, KillOnDrop};
    use tokio::process::{ChildStderr, ChildStdout, Command};
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent, GetConsoleCP};
    use windows_sys::Win32::System::Threading::{
        BELOW_NORMAL_PRIORITY_CLASS, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW,
    };

    /// Le système cherche lui-même dans le `PATH` qu'on donne au programme.
    pub fn find(_program: &Path, _search_path: &OsStr) -> Option<PathBuf> {
        None
    }

    /// Un « job » de Windows : la mort du labo ferme sa poignée, et le système tue tous ceux qui sont dedans.
    pub struct Family {
        leader: Box<dyn ChildWrapper>,
        /// Le programme partage la console du labo : c'est par elle qu'on peut lui demander de finir.
        console: bool,
    }

    impl Family {
        pub async fn launch(
            command: Command,
            background: bool,
        ) -> io::Result<(Self, Option<ChildStdout>, Option<ChildStderr>)> {
            // SAFETY : cette fonction n'a ni argument ni condition d'appel ; elle rend 0 sans console.
            let console = unsafe { GetConsoleCP() } != 0;
            let window = if console { CREATE_NEW_PROCESS_GROUP } else { CREATE_NO_WINDOW };
            let priority = if background { BELOW_NORMAL_PRIORITY_CLASS } else { 0 };
            let mut command = CommandWrap::from(command);
            command.wrap(CreationFlags(window | priority)).wrap(KillOnDrop).wrap(JobObject);
            let mut leader = command.spawn()?;
            let (output, error) = (leader.stdout().take(), leader.stderr().take());
            Ok((Self { leader, console }, output, error))
        }

        pub async fn leader(&mut self) -> Option<i32> {
            // Celui du dessous : le « job » n'est fini que quand toute la descendance l'est.
            self.leader.inner_mut().wait().await.ok()?.code()
        }

        /// Demande à tous de finir. `false` : il n'y a aucun moyen de le demander.
        pub fn ask(&mut self) -> bool {
            let Some(group) = self.leader.id().filter(|_| self.console) else { return false };
            // SAFETY : ni pointeur ni condition d'appel ; un groupe disparu ne fait que rendre 0.
            unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, group) != 0 }
        }

        pub fn gone(&mut self) -> bool {
            !matches!(self.leader.try_wait(), Ok(None))
        }

        pub async fn end(&mut self) {
            if !self.gone() {
                let _ = self.leader.start_kill();
                let _ = self.leader.inner_mut().wait().await;
            }
        }
    }
}
