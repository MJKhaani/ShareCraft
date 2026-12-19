//! Bounded byte-stream adapter for a reliable, ordered binary message channel.
//! No ICE/DTLS/SCTP engine here. The engine must implement BinaryChannel,
//! enforce the absolute deadline and wake on closure/cancellation.
use std::{io::{self,Read,Write},time::{Duration,Instant}};
pub const MAX_PACKET:usize=16*1024;
pub trait BinaryChannel{
    /// Send exactly one complete binary message or fail. No partial success.
    fn send_binary(&mut self,packet:&[u8],until:Instant)->io::Result<()>;
    /// Return one complete binary message, or None on orderly closure.
    /// Implementations must bound the allocation before accepting a message.
    fn receive_binary(&mut self,limit:usize,until:Instant)->io::Result<Option<Vec<u8>>>;
    fn flush_binary(&mut self,_until:Instant)->io::Result<()>{Ok(())}
}
pub struct Stream<C>{
    channel:C,
    buffer:Vec<u8>,
    offset:usize,
    failed:bool,
    eof:bool,
    until:Instant,
    idle:Duration,
    cancel:Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}
impl<C:BinaryChannel> Stream<C>{
    pub fn new(channel:C,lifetime:Duration,idle:Duration)->io::Result<Self>{
        if lifetime.is_zero()||lifetime>Duration::from_secs(3600)||idle.is_zero()||idle>Duration::from_secs(120){
            return Err(io::Error::new(io::ErrorKind::InvalidInput,"invalid channel deadlines"));
        }
        Ok(Self{channel,buffer:Vec::new(),offset:0,failed:false,eof:false,until:Instant::now()+lifetime,idle,cancel:None})
    }
    pub fn with_cancel(mut self,flag:std::sync::Arc<std::sync::atomic::AtomicBool>)->Self{self.cancel=Some(flag);self}
    fn deadline(&mut self)->io::Result<Instant>{
        if self.cancel.as_ref().is_some_and(|c|c.load(std::sync::atomic::Ordering::Acquire)){self.failed=true;return Err(io::ErrorKind::ConnectionAborted.into());}
        if self.failed{return Err(io::Error::new(io::ErrorKind::BrokenPipe,"data channel failed"));}
        let now=Instant::now();
        if now>=self.until{
            self.failed=true;return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(self.until.min(now+self.idle))
    }
}
impl<C:BinaryChannel> Read for Stream<C>{
    fn read(&mut self,out:&mut [u8])->io::Result<usize>{
        if out.is_empty(){return Ok(0);}
        if self.eof{return Ok(0);}
        let deadline=self.deadline()?;
        if self.offset==self.buffer.len(){
            let result=self.channel.receive_binary(MAX_PACKET,deadline);
            if Instant::now()>=deadline{self.failed=true;return Err(io::ErrorKind::TimedOut.into());}
            match result{
                Ok(Some(packet)) if !packet.is_empty()&&packet.len()<=MAX_PACKET=>{
                    self.buffer=packet;self.offset=0;
                }
                Ok(None)=>{self.eof=true;return Ok(0);}
                Ok(Some(_))=>{self.failed=true;return Err(io::Error::new(io::ErrorKind::InvalidData,"invalid binary channel packet"));}
                Err(e)=>{self.failed=true;return Err(e);}
            }
        }
        let count=out.len().min(self.buffer.len()-self.offset);
        out[..count].copy_from_slice(&self.buffer[self.offset..self.offset+count]);self.offset+=count;
        Ok(count)
    }
}
impl<C:BinaryChannel> Write for Stream<C>{
    fn write(&mut self,data:&[u8])->io::Result<usize>{
        if data.is_empty(){return Ok(0);}
        let deadline=self.deadline()?;
        if self.eof{return Err(io::ErrorKind::BrokenPipe.into());}
        let count=data.len().min(MAX_PACKET);
        let result=self.channel.send_binary(&data[..count],deadline);
        if Instant::now()>=deadline{self.failed=true;return Err(io::ErrorKind::TimedOut.into());}
        match result{
            Ok(())=>Ok(count),
            Err(e)=>{self.failed=true;Err(e)}
        }
    }
    fn flush(&mut self)->io::Result<()>{
        let deadline=self.deadline()?;
        let result=self.channel.flush_binary(deadline);
        if Instant::now()>=deadline{self.failed=true;return Err(io::ErrorKind::TimedOut.into());}
        if result.is_err(){self.failed=true;}result
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    use std::sync::mpsc::{self,Receiver,SyncSender};
    struct Channel{tx:SyncSender<Vec<u8>>,rx:Receiver<Vec<u8>>}
    impl BinaryChannel for Channel{
        fn send_binary(&mut self,p:&[u8],until:Instant)->io::Result<()>{
            let mut data=p.to_vec();
            loop{
                if Instant::now()>=until{return Err(io::ErrorKind::TimedOut.into());}
                match self.tx.try_send(data){
                    Ok(())=>return Ok(()),
                    Err(mpsc::TrySendError::Full(p))=>{data=p;std::thread::sleep(Duration::from_millis(1));}
                    Err(mpsc::TrySendError::Disconnected(_))=>return Err(io::ErrorKind::BrokenPipe.into()),
                }
            }
        }
        fn receive_binary(&mut self,limit:usize,until:Instant)->io::Result<Option<Vec<u8>>>{
            match self.rx.recv_timeout(until.saturating_duration_since(Instant::now())){
                Ok(p) if p.len()<=limit=>Ok(Some(p)),
                Ok(_)=>Err(io::ErrorKind::InvalidData.into()),
                Err(mpsc::RecvTimeoutError::Timeout)=>Err(io::ErrorKind::TimedOut.into()),
                Err(mpsc::RecvTimeoutError::Disconnected)=>Ok(None),
            }
        }
    }
    fn pair()->(Channel,Channel){
        let (at,ar)=mpsc::sync_channel(4);let (bt,br)=mpsc::sync_channel(4);
        (Channel{tx:at,rx:br},Channel{tx:bt,rx:ar})
    }
    fn stream(c:Channel)->Stream<Channel>{Stream::new(c,Duration::from_secs(60),Duration::from_secs(30)).unwrap()}
    #[test]fn encrypted_session_over_message_channel(){
        let (a,b)=pair();let ak=crate::identity();let bk=crate::identity();
        let aid=crate::public_id(&ak);let bid=crate::public_id(&bk);
        let worker=std::thread::spawn(move||{
            let mut s=crate::Session::handshake(stream(b),&bk,false,Some(&aid)).unwrap();
            assert_eq!(s.receive().unwrap(),vec![42;crate::MAX_MESSAGE]);
            s.send(b"reply").unwrap();s.code
        });
        let mut s=crate::Session::handshake(stream(a),&ak,true,Some(&bid)).unwrap();
        s.send(&vec![42;crate::MAX_MESSAGE]).unwrap();
        assert_eq!(s.receive().unwrap(),b"reply");assert_eq!(s.code,worker.join().unwrap());
    }
    #[test]fn split_reads_and_eof(){
        let (a,b)=pair();a.tx.send(vec![1,2,3]).unwrap();drop(a);
        let mut s=stream(b);let mut out=[0;2];
        assert_eq!(s.read(&mut out).unwrap(),2);assert_eq!(out,[1,2]);
        assert_eq!(s.read(&mut out).unwrap(),1);assert_eq!(out[0],3);
        assert_eq!(s.read(&mut out).unwrap(),0);assert!(s.write(b"x").is_err());
    }
    #[test]fn malformed_packet_poisoning(){
        let (a,b)=pair();a.tx.send(Vec::new()).unwrap();
        let mut s=stream(b);let mut out=[0;1];
        assert_eq!(s.read(&mut out).unwrap_err().kind(),io::ErrorKind::InvalidData);
        assert_eq!(s.write(b"x").unwrap_err().kind(),io::ErrorKind::BrokenPipe);
    }
    #[test]fn deadline_and_oversize(){
        let (a,b)=pair();a.tx.send(vec![0;MAX_PACKET+1]).unwrap();
        let mut s=stream(b);assert!(s.read(&mut [0;1]).is_err());
        let (_a,b)=pair();let mut s=stream(b);s.until=Instant::now();
        assert_eq!(s.write(b"x").unwrap_err().kind(),io::ErrorKind::TimedOut);
    }
}
