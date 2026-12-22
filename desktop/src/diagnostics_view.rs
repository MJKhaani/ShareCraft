use super::*;

impl Desktop {
    pub(super) fn platform_checks(&self) -> Vec<String> {
        let login = self
            .integration
            .rows
            .iter()
            .find(|r| r.kind == integration::Kind::Login)
            .map_or("Not checked", |r| r.state.label());
        let keychain = if !self.rt.persistent_identity || self.rt.unlock_credential_slot.is_none() {
            "Unavailable for this identity"
        } else {
            self.credential_status.unwrap_or("Not checked")
        };
        vec![
            self.rt.discovery_check(),
            format!("Launch at login · {login}"),
            format!("File picker · {}", self.picker_status.unwrap_or("Not checked")),
            format!("Keychain · {keychain}"),
            format!(
                "Firewall · Not tested. Check incoming TCP port {} and LAN discovery permissions.",
                self.rt.listen.port()
            ),
        ]
    }
    pub(super) fn test_picker(&mut self, cx: &mut Context<Self>) {
        if self.opening_picker {
            return;
        }
        self.opening_picker = true;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Test picker only. No files will be staged.".into()),
        });
        cx.spawn(async move |view, cx| {
            let status = match picker.await {
                Ok(Ok(_)) => "Dialog returned successfully",
                _ => "Unavailable. Check desktop file-dialog support.",
            };
            let _ = view.update(cx, |this, cx| {
                this.opening_picker = false;
                this.picker_status = Some(status);
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn copy_diagnostics(&mut self, cx: &mut Context<Self>) {
        let status = self.tray_status();
        let report = format!(
            "ShareCraft {} ({}) · {} {}\nLevel {:?} · native {}\n{}\nReceiver {} · {} · tray {}\n{} · {} held · {} free slots\n{}",
            updates::VERSION,
            env!("SHARECRAFT_REVISION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.rt.settings.log_level,
            self.rt.settings.native_logging,
            diagnostics::status(),
            self.rt.receiver_running(),
            self.rt.sidebar_status().0,
            self.tray_ready,
            status.label(),
            self.send_queue.held_count(),
            self.rt.manager.available_slots(),
            self.health_results
                .iter()
                .chain(self.platform_checks().iter())
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
        let worker = cx.background_executor().spawn(async move {
            diagnostics::flush();
            diagnostics::tail()
        });
        cx.spawn(async move |view, cx| {
            let tail = worker.await;
            let _ = view.update(cx, |this, cx| {
                let log = tail.unwrap_or_else(|e| format!("Log unavailable ({})", e.kind()));
                cx.write_to_clipboard(ClipboardItem::new_string(format!("{report}\n{log}")));
                this.notice = "Diagnostic report copied.".into();
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn check_health(&mut self, cx: &mut Context<Self>) {
        if self.health_busy {
            return;
        }
        let root = self.rt.root.clone();
        let dir = self.rt.settings_path.clone();
        if !self.integration.busy() {
            self.integration.request(None);
        }
        self.health_busy = true;
        self.health_results.clear();
        let worker = cx
            .background_executor()
            .spawn(async move { health::run(&root, &dir) });
        cx.spawn(async move |view, cx| {
            let lines = worker.await;
            let _ = view.update(cx, |this, cx| {
                this.health_results = lines;
                this.health_busy = false;
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn diagnostics(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let settings = &self.rt.settings;
        let mut levels = widgets::segments(c).flex_wrap();
        for level in diagnostics::Level::ALL {
            use diagnostics::Level;
            let (id, icon) = match level {
                Level::Off => ("log-Off", Icon::Power),
                Level::Error => ("log-Error", Icon::Error),
                Level::Warn => ("log-Warn", Icon::Warning),
                Level::Info => ("log-Info", Icon::Info),
                Level::Debug => ("log-Debug", Icon::Bug),
                Level::Trace => ("log-Trace", Icon::Pulse),
            };
            levels = levels.child(widgets::segment(
                id,
                icon,
                level.label(),
                c,
                settings.log_level == level,
                cx.listener(move |this, _, _, cx| {
                    let mut next = this.rt.settings.clone();
                    next.log_level = level;
                    this.save(next);
                    cx.notify();
                }),
            ));
        }
        let mut checks = div().flex().flex_wrap().gap_2().child(button(
            "probe-picker",
            "Test file picker",
            c,
            false,
            cx.listener(|this, _, _, cx| this.test_picker(cx)),
        ));
        if self.rt.persistent_identity && self.rt.unlock_credential_slot.is_some() {
            checks = checks.child(button(
                "probe-keychain",
                "Check saved credential",
                c,
                false,
                cx.listener(|this, _, _, cx| this.check_unlock_credential(cx)),
            ));
        }
        let mut logging = panel(c)
            .child(heading(Icon::Sliders, "Logging", c))
            .child(levels)
            .child(switch(
                "native-logging",
                platform_log::NAME,
                c,
                settings.native_logging,
                cx.listener(|this, _, _, cx| {
                    let mut next = this.rt.settings.clone();
                    next.native_logging = !next.native_logging;
                    this.save(next);
                    cx.notify();
                }),
            ))
            .child(subtitle(
                "Off stops both outputs. Debug adds transfer stages. Trace adds scan and settings events.",
                c,
            ))
            .child(subtitle(diagnostics::status(), c));
        if let Ok(dir) = diagnostics::directory() {
            logging = logging.child(subtitle(display_path(&dir), c)).child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(button(
                        "show-logs",
                        "Show logs",
                        c,
                        false,
                        cx.listener(move |_, _, _, cx| {
                            cx.reveal_path(&dir.join("desktop.log"));
                        }),
                    ))
                    .child(button(
                        "log-test",
                        "Write test event",
                        c,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.notice = if this.rt.settings.log_level >= diagnostics::Level::Info {
                                diagnostics::record(Event::LogTest);
                                "Info event queued. Use Show logs to check desktop.log."
                            } else {
                                "Choose Info or higher for a test event."
                            }
                            .into();
                            cx.notify();
                        }),
                    )),
            );
        }
        div().flex().flex_col().gap_3().child(title("Diagnostics"))
            .child(panel(c).child(format!("ShareCraft Desktop {} · {} {}",updates::VERSION,std::env::consts::OS,std::env::consts::ARCH))
                .child(subtitle(format!("TCP listener: {} · {}",self.rt.listen,if self.rt.receiver_running(){"Running"}else{"Stopped"}),c))
                .child(button("pause-resume-receiver",if self.rt.receiver_running(){"Pause LAN receiver"}else{"Resume LAN receiver"},c,false,cx.listener(|this,_,_,cx|{
                    if this.rt.receiver_running(){this.rt.pause_receiver();this.notice="LAN receiver and discovery paused. Existing transfers and remote signaling are unchanged.".into();}
                    else{let result=this.rt.resume_receiver();this.report(result,"LAN receiver resumed.");}
                    cx.notify();
                })))
                .child(subtitle(if self.rt.discovery_status=="Hidden; direct IP works"{"Hidden on LAN".into()}else{self.rt.discovery_status.clone()},c).truncate())
                .child(subtitle(if self.tray_ready{"Tray registered (visibility depends on the desktop shell)"}else{"Native tray unavailable"},c))
                .child(subtitle(self.notifier.label(),c))
                .child(subtitle(if self.rt.persistent_identity{"Password-encrypted persistent identity"}else{"Ephemeral identity; select persistent identity on a future launch"},c))
                .child(button("copy-id","Copy own public key",c,false,cx.listener(|this,_,_,cx|{cx.write_to_clipboard(ClipboardItem::new_string(this.rt.manager.public_id()));this.notice="Public key copied.".into();cx.notify();}))))
            .child(panel(c).child(div().flex().items_center().justify_between().child(heading(Icon::Network,"Local checks",c))
                .child(button("run-checks",if self.health_busy{"Checking…"}else{"Run checks"},c,false,cx.listener(|this,_,_,cx|{this.check_health(cx);}))))
                .child(subtitle("Tests local networking and temporary file writes. Other devices and firewall rules are not tested.",c))
                .children(self.health_results.iter().map(|line|subtitle(line.clone(),c)))
                .children(self.platform_checks().into_iter().map(|line|subtitle(line,c)))
                .child(checks))
            .child(logging)
            .child(panel(c).child("Local data")
                .child(subtitle(format!("Current receive root: {}",display_path(&self.rt.root)),c))
                .child(subtitle(format!("Settings: {}",display_path(&self.rt.settings_path)),c)))
            .child(self.recovery_panel(c,cx))
            .child(panel(c).child("Redacted diagnostic log")
                .child(subtitle("Last 100 recognized event records; excludes file names, text, keys and verification codes.",c))
                .child(button("copy-log","Copy diagnostic report",c,false,cx.listener(|this,_,_,cx|this.copy_diagnostics(cx)))))
    }
}
