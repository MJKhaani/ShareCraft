//! Local deterministic device marker; not a cryptographic fingerprint.
pub fn pattern(public_key:&str)->([bool;25],usize){
    let mut hash=0xcbf29ce484222325u64;
    for byte in public_key.bytes(){hash^=u64::from(byte);hash=hash.wrapping_mul(0x100000001b3);}
    let mut cells=[false;25];
    for y in 0..5{for x in 0..3{
        let on=(hash>>(y*3+x))&1!=0;cells[y*5+x]=on;cells[y*5+4-x]=on;
    }}
    cells[12]=true;
    (cells,((hash>>20)%6) as usize)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn deterministic_mirrored_marker(){
        let (cells,color)=pattern("public-key-a");assert_eq!((cells,color),pattern("public-key-a"));
        assert_ne!((cells,color),pattern("public-key-b"));assert!(color<6);
        for y in 0..5{for x in 0..5{assert_eq!(cells[y*5+x],cells[y*5+4-x]);}}
    }
}
