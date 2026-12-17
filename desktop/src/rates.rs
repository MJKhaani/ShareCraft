//! In-memory transfer rate estimates; no protocol changes or persisted telemetry.
use sharecraft::manager::{Phase,Snapshot};
use std::{collections::{HashMap,VecDeque},time::{Duration,Instant}};
const WINDOW:Duration=Duration::from_secs(3);
const STALE:Duration=Duration::from_secs(3);
const MIN_SAMPLE:Duration=Duration::from_millis(500);
const MAX_SAMPLES:usize=32;
struct Series{total:u64,samples:VecDeque<(Instant,u64)>,last_change:Instant}
#[derive(Default)]
pub struct Rates{jobs:HashMap<u64,Series>}
impl Rates{
    pub fn update(&mut self,jobs:&[Snapshot],now:Instant){
        self.jobs.retain(|id,_|jobs.iter().any(|j|j.id==*id&&j.phase==Phase::Transferring&&j.total>0&&j.done<=j.total));
        for job in jobs.iter().filter(|j|j.phase==Phase::Transferring&&j.total>0&&j.done<=j.total){
            let series=self.jobs.entry(job.id).or_insert_with(||Series{total:job.total,samples:VecDeque::new(),last_change:now});
            if series.total!=job.total||series.samples.back().is_some_and(|(t,done)|*t>now||*done>job.done){
                *series=Series{total:job.total,samples:VecDeque::new(),last_change:now};
            }
            if series.samples.back().is_none_or(|(_,done)|*done!=job.done){series.last_change=now;}
            if series.samples.back().is_some_and(|(t,_)|*t==now){series.samples.pop_back();}
            series.samples.push_back((now,job.done));
            while series.samples.len()>MAX_SAMPLES||series.samples.front().is_some_and(|(t,_)|now.saturating_duration_since(*t)>WINDOW){
                series.samples.pop_front();
            }
        }
    }
    pub fn estimate(&self,id:u64,now:Instant)->Option<(f64,Duration)>{
        let series=self.jobs.get(&id)?;
        if now.saturating_duration_since(series.last_change)>=STALE{return None;}
        let (first,start)=*series.samples.front()?;
        let (last,done)=*series.samples.back()?;
        let elapsed=last.checked_duration_since(first)?;
        if elapsed<MIN_SAMPLE||done<=start||done>=series.total||now.saturating_duration_since(last)>=STALE{return None;}
        let rate=(done-start) as f64/elapsed.as_secs_f64();
        let seconds=(series.total-done) as f64/rate;
        // Extremely long or invalid estimates are not useful.
        if !rate.is_finite()||rate<=0.0||!seconds.is_finite()||seconds>7.0*86400.0{return None;}
        Some((rate,Duration::from_secs_f64(seconds)))
    }
}
pub fn bytes(value:u64)->String{
    const UNITS:[&str;4]=["B","KiB","MiB","GiB"];
    let mut n=value as f64;let mut unit=0;
    while n>=1024.0&&unit<UNITS.len()-1{n/=1024.0;unit+=1;}
    if unit==0{format!("{value} B")}else{format!("{n:.1} {}",UNITS[unit])}
}
pub fn eta(value:Duration)->String{
    let sec=value.as_secs().max(1);
    if sec>=3600{format!("{}h {}m",sec/3600,(sec%3600)/60)}
    else if sec>=60{format!("{}m {}s",sec/60,sec%60)}
    else{format!("{sec}s")}
}
#[cfg(test)]
mod tests{
    use super::*;
    fn job(done:u64,phase:Phase)->Snapshot{
        Snapshot{id:1,outgoing:true,phase,verified:true,verification_code:None,peer_id:None,description:String::new(),done,total:1000,result:None}
    }
    #[test]fn rate_eta_and_stall(){
        let mut rates=Rates::default();let t=Instant::now();
        rates.update(&[job(0,Phase::Transferring)],t);assert!(rates.estimate(1,t).is_none());
        let later=t+Duration::from_secs(1);rates.update(&[job(200,Phase::Transferring)],later);
        let (rate,eta)=rates.estimate(1,later).unwrap();assert_eq!(rate,200.0);assert_eq!(eta,Duration::from_secs(4));
        let stale=later+STALE;rates.update(&[job(200,Phase::Transferring)],stale);assert!(rates.estimate(1,stale).is_none());
        rates.update(&[job(1000,Phase::Completed)],stale);assert!(rates.jobs.is_empty());
    }
    #[test]fn phases_and_regression_reset(){
        let mut rates=Rates::default();let t=Instant::now();
        rates.update(&[job(50,Phase::AwaitingApproval)],t);assert!(rates.jobs.is_empty());
        rates.update(&[job(500,Phase::Transferring)],t);
        let next=t+Duration::from_secs(1);rates.update(&[job(100,Phase::Transferring)],next);
        assert!(rates.estimate(1,next).is_none());
        rates.update(&[],next);assert!(rates.jobs.is_empty());
    }
    #[test]fn units(){assert_eq!(bytes(1024),"1.0 KiB");assert_eq!(eta(Duration::from_secs(65)),"1m 5s");}
}
