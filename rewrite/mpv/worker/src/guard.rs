//! Backend policy only. No presentation/frame/scanout observations are inferred.
pub const POLL_MS:u64=300;
pub const TRANSIENT_MS:u64=1500;
pub const HIGH_OPTIONS:[(&str,&str);8]=[
 ("options/framedrop","no"),("options/interpolation","no"),("options/scale","spline36"),
 ("options/cscale","spline36"),("options/dscale","mitchell"),("options/dither-depth","auto"),
 ("options/d3d11va-zero-copy","no"),("options/keepaspect","no"),
];
pub struct Observation {
 pub vo_configured:Option<bool>,pub hwdec:Option<String>,pub current_vo:Option<String>,
 pub options:Vec<Option<String>>,pub loop_file_inf:bool,pub loop_transition:bool,
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum Verdict { Healthy,Transient,Failed(u64) }
impl Verdict{pub fn status(self)->u64{match self{Self::Healthy=>1,Self::Transient=>2,Self::Failed(_)=>3}}pub fn code(self)->u64{if let Self::Failed(code)=self{code}else{0}}}
#[derive(Default)]
pub struct Guard {pub checks:u64,pub last_tick:u64,transient_since:Option<u64>,failure:Option<u64>}
impl Guard{
 pub fn observe(&mut self,now:u64,o:&Observation)->Verdict{
  self.checks+=1;
  let decision=if let Some(code)=self.failure{Verdict::Failed(code)}else if self.checks>1&&now<self.last_tick{Verdict::Failed(104)}else{self.decide(now,o)};
  self.last_tick=now;
  if let Verdict::Failed(code)=decision{self.failure=Some(code)}
  decision
 }
 fn decide(&mut self,now:u64,o:&Observation)->Verdict{
  if o.options.len()!=HIGH_OPTIONS.len(){return Verdict::Failed(200)}
  for(i,((_,expected),actual))in HIGH_OPTIONS.iter().zip(&o.options).enumerate(){
   if actual.as_deref()!=Some(*expected){return Verdict::Failed(201+i as u64)}
  }
  // Explicitly wrong backend always fails, even inside a loop transient.
  if o.hwdec.as_deref().is_some_and(|v|v!="d3d11va"){return Verdict::Failed(101)}
  if o.current_vo.as_deref().is_some_and(|v|v!="gpu-next"){return Verdict::Failed(102)}
  match o.vo_configured{
   Some(true)=>{
    if o.hwdec.is_none()||o.current_vo.is_none(){return Verdict::Failed(103)}
    self.transient_since=None;Verdict::Healthy
   },
   Some(false)=>{
    if !o.loop_file_inf{return Verdict::Failed(105)}
    let since=if let Some(value)=self.transient_since{value}else if o.loop_transition{self.transient_since=Some(now);now}else{return Verdict::Failed(106)};
    if now.saturating_sub(since)>=TRANSIENT_MS{Verdict::Failed(107)}else{Verdict::Transient}
   },
   None=>Verdict::Failed(108),
  }
 }
}
#[cfg(test)]mod tests{
 use super::*;
 fn healthy()->Observation{Observation{vo_configured:Some(true),hwdec:Some("d3d11va".into()),current_vo:Some("gpu-next".into()),options:HIGH_OPTIONS.iter().map(|(_,v)|Some((*v).into())).collect(),loop_file_inf:true,loop_transition:false}}
 #[test]fn repeated_healthy_checks_include_paused_without_exemption(){let mut g=Guard::default();for t in[0,300,600,900]{assert_eq!(g.observe(t,&healthy()),Verdict::Healthy)}assert_eq!((g.checks,g.last_tick),(4,900));}
 #[test]fn every_high_option_mismatch_and_missing_value_fails(){for i in 0..HIGH_OPTIONS.len(){for value in[None,Some("unexpected".into())]{let mut o=healthy();o.options[i]=value;assert_eq!(Guard::default().observe(0,&o),Verdict::Failed(201+i as u64));}}}
 #[test]fn software_fallback_fails_even_during_proven_loop_transient(){let mut o=healthy();o.vo_configured=Some(false);o.loop_transition=true;o.hwdec=Some("no".into());assert_eq!(Guard::default().observe(0,&o),Verdict::Failed(101));}
 #[test]fn wrong_vo_fails_immediately(){let mut o=healthy();o.current_vo=Some("gpu".into());assert_eq!(Guard::default().observe(0,&o),Verdict::Failed(102));}
 #[test]fn missing_backend_on_configured_vo_is_not_healthy(){let mut o=healthy();o.hwdec=None;assert_eq!(Guard::default().observe(0,&o),Verdict::Failed(103));}
 #[test]fn unknown_vo_configured_is_not_treated_as_loop(){let mut o=healthy();o.vo_configured=None;o.loop_transition=true;assert_eq!(Guard::default().observe(0,&o),Verdict::Failed(108));}
 #[test]fn unconfigured_requires_explicit_loop_evidence(){let mut o=healthy();o.vo_configured=Some(false);assert_eq!(Guard::default().observe(0,&o),Verdict::Failed(106));o.loop_transition=true;o.loop_file_inf=false;assert_eq!(Guard::default().observe(0,&o),Verdict::Failed(105));}
 #[test]fn bounded_loop_transient_allows_temporarily_missing_backend(){let mut o=healthy();o.vo_configured=Some(false);o.loop_transition=true;o.hwdec=None;o.current_vo=None;let mut g=Guard::default();assert_eq!(g.observe(1000,&o),Verdict::Transient);o.loop_transition=false;assert_eq!(g.observe(2499,&o),Verdict::Transient);assert_eq!(g.observe(2500,&o),Verdict::Failed(107));}
 #[test]fn repeated_loop_evidence_does_not_extend_deadline(){let mut o=healthy();o.vo_configured=Some(false);o.loop_transition=true;let mut g=Guard::default();assert_eq!(g.observe(0,&o),Verdict::Transient);assert_eq!(g.observe(1000,&o),Verdict::Transient);assert_eq!(g.observe(1500,&o),Verdict::Failed(107));}
 #[test]fn healthy_recovery_resets_only_transient_deadline(){let mut o=healthy();o.vo_configured=Some(false);o.loop_transition=true;let mut g=Guard::default();assert_eq!(g.observe(0,&o),Verdict::Transient);assert_eq!(g.observe(500,&healthy()),Verdict::Healthy);assert_eq!(g.observe(2000,&o),Verdict::Transient);}
 #[test]fn high_policy_remains_enforced_during_transient(){let mut o=healthy();o.vo_configured=Some(false);o.loop_transition=true;o.options[0]=Some("vo".into());assert_eq!(Guard::default().observe(0,&o),Verdict::Failed(201));}
 #[test]fn failure_is_latched_and_telemetry_is_unambiguous(){let mut g=Guard::default();let mut o=healthy();o.current_vo=None;let fail=g.observe(0,&o);assert_eq!((fail.status(),fail.code()),(3,103));assert_eq!(g.observe(300,&healthy()),fail);assert_eq!((Verdict::Healthy.status(),Verdict::Healthy.code()),(1,0));assert_eq!((Verdict::Transient.status(),Verdict::Transient.code()),(2,0));}
 #[test]fn backwards_clock_is_not_a_timeout_reset(){let mut g=Guard::default();assert_eq!(g.observe(1000,&healthy()),Verdict::Healthy);assert_eq!(g.observe(999,&healthy()),Verdict::Failed(104));}
}
