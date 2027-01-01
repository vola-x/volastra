//! Join and Sign In : one dialog over the window. Join My Team takes the link an invitation sent
//! (pasted, or the app opened by it); the server is asked who it is for (`/v1/join/peek`), a
//! password is chosen, and this computer signs in as that account (`/v1/join`). Sign In to Imbrex
//! is for someone who has an account: the server found as its address is typed, then email and
//! password. You're in ends a join. What is typed is the dialog's (`pdm.view.texts`).

use crate::app_state::AppState;
use crate::pdm_link::{Server, http};
use crate::pdm_state::{device_name, say, server_url};
use crate::pdm_worker::Apply;
use cad_brand::{APP, APP_ID};
use cad_words::ui::pdm_join as words;
use futures::FutureExt as _;
use pdm_protocol::{ErrorCode, InvitedAs, Join, JoinCode};
use serde_json::{Value, json};

/// The dialog's fields (`pdm.edit`).
pub const LINK: &str = "join.link";
pub const PASSWORD: &str = "join.password";
pub const CONFIRM: &str = "join.confirm";
pub const DEVICE: &str = "join.device";
pub const SERVER: &str = "signin.server";
pub const EMAIL: &str = "signin.email";
pub const SIGN_IN_PASSWORD: &str = "signin.password";

/// Which of the dialog's screens shows.
#[derive(Clone, Debug, PartialEq)]
pub enum JoinStep {
    /// Join My Team: the link (once it is taken and the server says who it
    /// is for, Join <organisation>).
    Join,
    /// Sign In to Imbrex.
    SignIn,
    /// You're in: the organisation, the person, the project to browse.
    Done {
        org: String,
        name: String,
        project: Option<String>,
    },
}

/// What an invitation that does not work says: what happened, what to do,
/// and whether trying again could help (a server not reached).
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub title: String,
    pub hint: String,
    pub again: bool,
    /// The kind of note: spent (an error), past its time (a warning), not
    /// reached (plain).
    pub kind: RefusedKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RefusedKind {
    Used,
    Expired,
    Unreachable,
    Other,
}

/// Join's and Sign In's dialog.
#[derive(Clone, Debug, Default)]
pub struct JoinForm {
    /// The dialog showing, and which screen.
    pub dialog: Option<JoinStep>,
    /// What the link came to, the server's address and the code: the form
    /// asks for a password once there is one.
    pub taken: Option<(String, String)>,
    /// Who the invitation is for, as the server said.
    pub invited: Option<InvitedAs>,
    pub asking: bool,
    /// An invitation that does not work, or a password refused.
    pub refused: Option<Refused>,
    /// What Join itself refused (the passwords), beside its button.
    pub error: Option<cad_words::Text>,
    pub joining: bool,
    /// This computer's name is being typed (Rename).
    pub renaming: bool,
    /// Imbrex was off when the dialog opened: Cancel turns it off again.
    pub was_off: bool,
    /// The server in use as the dialog opened: Sign In's server field sets
    /// it as it is left, and Cancel puts it back.
    pub server_before: Option<String>,
    /// The link at its last change: a change that puts in more than one
    /// character at once is a paste, asked about at once.
    pub typed: String,
}

impl JoinForm {
    /// A link was taken: the form asks for a password.
    pub fn open(&self) -> bool {
        self.taken.is_some()
    }
}

/// How many characters `now` puts in where `before` was: what lies
/// between the start and the end the two share. A key is one; a paste,
/// over a selection or not, is more.
fn put_in(before: &str, now: &str) -> usize {
    let (b, n): (Vec<char>, Vec<char>) = (before.chars().collect(), now.chars().collect());
    let start = b.iter().zip(&n).take_while(|(x, y)| x == y).count();
    let end = b[start..]
        .iter()
        .rev()
        .zip(n[start..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    n.len() - start - end
}

/// An invitation's refusal in the server's words ("This invitation has
/// already been used. Ask an Admin for a new one."), parted into what
/// happened and what to do.
fn refused_of(message: &cad_words::Text, kind: RefusedKind) -> Refused {
    let said = message.render();
    let m = said.trim();
    let (title, hint) = match m.find(". ") {
        Some(i) => (m[..=i].to_owned(), m[i + 2..].trim().to_owned()),
        None => (m.to_owned(), String::new()),
    };
    Refused {
        title,
        hint,
        again: false,
        kind,
    }
}

/// Can't reach the link's server.
fn unreachable(url: &str) -> Refused {
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or(url)
        .trim_end_matches('/')
        .to_owned();
    Refused {
        title: words::cant_reach_host(&host).to_string(),
        hint: words::CHECK_YOUR_INTERNET_CONNECTION.text().into(),
        again: true,
        kind: RefusedKind::Unreachable,
    }
}

/// An invitation's link: `https://<server>/join#<code>`, as the server
/// makes it, or `<app id>://join?server=…&code=…`, what the link's page
/// opens the app with.
pub fn parse_link(text: &str) -> Option<(String, String)> {
    let t = text.trim();
    if let Some(query) = scheme_query(t) {
        let (mut server, mut code) = (None, None);
        for pair in query.split('&') {
            let (k, v) = pair.split_once('=')?;
            match k {
                "server" => server = Some(percent_decode(v)?),
                "code" => code = Some(percent_decode(v)?),
                _ => {}
            }
        }
        return good(&server?, &code?);
    }
    let (server, code) = t.split_once("/join#")?;
    good(server, code)
}

/// What follows the `?` of `<app id>://join?…`; none for any other link.
/// Also read as `<app id>://join/?…`, in any case: a system may hand a link
/// over in its own standard form, with a slash where it has no path (a join
/// page's link reached the app so, and was refused).
fn scheme_query(link: &str) -> Option<&str> {
    let (scheme, rest) = link.split_once("://")?;
    let (host, query) = rest.split_once('?')?;
    let host = host.strip_suffix('/').unwrap_or(host);
    (scheme.eq_ignore_ascii_case(APP_ID) && host.eq_ignore_ascii_case("join")).then_some(query)
}

fn good(server: &str, code: &str) -> Option<(String, String)> {
    let server = server.trim().trim_end_matches('/');
    let code = code.trim();
    let web = server.starts_with("https://") || server.starts_with("http://");
    (web && !code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric()))
        .then(|| (server.to_owned(), code.to_owned()))
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Links the system asked the app to open (`<app id>://…`, the join
/// page's Open button), kept for the next tick: gpui's hook has no app to
/// act in.
static OPENED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// gpui's open-URL hook (`Application::on_open_urls`). A file the system
/// asked the app to open comes this way too, as a `file://` URL (macOS's
/// Finder: a double-click, Open With, a file dropped on the Dock icon, the
/// files the bundle declares it opens), and is opened as a
/// file a later start hands over is (`single_instance::open_later`).
pub fn opened(urls: Vec<String>) {
    let (files, links): (Vec<_>, Vec<_>) = urls.into_iter().partition(|u| u.starts_with("file://"));
    for url in files {
        match crate::single_instance::file_url_path(&url) {
            Some(path) => crate::single_instance::open_later(path),
            None => log::warn!("{APP} was asked to open a file on another computer"),
        }
    }
    if let Ok(mut o) = OPENED.lock() {
        o.extend(links);
    }
}

/// Whether a link waits for the next tick.
pub(crate) fn link_waits() -> bool {
    OPENED.lock().is_ok_and(|o| !o.is_empty())
}

impl AppState {
    /// The links opened since the last tick: an invitation's opens Join,
    /// Imbrex turned on for it.
    pub(crate) fn pdm_take_opened(&mut self) -> bool {
        let urls = match OPENED.lock() {
            Ok(mut o) if !o.is_empty() => std::mem::take(&mut *o),
            _ => return false,
        };
        let join = format!("{APP_ID}://join");
        for url in urls {
            // never logged whole: an invitation's code is as good as a password
            if !url.starts_with(&join) {
                log::warn!("{APP} was asked to open a link it has no use for");
                continue;
            }
            self.run("pdm.join", json!({ "link": url }));
        }
        true
    }

    /// Join's and Sign In's commands. `pdm.join`: `{}` opens Join My
    /// Team; `{"link"}` takes a link (typed, pasted, or the app's scheme)
    /// and asks who it is for, a script's `{"password"}` joining at once;
    /// `{"what": "sign_in" | "join" | "again" | "rename" | "browse"}` moves
    /// between the screens. `pdm.join_go` joins; `pdm.join_cancel`
    /// closes the dialog.
    pub(crate) fn pdm_join_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        Some(match id {
            "pdm.join" => self.pdm_join(args),
            "pdm.join_go" => self.pdm_join_go(),
            "pdm.join_cancel" => {
                self.pdm_join_close();
                Ok(())
            }
            _ => return None,
        })
    }

    /// The dialog closed without joining or signing in: Imbrex goes back
    /// off when it was off as the dialog opened, so a way not taken
    /// leaves this computer not connected.
    pub(crate) fn pdm_join_close(&mut self) {
        // joining: the server makes the account whatever the dialog does,
        // so it is waited for (seconds), never cancelled
        if self.pdm.join.joining {
            return;
        }
        // signing in from the dialog: let go with it
        if self.pdm.signing_in {
            self.pdm_sign_in_cancel();
        }
        let was_off = self.pdm.join.was_off;
        let before = self.pdm.join.server_before.take();
        self.pdm.join = JoinForm::default();
        for k in [LINK, PASSWORD, CONFIRM, DEVICE, SIGN_IN_PASSWORD] {
            self.pdm.view.texts.remove(k);
        }
        if self
            .pdm
            .view
            .field
            .as_ref()
            .is_some_and(|f| f.key.starts_with("join.") || f.key.starts_with("signin."))
        {
            self.pdm.view.field = None;
        }
        if was_off && self.pdm.me.is_none() && self.pdm.on() {
            self.run(
                "settings.set",
                json!({ "key": "pdm.enabled", "value": false }),
            );
            self.pdm_front_door();
        }
        // a server typed in Sign In and cancelled: the one before, back
        if let Some(before) = before
            && self.pdm.token.is_none()
            && before.trim() != self.settings.pdm.server.trim()
        {
            if self.pdm.on() {
                let _ = self.pdm_setting("pdm.server", &json!(before));
            } else {
                self.settings.pdm.server = before;
                self.save_settings();
            }
        }
    }

    /// Opens the dialog at `step`, Imbrex on for it.
    fn pdm_join_open(&mut self, step: JoinStep) -> Result<(), cad_words::Text> {
        if self.pdm.join.dialog.is_none() {
            self.pdm.join.was_off = self.pdm_not_connected();
            self.pdm.join.server_before = Some(self.settings.pdm.server.clone());
        }
        // a way in: Imbrex on as it begins
        self.pdm_turn_on()?;
        self.settings_commit();
        self.settings_view = None;
        if step == JoinStep::SignIn {
            let server = self.settings.pdm.server.clone();
            let email = self.pdm.email.clone();
            let v = &mut self.pdm.view.texts;
            v.entry(SERVER.into()).or_insert(server.clone());
            v.entry(EMAIL.into()).or_insert(email);
            // an address already there is asked who it is, as one typed is
            if !server.trim().is_empty() && matches!(self.pdm.check, crate::pdm_state::Check::None)
            {
                let _ = self.pdm_check_server();
            }
        }
        self.pdm.join.dialog = Some(step);
        Ok(())
    }

    fn pdm_join(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        // You're in's button: the project in the Imbrex tab (signed in by now)
        if args.get("what").and_then(Value::as_str) == Some("browse") {
            let name = match &self.pdm.join.dialog {
                Some(JoinStep::Done { project, .. }) => project.clone(),
                _ => None,
            };
            self.pdm.join = JoinForm::default();
            let project =
                name.and_then(|n| self.pdm.projects.iter().find(|p| p.name == n).map(|p| p.id));
            return match project {
                Some(p) => self.run_result("pdm.show", json!({ "project": p })),
                None => {
                    self.pdm_front_door();
                    Ok(())
                }
            };
        }
        // signed in, a link never moves this computer to another server:
        // any page can hold one
        if self.pdm.token.is_some() && self.pdm.me.is_some() {
            let org = self
                .pdm
                .org_name()
                .unwrap_or(words::AN_ORGANISATION.text())
                .to_owned();
            self.pdm_join_close();
            let signing_in = args.get("what").and_then(Value::as_str) == Some("sign_in");
            return Err(if signing_in {
                words::you_are_already_signed_in_to(&org)
            } else {
                words::signed_in_to_org_sign_out(&org)
            });
        }
        let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_owned);
        match s("what").as_deref() {
            Some("sign_in") => return self.pdm_join_open(JoinStep::SignIn),
            Some("join") => {
                self.pdm_join_open(JoinStep::Join)?;
                self.pdm.join.refused = None;
                // no link yet: its field waits for it, so ⌘V pastes there
                if self.pdm.join.taken.is_none() && self.pdm.view.text(LINK).trim().is_empty() {
                    return self.run_result("pdm.edit", json!({ "key": LINK }));
                }
                return Ok(());
            }
            // Paste Another Link: the link gone, the field waiting
            Some("again") if !self.pdm.join.refused.as_ref().is_some_and(|r| r.again) => {
                self.pdm.join.refused = None;
                self.pdm.join.taken = None;
                self.pdm.join.invited = None;
                self.pdm.view.texts.remove(LINK);
                return self.run_result("pdm.edit", json!({ "key": LINK }));
            }
            // Try Again: the server asked anew
            Some("again") => {
                self.pdm.join.refused = None;
                if let Some(t) = self.pdm.join.taken.clone() {
                    self.pdm_join_ask(t);
                }
                return Ok(());
            }
            Some("rename") => {
                let name = self.pdm_join_device();
                self.pdm.view.texts.insert(DEVICE.into(), name);
                self.pdm.join.renaming = true;
                return self.run_result("pdm.edit", json!({ "key": DEVICE }));
            }
            _ => {}
        }
        self.pdm_join_open(JoinStep::Join)?;
        if let Some(link) = s("link") {
            // pasted or given while the field was being typed into: the
            // link, not what the field held
            if self.pdm.view.field.as_ref().is_some_and(|f| f.key == LINK) {
                self.pdm.view.field = None;
            }
            self.pdm.view.texts.insert(LINK.into(), link);
        }
        let typed = self.pdm.view.text(LINK).to_owned();
        // opened with nothing typed: the field waits for the link
        if typed.trim().is_empty() {
            self.pdm.join.refused = None;
            return self.run_result("pdm.edit", json!({ "key": LINK }));
        }
        let Some(taken) = parse_link(&typed) else {
            self.pdm.join.refused = Some(refused_of(
                &words::THAT_IS_NOT_AN_INVITATION_LINK.into(),
                RefusedKind::Other,
            ));
            return Ok(());
        };
        self.pdm.join.refused = None;
        if self.pdm.join.taken.as_ref() != Some(&taken) {
            self.pdm.join.invited = None;
            // the link's server is kept in the form, Settings' written only
            // once Join has signed in there
            self.pdm.join.taken = Some(taken.clone());
            self.pdm_join_ask(taken);
        }
        if let Some(p) = s("password") {
            self.pdm.view.texts.insert(PASSWORD.into(), p.clone());
            self.pdm
                .view
                .texts
                .insert(CONFIRM.into(), s("confirm").unwrap_or(p));
            return self.pdm_join_go();
        }
        Ok(())
    }

    /// The link typed or pasted into Join My Team: a paste goes on to who it
    /// is for at once; a link typed key by key waits for Enter (or a click
    /// away), as each key's link would be asked about with a code that is
    /// wrong, and the server counts every wrong code against the
    /// invitations of everyone on it.
    pub(crate) fn pdm_join_typed(&mut self) {
        let text = self.pdm.view.text(LINK).to_owned();
        let pasted = put_in(&self.pdm.join.typed, &text) > 1;
        self.pdm.join.typed = text.clone();
        if pasted && parse_link(&text).is_some() {
            let _ = self.pdm_join(&Value::Null);
        }
    }

    /// The name this computer joins as: as renamed, else the machine's.
    pub(crate) fn pdm_join_device(&self) -> String {
        let typed = self.pdm.view.text(DEVICE).trim();
        if !typed.is_empty() {
            return typed.to_owned();
        }
        // scripted runs never name the machine they run on
        if self.fixed_clock {
            words::VOLASTRA_SCRIPTED.english().to_owned()
        } else {
            device_name()
        }
    }

    /// Who the invitation is for, asked of its server.
    fn pdm_join_ask(&mut self, (url, code): (String, String)) {
        let Ok(server) = Server::parse(&server_url(&url)) else {
            self.pdm.join.refused = Some(refused_of(
                &words::url_is_not_a_servers_address(&url),
                RefusedKind::Other,
            ));
            return;
        };
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        self.pdm.join.asking = true;
        log::debug!("{}: asking who an invitation is for", cad_brand::PDM);
        let asked = (url.clone(), code.clone());
        w.spawn_any(move |_| {
            async move {
                let r = http::join_peek(&server, &JoinCode { code }).await;
                Box::new(move |s: &mut AppState| {
                    let j = &mut s.pdm.join;
                    if j.taken.as_ref() != Some(&asked) {
                        return;
                    }
                    j.asking = false;
                    match r {
                        Ok(who) => j.invited = Some(who),
                        Err(crate::pdm_link::Error::Offline(_)) => {
                            j.refused = Some(unreachable(&url));
                        }
                        // spent, replaced or past its time
                        Err(e) if e.code() == Some(ErrorCode::Unauthorised) => {
                            let words = say(&e);
                            let kind = if words.contains("expired") {
                                RefusedKind::Expired
                            } else {
                                RefusedKind::Used
                            };
                            j.refused = Some(refused_of(&words, kind));
                        }
                        // too many wrong codes on this server lately: said
                        // as the server says it, with when to try again
                        Err(e) if e.code() == Some(ErrorCode::TooMany) => {
                            j.refused = Some(refused_of(&say(&e), RefusedKind::Other));
                        }
                        // an older server knows no peek: Join still works
                        Err(_) => {
                            j.invited = Some(InvitedAs {
                                org: String::new(),
                                name: String::new(),
                                email: String::new(),
                                role: None,
                                project: None,
                                projects: 0,
                            })
                        }
                    }
                }) as Apply
            }
            .boxed()
        });
    }

    /// Why Join waits, while it does: a password chosen, and typed again
    /// the same. Its button is greyed, saying this, until then.
    pub(crate) fn join_refused(&self) -> Option<cad_words::Text> {
        let password = self.pdm.view.text(PASSWORD);
        if password.chars().count() < 8 {
            return Some(words::CHOOSE_A_PASSWORD_OF_AT_LEAST.into());
        }
        if password != self.pdm.view.text(CONFIRM) {
            return Some(words::TYPE_THE_SAME_PASSWORD_IN_BOTH.into());
        }
        None
    }

    /// Why Sign In waits, while it does: the server's address (the
    /// dialog's; the Imbrex tab's page signs in to the server this computer
    /// knows), an email (the tab's may be the one remembered) and a
    /// password. Its button is greyed, saying this, until then.
    pub(crate) fn sign_in_refused(&self, dialog: bool) -> Option<cad_words::Msg> {
        let v = &self.pdm.view;
        if dialog && v.text(SERVER).trim().is_empty() {
            return Some(words::TYPE_THE_SERVERS_ADDRESS);
        }
        let remembered = !dialog && !self.pdm.email.trim().is_empty();
        if v.text(EMAIL).trim().is_empty() && !remembered {
            return Some(words::TYPE_YOUR_EMAIL);
        }
        if v.text(SIGN_IN_PASSWORD).is_empty() {
            return Some(words::TYPE_YOUR_PASSWORD);
        }
        None
    }

    fn pdm_join_go(&mut self) -> Result<(), cad_words::Text> {
        if self.pdm.join.joining {
            return Ok(());
        }
        self.pdm_commit_field();
        let refused = self.join_refused();
        let password = self.pdm.view.text(PASSWORD).to_owned();
        let device = self.pdm_join_device();
        let j = &mut self.pdm.join;
        let Some((url, code)) = j.taken.clone() else {
            j.error = Some(words::PASTE_THE_LINK_YOU_WERE_SENT.into());
            return Ok(());
        };
        if let Some(why) = refused {
            j.error = Some(cad_words::app::sentence(why));
            return Ok(());
        }
        let server = Server::parse(&server_url(&url)).map_err(|e| e.text())?;
        let req = Join {
            code,
            password,
            device_name: device,
        };
        let invited = j.invited.clone();
        let email = invited
            .as_ref()
            .map(|w| w.email.clone())
            .unwrap_or_default();
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        self.pdm.join.joining = true;
        self.pdm.join.error = None;
        w.spawn_any(move |_| {
            async move {
                let r = http::join(&server, &req).await;
                Box::new(move |s: &mut AppState| {
                    s.pdm.join.joining = false;
                    match r {
                        Ok(session) => {
                            let email = if email.is_empty() {
                                session.me.user.email.clone()
                            } else {
                                email
                            };
                            let org = session.me.org.name.clone();
                            let name = session.me.user.name.clone();
                            let _ = s.pdm_setting("pdm.server", &json!(url));
                            for k in [LINK, PASSWORD, CONFIRM, DEVICE] {
                                s.pdm.view.texts.remove(k);
                            }
                            s.pdm.join = JoinForm {
                                dialog: Some(JoinStep::Done {
                                    org,
                                    name,
                                    project: invited.and_then(|i| i.project),
                                }),
                                ..JoinForm::default()
                            };
                            s.pdm.email = email.clone();
                            s.pdm_keep_session(session, email);
                            s.pdm_connect();
                            s.pdm_front_door();
                        }
                        Err(crate::pdm_link::Error::Offline(_)) => {
                            s.pdm.join.refused = Some(unreachable(&url));
                        }
                        Err(e) => {
                            s.pdm.view.texts.remove(PASSWORD);
                            s.pdm.view.texts.remove(CONFIRM);
                            s.pdm.join.error = Some(say(&e));
                        }
                    }
                }) as Apply
            }
            .boxed()
        });
        Ok(())
    }
}

impl AppState {
    /// `debug.pdm_invited {"org", "name", "email", "role", "project",
    /// "server"}`: Join opened at who an invitation is for, as if its link
    /// was pasted and the server answered, nothing asked of a server.
    pub(crate) fn harness_invited(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let s = |k: &str, d: &str| args.get(k).and_then(Value::as_str).unwrap_or(d).to_owned();
        self.pdm_join_open(JoinStep::Join)?;
        // `{"done": true}`: You're in, as a join that went through ends
        if args.get("done").and_then(Value::as_bool) == Some(true) {
            self.pdm.join.dialog = Some(JoinStep::Done {
                org: s("org", words::ACME_ENGINEERING.english()),
                name: s("name", words::NEW_PERSON.english()),
                project: Some(s("project", words::PUMPS.english())),
            });
            return Ok(());
        }
        let server = s("server", "https://imbrex.acme.example");
        self.pdm
            .view
            .texts
            .insert(LINK.into(), format!("{server}/join#0123456789"));
        let j = &mut self.pdm.join;
        j.taken = Some((server, "0123456789".into()));
        j.refused = None;
        j.invited = Some(InvitedAs {
            org: s("org", words::ACME_ENGINEERING.english()),
            name: s("name", words::NEW_PERSON.english()),
            email: s("email", "new.person@acme.example"),
            role: serde_json::from_value(json!(s("role", "editor"))).ok(),
            project: Some(s("project", words::PUMPS.english())),
            projects: 1,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_reads_as_the_page_makes_it_and_as_a_system_hands_it_over() {
        let want = Some(("https://imbrex.acme.example".to_owned(), "AB12".to_owned()));
        let asked = "server=https%3A%2F%2Fimbrex.acme.example&code=AB12";
        for link in [
            "https://imbrex.acme.example/join#AB12".to_owned(),
            format!("{APP_ID}://join?{asked}"),
            format!("{APP_ID}://join/?{asked}"),
        ] {
            assert_eq!(parse_link(&link), want, "{link}");
        }
        for link in [
            format!("{APP_ID}://join/"),
            format!("{APP_ID}://other/?{asked}"),
            format!("https://join/?{asked}"),
        ] {
            assert_eq!(parse_link(&link), None, "{link}");
        }
    }
}
