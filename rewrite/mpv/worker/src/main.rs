// GPL-3.0-only optional worker; existing pinned Frame-video loader. Not a product backend default.
mod desktop;
mod guard;
mod we_video;
use frame_video::{MpvLibrary,MpvHandle,MpvEventKind};
use std::{path::{Path,PathBuf},sync::atomic::{AtomicU64,Ordering},time::{Duration,Instant},thread,ffi::c_void,io::{self,Read,Write}};
#[link(name="kernel32")] unsafe extern "system"{
 fn OpenEventW(a:u32,i:i32,n:*const u16)->isize;fn OpenFileMappingW(a:u32,i:i32,n:*const u16)->isize;
 fn MapViewOfFile(h:isize,a:u32,o:u32,l:u32,n:usize)->*mut c_void;fn UnmapViewOfFile(p:*const c_void)->i32;
 fn WaitForSingleObject(h:isize,m:u32)->u32;fn SetEvent(h:isize)->i32;fn ResetEvent(h:isize)->i32;fn CloseHandle(h:isize)->i32;
 fn GetTickCount64()->u64;
}
#[link(name="bcrypt")] unsafe extern "system"{
 fn BCryptOpenAlgorithmProvider(h:*mut isize,a:*const u16,i:*const u16,f:u32)->i32;
 fn BCryptCreateHash(algorithm:isize,hash:*mut isize,object:*mut u8,object_size:u32,secret:*const u8,secret_size:u32,flags:u32)->i32;
 fn BCryptHashData(hash:isize,data:*const u8,length:u32,flags:u32)->i32;
 fn BCryptFinishHash(hash:isize,output:*mut u8,length:u32,flags:u32)->i32;
 fn BCryptDestroyHash(hash:isize)->i32;
 fn BCryptCloseAlgorithmProvider(h:isize,f:u32)->i32;
}
const DLL_SHA:&str="cf0c240d16cb0c0761c700e9f1ba0a93f0722b77e2241b6521c1cd625665d069";
fn file_digest(path: &Path) -> Result<[u8; 32], String> {
    let mut file = std::fs::File::open(path).map_err(|error| format!("DLL read {error}"))?;
    let mut algorithm = 0;
    let opened = unsafe {
        BCryptOpenAlgorithmProvider(&mut algorithm, desktop::wide("SHA256").as_ptr(), std::ptr::null(), 0)
    };
    if opened < 0 {
        return Err("SHA256 provider".into());
    }
    let mut hash = 0;
    let created = unsafe {
        BCryptCreateHash(algorithm, &mut hash, std::ptr::null_mut(), 0, std::ptr::null(), 0, 0)
    };
    let result = if created < 0 {
        Err("DLL hash initialization".into())
    } else {
        let result = update_digest(&mut file, hash);
        unsafe { BCryptDestroyHash(hash); }
        result
    };
    unsafe { BCryptCloseAlgorithmProvider(algorithm, 0); }
    result
}

fn update_digest(file: &mut std::fs::File, hash: isize) -> Result<[u8; 32], String> {
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|error| format!("DLL read {error}"))?;
        if count == 0 {
            break;
        }
        if unsafe { BCryptHashData(hash, buffer.as_ptr(), count as u32, 0) } < 0 {
            return Err("DLL hash update".into());
        }
    }
    let mut digest = [0; 32];
    if unsafe { BCryptFinishHash(hash, digest.as_mut_ptr(), digest.len() as u32, 0) } < 0 {
        return Err("DLL hash finish".into());
    }
    Ok(digest)
}

fn verify_dll(path: &Path) -> Result<(), String> {
    let actual: String = file_digest(path)?.iter().map(|byte| format!("{byte:02x}")).collect();
    if actual != DLL_SHA {
        return Err("Pinned libmpv SHA mismatch".into());
    }
    Ok(())
}
struct Control {mapping:isize,events:[isize;4],view:*mut u64}
impl Control{
 fn open(base:&str)->Result<Self,String>{Self::open_marker(base,2)}
 fn open_marker(base:&str,marker:u64)->Result<Self,String>{unsafe{
  let mut c=Self{mapping:0,events:[0;4],view:std::ptr::null_mut()};
  c.mapping=OpenFileMappingW(0xf001f,0,desktop::wide(&format!("{base}.status")).as_ptr());if c.mapping==0{return Err("Shared status mapping unavailable".into())}
  c.view=MapViewOfFile(c.mapping,0xf001f,0,0,4096).cast();if c.view.is_null(){return Err("Map shared status".into())}
  for (i,suffix)in["stop","pause","ready","paused"].iter().enumerate(){c.events[i]=OpenEventW(0x100002,0,desktop::wide(&format!("{base}.{suffix}")).as_ptr());if c.events[i]==0{return Err(format!("Control event {suffix}"))}}
  c.set(0,1);c.set(17,marker);Ok(c)
 }}
 fn set(&self,i:usize,value:u64){assert!(i<512);unsafe{(&*(self.view.add(i)as *const AtomicU64)).store(value,Ordering::Release)}}
 fn get(&self,i:usize)->u64{assert!(i<512);unsafe{(&*(self.view.add(i)as *const AtomicU64)).load(Ordering::Acquire)}}
 fn signalled(&self,i:usize)->bool{unsafe{WaitForSingleObject(self.events[i],0)==0}}
 fn signal(&self,i:usize){unsafe{SetEvent(self.events[i]);}}
 fn reset(&self,i:usize){unsafe{ResetEvent(self.events[i]);}}
 #[cfg(feature="diagnostic-faults")]
 fn diagnostic_request(&self)->u64{unsafe{(&*(self.view.add(32)as *const AtomicU64)).load(Ordering::Acquire)}}
}
impl Drop for Control{fn drop(&mut self){unsafe{if !self.view.is_null(){UnmapViewOfFile(self.view.cast());}for h in self.events{if h!=0{CloseHandle(h);}}if self.mapping!=0{CloseHandle(self.mapping);}}}}
fn proxy_hns(value:f64)->Option<u64>{if value.is_finite()&&value>=0.0&&value<u64::MAX as f64/1e7{Some((value*1e7).round()as u64)}else{None}}
fn property(h:&MpvHandle,name:&str)->String{h.get_property_string(name).unwrap_or("UNKNOWN".into())}
fn guard_observation(h:&MpvHandle,clock_wrapped:bool)->guard::Observation{
 guard::Observation{
  vo_configured:h.get_property_flag("vo-configured"),hwdec:h.get_property_string("hwdec-current"),current_vo:h.get_property_string("current-vo"),
  options:guard::HIGH_OPTIONS.iter().map(|(key,_)|h.get_property_string(key)).collect(),
  loop_file_inf:h.get_property_string("options/loop-file").as_deref()==Some("inf"),
  loop_transition:clock_wrapped||h.get_property_flag("eof-reached")==Some(true)||h.get_property_flag("seeking")==Some(true),
 }
}
fn publish_guard(control:&Control,g:&guard::Guard,decision:guard::Verdict){
 control.set(27,g.checks);control.set(28,g.last_tick);control.set(29,decision.code());control.set(30,decision.status());
 if let guard::Verdict::Failed(code)=decision{
  eprintln!("backend-policy-fail-stop exit=79 reason={code} checks={} tickMs={}",g.checks,g.last_tick);
  // Process boundary retires decoder/GPU, without trusting a mismatched runtime
  // to return cleanly from mpv_terminate_destroy before the controller reacts.
  std::process::exit(79);
 }
}
fn run()->Result<(),Box<dyn std::error::Error>>{
 let args:Vec<String>=std::env::args().collect();
 match args.as_slice() {
  [_, mode, input] if mode == "we-validate" => return we_video::run(input, None),
  [_, mode, input, base] if mode == "we-desktop" => return we_video::run(input, Some(base)),
  _ => {}
 }
 if args.len()!=4||args[1]!="desktop"{return Err("Usage Feather.Mpv.exe desktop VALIDATED_SILENT_H264_SDR_MP4 BASE".into())}
 let control=Control::open(&args[3])?;
 let dll:PathBuf=std::env::current_exe()?.parent().ok_or("No executable directory")?.join("libmpv-2.dll");verify_dll(&dll)?;
 if control.signalled(0){return Ok(())}
 let library=MpvLibrary::load(Some(&dll))?;let mut desktop=desktop::Desktop::create()?;let h=library.create_handle()?;h.set_option_i64("wid",desktop.hwnd as i64)?;
 for(k,v)in[("d3d11-adapter","NVIDIA GeForce RTX 4060 Laptop GPU"),("config","no"),("load-scripts","no"),("vo","gpu-next"),("gpu-api","d3d11"),("hwdec","d3d11va"),("d3d11va-zero-copy","no"),("d3d11-flip","yes"),("hwdec-codecs","all"),("loop-file","inf"),("aid","no"),("sid","no"),("keepaspect","no"),("cache","no"),("interpolation","no"),("framedrop","no"),("scale","spline36"),("cscale","spline36"),("dscale","mitchell"),("dither-depth","auto"),("osc","no"),("osd-level","0"),("input-default-bindings","no"),("input-vo-keyboard","no"),("stop-screensaver","no"),("terminal","no")]{h.set_option_string(k,v)?;}
 h.initialize()?;h.command(&["loadfile",&args[2],"replace"])?;
 let start=Instant::now();let mut poll=Instant::now()-Duration::from_secs(1);let mut ready=false;let mut requested_pause=false;let mut polls=0u64;
 let mut backend_guard=guard::Guard::default();let mut last_guard=Instant::now();let mut previous_proxy=None;let mut loop_clock_wrapped=false;
 #[cfg(feature="diagnostic-faults")]
 let mut diagnostic_fault_applied=false;
 println!("backend=mpv-high-optional-candidate dllSHA={DLL_SHA} framecounts=NOT_OBSERVED readiness=decoder-vo-configured-timepos-proxy no_scanout_claim=1");
 loop{
  desktop.pump();if control.signalled(0){println!("stop requested; terminate owned mpv session");break}
  #[cfg(feature="diagnostic-faults")]
  if ready&&!diagnostic_fault_applied&&control.diagnostic_request()==1{
   // This changes the real libmpv option. It does not forge telemetry/verdicts.
   h.set_property_string("framedrop","vo")?;
   diagnostic_fault_applied=true;
   println!("DIAGNOSTIC_FAULT real-mpv-framedrop-policy-mutated requested=vo observed={}",property(&h,"options/framedrop"));
  }
  for event in h.drain_events_detailed(){match event{MpvEventKind::Shutdown=>return Err("mpv shutdown".into()),MpvEventKind::EndFile{reason:4,error}=>return Err(format!("mpv media error {error}").into()),_=>{}}}
  let pause=control.signalled(1);if pause!=requested_pause{h.set_property_flag("pause",pause)?;requested_pause=pause;}
  if requested_pause&&h.get_property_flag("pause")==Some(true)&&h.get_property_flag("core-idle")==Some(true){control.signal(3);control.set(13,2);}else if !requested_pause&&h.get_property_flag("pause")==Some(false){control.reset(3);control.set(13,1);}
  if poll.elapsed()>=Duration::from_millis(100){
   desktop.verify()?;poll=Instant::now();polls+=1;
   control.set(5,desktop.width as u64);control.set(6,desktop.height as u64);control.set(7,desktop.hwnd as u64);control.set(8,desktop.parent as u64);control.set(9,desktop.icon as u64);control.set(14,desktop.reattachments);control.set(23,polls);
   let width=h.get_property_i64("video-params/w").unwrap_or(0);let height=h.get_property_i64("video-params/h").unwrap_or(0);
   if width>0&&height>0{control.set(1,width as u64);control.set(2,height as u64);}
   let time=h.get_property_f64("time-pos").and_then(proxy_hns);control.set(18,u64::from(time.is_some()));if let Some(value)=time{control.set(11,value);if previous_proxy.is_some_and(|old:u64|old>value.saturating_add(1_000_000)){loop_clock_wrapped=true;}previous_proxy=Some(value);}
   let mut available=0;for(slot,key,flag)in[(24,"frame-drop-count",1),(25,"decoder-frame-drop-count",2)]{if let Some(value)=h.get_property_i64(key){control.set(slot,value.max(0)as u64);available|=flag;}}control.set(26,available);
   if !ready&&h.get_property_flag("vo-configured")==Some(true)&&width>0&&height>0&&time.is_some(){
    let observation=guard_observation(&h,false);let decision=backend_guard.observe(unsafe{GetTickCount64()},&observation);publish_guard(&control,&backend_guard,decision);last_guard=Instant::now();
    if decision!=guard::Verdict::Healthy{continue}
    control.set(21,1);control.set(22,1);control.set(16,1);control.signal(2);desktop.show();ready=true;
    println!("workerReady level=mpv_decoder_vo_configured_timepos_available source={}x{} output={}x{} present_count=UNOBSERVED",width,height,desktop.width,desktop.height);io::stdout().flush()?;
   }
  }
  if ready&&last_guard.elapsed()>=Duration::from_millis(guard::POLL_MS){
   let observation=guard_observation(&h,loop_clock_wrapped);let decision=backend_guard.observe(unsafe{GetTickCount64()},&observation);publish_guard(&control,&backend_guard,decision);last_guard=Instant::now();loop_clock_wrapped=false;
  }
  if !ready&&start.elapsed()>Duration::from_secs(10){return Err("ready-timeout-78".into())}
  thread::sleep(Duration::from_millis(10));
 }
 println!("quit mpv frame_drop_count={} decoder_drop_count={} source_clock=time-pos-proxy-only",property(&h,"frame-drop-count"),property(&h,"decoder-frame-drop-count"));
 drop(h);drop(desktop);Ok(())
}
fn main(){if let Err(error)=run(){eprintln!("optional mpv worker error: {error}");let text=error.to_string();std::process::exit(if text.contains("Pinned libmpv SHA mismatch")||text.contains("DLL read"){85}else if text.contains("desktop-integrity-76"){76}else if text.contains("ready-timeout-78"){78}else{24});}}
#[cfg(test)]mod tests{use super::*;#[test]fn time_proxy_rejects_missing_nonfinite_and_negative(){assert_eq!(proxy_hns(f64::NAN),None);assert_eq!(proxy_hns(-0.1),None);assert_eq!(proxy_hns(f64::INFINITY),None);assert_eq!(proxy_hns(1.25),Some(12_500_000));}#[test]fn atomic_shared_slot_layout_is64bit_aligned(){assert_eq!(std::mem::size_of::<AtomicU64>(),8);assert_eq!(std::mem::align_of::<AtomicU64>(),8);}}
