//! Session-scoped signaling reconnect policy. Never retries a transfer.
use std::time::{Duration,Instant};
#[derive(Default)]
pub struct Reconnect{
    wanted:bool,
    failures:u8,
    due:Option<Instant>,
}
impl Reconnect{
    pub fn wanted(&self)->bool{self.wanted}
    pub fn enable(&mut self,now:Instant){self.wanted=true;self.failures=0;self.due=Some(now);}
    pub fn disable(&mut self){*self=Self::default();}
    pub fn connected(&mut self){self.failures=0;self.due=None;}
    pub fn handoff(&mut self){self.due=None;}
    pub fn finished(&mut self,now:Instant){if self.wanted{self.due=Some(now+Duration::from_secs(1));}}
    pub fn failed(&mut self,now:Instant){
        if !self.wanted{return;}
        self.failures=self.failures.saturating_add(1);
        // Stop after five consecutive attempts; explicit Connect resets the budget.
        if self.failures>=5{self.disable();return;}
        self.due=Some(now+Duration::from_secs(1u64<<self.failures));
    }
    pub fn retry_in(&self,now:Instant)->Option<u64>{
        if self.failures==0{return None;}
        let delay=self.due?.saturating_duration_since(now);
        Some(delay.as_secs()+u64::from(delay.subsec_nanos()>0))
    }
    pub fn take_due(&mut self,now:Instant)->bool{
        if self.wanted&&self.due.is_some_and(|due|now>=due){self.due=None;true}else{false}
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn explicit_connect_and_disconnect(){
        let now=Instant::now();let mut r=Reconnect::default();
        assert!(!r.take_due(now));r.enable(now);assert!(r.take_due(now));assert!(!r.take_due(now));
        r.connected();r.handoff();r.finished(now);assert!(!r.take_due(now));
        r.disable();assert!(!r.take_due(now+Duration::from_secs(30)));
    }
    #[test]fn bounded_backoff_and_reset(){
        let now=Instant::now();let mut r=Reconnect::default();r.enable(now);assert!(r.take_due(now));
        for i in 1..5{
            r.failed(now);assert_eq!(r.retry_in(now),Some(1<<i));assert!(!r.take_due(now+Duration::from_secs((1<<i)-1)));
            assert!(r.take_due(now+Duration::from_secs(1<<i)));
        }
        r.failed(now);assert!(!r.wanted());assert!(!r.take_due(now+Duration::from_secs(100)));
        r.enable(now);assert!(r.take_due(now));r.connected();r.failed(now);
        assert!(r.take_due(now+Duration::from_secs(2)));
    }
}
