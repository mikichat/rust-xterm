//! Automatic reconnect of an SSH tab whose connection dropped.

use super::*;

/// How long an automatic reconnect waits after the connection dropped.
pub const RECONNECT_DELAY_SECS: f64 = 5.0;
/// Automatic reconnects in a row before the tab gives up.
pub const RECONNECT_MAX: u32 = 3;
/// A connection that stayed up this long counts as good again: the count of
/// tries starts over.
pub const RECONNECT_STABLE_SECS: f64 = 60.0;
/// OpenSSH's exit code for a lost or failed connection. "exit" in the shell
/// ends with the shell's own code, so typing exit never reconnects.
pub const SSH_CONNECTION_LOST: u32 = 255;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Link {
    /// When the running terminal was started (egui time).
    pub(super) started_at: Option<f64>,
    /// When the terminal was seen stopped.
    pub(super) stopped_at: Option<f64>,
    /// Automatic reconnects made in a row.
    pub(super) attempts: u32,
    /// When the next automatic reconnect fires.
    pub(super) retry_at: Option<f64>,
    /// No automatic reconnect for this stop (user exit, turned off, too many tries, or cancelled).
    pub(super) given_up: bool,
}

/// True when a dropped connection is reconnected by itself.
fn should_auto_reconnect(enabled: bool, exit_code: Option<u32>, attempts: u32) -> bool {
    enabled && exit_code == Some(SSH_CONNECTION_LOST) && attempts < RECONNECT_MAX
}

impl App {
    /// Watches the SSH tabs, in front or not: marks when a connection
    /// dropped and reconnects it by itself when the settings allow it.
    pub(super) fn tick_reconnect(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let auto = self.settings.auto_reconnect;
        let mut due: Vec<usize> = Vec::new();
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if !matches!(tab.session.kind, SessionKind::Ssh { .. }) {
                continue;
            }
            let Body::Term { term: Some(t), .. } = &mut tab.body else { continue };
            let link = &mut tab.link;
            link.started_at.get_or_insert(now);
            t.poll_stopped();
            if !t.stopped {
                continue;
            }
            let stopped_at = *link.stopped_at.get_or_insert(now);
            if let Some(at) = link.retry_at {
                if now >= at {
                    due.push(i);
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64((at - now).min(1.0)));
                }
                continue;
            }
            if link.given_up {
                continue;
            }
            // The exit code can come a moment after the output ends.
            let code = t.exit_code();
            if code.is_none() && now - stopped_at < 2.0 {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
                continue;
            }
            if stopped_at - link.started_at.unwrap_or(stopped_at) >= RECONNECT_STABLE_SECS {
                link.attempts = 0;
            }
            if should_auto_reconnect(auto, code, link.attempts) {
                link.retry_at = Some(now + RECONNECT_DELAY_SECS);
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
            } else {
                link.given_up = true;
            }
        }
        for i in due {
            let attempts = self.tabs[i].link.attempts + 1;
            let had_focus = self.active == Some(i);
            self.restart_tab(i, ctx);
            self.tabs[i].link.attempts = attempts;
            self.tabs[i].want_focus = had_focus;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a lost connection reconnects by itself, a few times at most, and
    /// only when the setting is on. Typing exit (any other code) does not.
    #[test]
    fn auto_reconnect_rules() {
        assert!(should_auto_reconnect(true, Some(SSH_CONNECTION_LOST), 0));
        assert!(should_auto_reconnect(true, Some(255), RECONNECT_MAX - 1));
        assert!(!should_auto_reconnect(true, Some(255), RECONNECT_MAX));
        assert!(!should_auto_reconnect(false, Some(255), 0));
        assert!(!should_auto_reconnect(true, Some(0), 0));
        assert!(!should_auto_reconnect(true, Some(130), 0));
        assert!(!should_auto_reconnect(true, None, 0));
    }
}
