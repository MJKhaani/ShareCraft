//! Only the desktop status banner expires. Pending offers, wizard validation
//! and the notification diagnostics panel have independent state.
use std::time::{Duration, Instant};

const LIFETIME: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct NoticeTimer(Option<(String, Instant)>);
impl NoticeTimer {
    pub fn update(&mut self, message: &mut String, now: Instant) {
        if message.is_empty() {
            self.0 = None;
            return;
        }
        match &self.0 {
            Some((current, deadline)) if current == message => {
                if now >= *deadline {
                    message.clear();
                    self.0 = None;
                }
            }
            _ => self.0 = Some((message.clone(), now + LIFETIME)),
        }
    }
}

#[test]
fn replacements_and_manual_dismissals_get_a_fresh_deadline() {
    let start = Instant::now();
    let mut timer = NoticeTimer::default();
    let mut message = String::from("Saved");
    timer.update(&mut message, start);
    timer.update(&mut message, start + Duration::from_secs(2));
    assert_eq!(message, "Saved");
    message = "Sent".into();
    timer.update(&mut message, start + Duration::from_secs(2));
    timer.update(&mut message, start + LIFETIME);
    assert_eq!(message, "Sent");
    message.clear();
    timer.update(&mut message, start + LIFETIME);
    message = "Sent".into();
    timer.update(&mut message, start + LIFETIME);
    timer.update(&mut message, start + Duration::from_secs(5));
    assert_eq!(message, "Sent");
    timer.update(&mut message, start + LIFETIME * 2);
    assert!(message.is_empty());
}
