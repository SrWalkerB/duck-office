//! Claro ou escuro do sistema no Linux, pelo portal do desktop
//! (`org.freedesktop.appearance` / `color-scheme`).
//!
//! O winit não informa o esquema no Wayland nem no X11, e nunca manda
//! `ThemeChanged` por lá: sem isto o tema "Sistema" ficaria sempre claro,
//! enquanto a moldura (desenhada pelo `sctk-adwaita`, que lê o portal) fica
//! escura no GNOME. Usa as mesmas ferramentas do D-Bus que o `sctk-adwaita`
//! (`dbus-send` e `dbus-monitor`); sem elas, ou sem portal, fica como antes.

use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use winit::event_loop::EventLoopProxy;

use crate::ColorScheme;

const DEST: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const NAMESPACE: &str = "org.freedesktop.appearance";
const KEY: &str = "color-scheme";

/// Mudança que chegou e ainda não foi entregue ao app.
static CHANGED: Mutex<Option<ColorScheme>> = Mutex::new(None);

/// `color-scheme` do portal: 1 = prefere escuro; 0 (sem preferência) e 2 = claro.
fn from_value(v: u32) -> ColorScheme {
    if v == 1 { ColorScheme::Dark } else { ColorScheme::Light }
}

/// O número no fim de uma linha do `dbus-send` ou do `dbus-monitor`
/// (`variant       uint32 1`).
fn value(line: &str) -> Option<u32> {
    let mut words = line.split_whitespace().rev();
    let v = words.next()?.parse().ok()?;
    (words.next()? == "uint32").then_some(v)
}

/// O esquema atual, perguntado ao portal. `None` sem portal ou sem resposta.
pub(crate) fn read() -> Option<ColorScheme> {
    let out = Command::new("dbus-send")
        .args(["--session", "--print-reply=literal", "--reply-timeout=200"])
        .arg(format!("--dest={DEST}"))
        .arg(PATH)
        .arg("org.freedesktop.portal.Settings.Read")
        .arg(format!("string:{NAMESPACE}"))
        .arg(format!("string:{KEY}"))
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    value(String::from_utf8_lossy(&out.stdout).trim()).map(from_value)
}

/// A mudança que chegou desde a última chamada.
pub(crate) fn take() -> Option<ColorScheme> {
    CHANGED.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Acompanha as mudanças do sistema numa thread; cada uma acorda o loop.
pub(crate) fn listen(proxy: EventLoopProxy<()>) {
    let spawned = std::thread::Builder::new().name("color-scheme".into()).spawn(move || {
        if let Err(e) = monitor(&proxy) {
            log::info!("sem acompanhar o tema do sistema: {e}");
        }
    });
    if let Err(e) = spawned {
        log::warn!("sem acompanhar o tema do sistema: {e}");
    }
}

fn monitor(proxy: &EventLoopProxy<()>) -> std::io::Result<()> {
    let rule = format!(
        "type='signal',path='{PATH}',interface='org.freedesktop.portal.Settings',member='SettingChanged'"
    );
    let mut cmd = Command::new("dbus-monitor");
    cmd.args(["--session", &rule]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    // SAFETY: só chama prctl, que pode rodar entre o fork e o exec. O
    // dbus-monitor termina junto com esta thread, que vive tanto quanto o
    // programa (senão ficaria órfão depois de fechar o app).
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    let Some(stdout) = child.stdout.take() else {
        return Ok(());
    };
    let mut signals = Signals::default();
    for line in BufReader::new(stdout).lines() {
        if let Some(scheme) = signals.feed(&line?) {
            *CHANGED.lock().unwrap_or_else(|e| e.into_inner()) = Some(scheme);
            if proxy.send_event(()).is_err() {
                break;
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Ok(())
}

/// Lê a saída do `dbus-monitor`. Cada sinal vem em várias linhas: o
/// cabeçalho, as strings (namespace e chave) e o valor.
///
/// ```text
/// signal time=... member=SettingChanged
///    string "org.freedesktop.appearance"
///    string "color-scheme"
///    variant       uint32 1
/// ```
#[derive(Default)]
struct Signals {
    strings: Vec<String>,
}

impl Signals {
    /// O esquema, quando a linha fecha um sinal de `color-scheme`.
    fn feed(&mut self, line: &str) -> Option<ColorScheme> {
        let t = line.trim();
        if t.starts_with("signal ") {
            self.strings.clear();
        } else if let Some(s) = t.strip_prefix("string \"").and_then(|s| s.strip_suffix('"')) {
            self.strings.push(s.to_owned());
        } else if let Some(v) = value(t)
            && self.strings == [NAMESPACE, KEY]
        {
            return Some(from_value(v));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values() {
        assert_eq!(value("variant       variant          uint32 1"), Some(1));
        assert_eq!(value("variant       uint32 0"), Some(0));
        assert_eq!(value("string \"color-scheme\""), None);
        assert_eq!(value("int32 1"), None);
        assert_eq!(from_value(1), ColorScheme::Dark);
        assert_eq!(from_value(0), ColorScheme::Light);
        assert_eq!(from_value(2), ColorScheme::Light);
    }

    /// Saída real do GNOME ao trocar para o modo escuro: o namespace do
    /// GNOME vem junto, com o valor em texto, e não conta.
    #[test]
    fn reads_monitor_output() {
        let out = "\
signal time=1.1 sender=:1.55 -> destination=(null destination) serial=1094 path=/org/freedesktop/portal/desktop; interface=org.freedesktop.portal.Settings; member=SettingChanged
   string \"org.gnome.desktop.interface\"
   string \"color-scheme\"
   variant       string \"prefer-dark\"
signal time=1.2 sender=:1.55 -> destination=(null destination) serial=1095 path=/org/freedesktop/portal/desktop; interface=org.freedesktop.portal.Settings; member=SettingChanged
   string \"org.freedesktop.appearance\"
   string \"color-scheme\"
   variant       uint32 1
signal time=1.3 sender=:1.55 -> destination=(null destination) serial=1096 path=/org/freedesktop/portal/desktop; interface=org.freedesktop.portal.Settings; member=SettingChanged
   string \"org.gnome.desktop.interface\"
   string \"accent-color\"
   variant       uint32 1
";
        let mut s = Signals::default();
        let got: Vec<_> = out.lines().filter_map(|l| s.feed(l)).collect();
        assert_eq!(got, [ColorScheme::Dark]);
    }
}
