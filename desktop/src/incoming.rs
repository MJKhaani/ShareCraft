//! Incoming consent is scoped to a live manager job. Closing only defers review.
use super::*;
use sharecraft::manager::ApprovalPrompt;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Review {
    deferred: HashSet<u64>,
    current: Option<u64>,
    remember: bool,
    prior_focus: Option<FocusHandle>,
}

impl Review {
    fn select(&mut self, live: &[u64]) -> Option<u64> {
        self.deferred.retain(|id| live.contains(id));
        if !self.current.is_some_and(|id| live.contains(&id)) {
            self.current = live
                .iter()
                .copied()
                .filter(|id| !self.deferred.contains(id))
                .min();
            self.remember = false;
        }
        self.current
    }
    fn defer(&mut self, id: u64) {
        if self.current == Some(id) {
            self.deferred.insert(id);
            self.current = None;
            self.remember = false;
        }
    }
    pub(super) fn open(&mut self, id: u64) {
        self.deferred.remove(&id);
        self.current = Some(id);
        self.remember = false;
    }
    pub(super) fn reopen(&mut self) {
        self.deferred.clear();
    }
}

impl Desktop {
    fn defer_offer(&mut self, id: u64) {
        self.review.defer(id);
        self.notice = "Request pending. Open Transfers to review it before it expires.".into();
    }

    fn decide_offer(&mut self, id: u64, accept: bool, key: Option<&str>) {
        if self.review.current != Some(id) {
            return;
        }
        let remember = accept && self.review.remember;
        self.review.defer(id);
        let result = self.rt.manager.approve(id, accept);
        if result.is_ok()
            && remember
            && let Some(key) = key
        {
            let mut next = self.rt.settings.clone();
            next.lan_contacts.entry(key.to_owned()).or_insert_with(|| {
                format!("LAN device {}", key.chars().take(8).collect::<String>())
            });
            self.notice = if self.rt.save_settings(next).is_ok() {
                "Accepted and remembered. Future transfers still require approval."
            } else {
                "Accepted, but the device could not be saved."
            }
            .into();
        } else {
            self.report(
                result,
                if accept {
                    "Transfer accepted."
                } else {
                    "Transfer declined."
                },
            );
        }
    }

    pub(super) fn incoming(
        &mut self,
        jobs: &[Snapshot],
        c: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let offers: Vec<_> = jobs
            .iter()
            .filter(|s| !s.outgoing && s.phase == Phase::AwaitingApproval)
            .filter_map(|s| self.rt.manager.approval_prompt(s.id).map(|p| (s, p)))
            .collect();
        let ids: Vec<_> = offers.iter().map(|(s, _)| s.id).collect();
        let Some(id) = self.review.select(&ids) else {
            if let Some(previous) = self.review.prior_focus.take()
                && self.review_focus.is_focused(window)
            {
                window.focus(&previous);
            }
            return None;
        };
        let (job, prompt) = offers.into_iter().find(|(s, _)| s.id == id)?;
        if !self.review_focus.is_focused(window) {
            self.review.prior_focus = window.focused(cx);
            self.ime.cancel();
            window.focus(&self.review_focus);
        }
        Some(self.offer_dialog(job, prompt, c, cx))
    }

    fn offer_dialog(
        &self,
        job: &Snapshot,
        prompt: ApprovalPrompt,
        c: Colors,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let id = job.id;
        let key = job.peer_id.as_deref();
        let peer = self.peers.iter().find(|p| Some(p.key.as_str()) == key);
        let known = key.and_then(|k| {
            self.rt
                .settings
                .trusted_devices
                .get(k)
                .or_else(|| self.rt.settings.lan_contacts.get(k))
        });
        let sender = known
            .or_else(|| peer.map(|p| &p.name))
            .map(|name| {
                name.chars()
                    .filter(|ch| !ch.is_control())
                    .take(60)
                    .collect::<String>()
            })
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if job.verified {
                    "A verified device".into()
                } else {
                    "A nearby device".into()
                }
            });
        let short_key = key.unwrap_or_default().chars().take(12).collect::<String>();
        let detail = match peer {
            Some(p) => format!("{} · Key {short_key}", p.address),
            None => format!("Device key {short_key}"),
        };
        let (heading, summary, accept) = match prompt.files.as_ref() {
            Some(files) => (
                "Incoming files",
                format!(
                    "{sender} wants to send {} {}",
                    files.len(),
                    if files.len() == 1 { "file" } else { "files" }
                ),
                format!("Accept {}", rates::bytes(job.total)),
            ),
            None => (
                "Incoming text",
                format!("{sender} wants to send text"),
                "Accept".into(),
            ),
        };
        let mut body = panel(c)
            .w_full()
            .max_w(px(500.))
            .max_h(gpui::relative(0.94))
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Icon::Download.draw(c.focus, 26.))
                    .child(title(heading))
                    .child(div().flex_1())
                    .child(button(
                        format!("later-{id}"),
                        "Later",
                        c,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.defer_offer(id);
                            cx.notify();
                        }),
                    )),
            )
            .child(summary)
            .child(subtitle(detail, c));
        let mut detail = div()
            .id(SharedString::from(format!("offer-scroll-{id}")))
            .min_h_0()
            .overflow_y_scroll();
        if let Some(files) = prompt.files.as_ref() {
            detail = detail.child(self.offer_review(id, files, c, cx));
        } else {
            detail = detail.child(subtitle(job.description.clone(), c));
        }
        body = body.child(detail);
        let remember_key = job
            .peer_id
            .clone()
            .filter(|_| !job.verified && known.is_none());
        if remember_key.is_some() {
            body = body
                .child(widgets::checkbox(
                    format!("remember-offer-{id}"),
                    "Remember this device",
                    c,
                    self.review.remember,
                    cx.listener(move |this, _, _, cx| {
                        if this.review.current == Some(id) {
                            this.review.remember = !this.review.remember;
                            cx.notify();
                        }
                    }),
                ))
                .child(subtitle("You’ll still approve each transfer.", c));
        }
        let seconds = prompt.remaining.as_millis().div_ceil(1000);
        body = body.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .items_center()
                .border_t_1()
                .border_color(rgb(c.border))
                .pt_3()
                .child(subtitle(format!("Expires in {seconds}s"), c))
                .child(div().flex_1())
                .child(button(
                    format!("decline-{id}"),
                    "Decline",
                    c,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.decide_offer(id, false, None);
                        cx.notify();
                    }),
                ))
                .child(button(
                    format!("accept-{id}"),
                    accept,
                    c,
                    true,
                    cx.listener(move |this, _, _, cx| {
                        this.decide_offer(id, true, remember_key.as_deref());
                        cx.notify();
                    }),
                )),
        );
        div()
            .id("offer-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .track_focus(&self.review_focus)
            .bg(gpui::rgba(c.scrim))
            .flex()
            .items_center()
            .justify_center()
            .p_3()
            .child(body)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.defer_offer(id);
                    cx.notify();
                }
                cx.stop_propagation();
            }))
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_tracks_only_live_jobs() {
        let mut q = Review::default();
        assert_eq!(q.select(&[4, 2]), Some(2));
        q.remember = true;
        assert_eq!(q.select(&[1, 2, 4]), Some(2));
        assert!(q.remember);
        q.defer(2);
        assert_eq!(q.select(&[2, 4]), Some(4));
        assert!(!q.remember);
        q.defer(4);
        assert_eq!(q.select(&[2, 4]), None);
        q.reopen();
        assert_eq!(q.select(&[2, 4]), Some(2));
        q.remember = true;
        assert_eq!(q.select(&[4]), Some(4));
        assert!(!q.remember);
        assert_eq!(q.select(&[]), None);
    }
}
