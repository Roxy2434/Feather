'use strict';
const $ = selector => document.querySelector(selector);
const labels = {stopped:'Chưa phát nền',loading:'Đang tải nền',playing:'Đang phát',pausing:'Đang tạm dừng',paused:'Đã tạm dừng',resuming:'Đang tiếp tục',recovering:'Đang phục hồi nền',error:'Cần kiểm tra'};
const bridge = window.chrome?.webview;
let state = null, selected = '', rendered = false, poll = 0, toastTimer = 0, serial = 0, previewActive = false, hostVisible = true, disposed = false;
let inflight = null, queue = [], pumpTimer = 0, lastLibrary = '', thumbnailObserver = null;
const thumbnailCards = new Map(), requestedThumbnails = new Set(), failedImages = new Map(), thumbnailRetries = new Map();
const cancelled = () => Object.assign(Error('cancelled'), {cancelled:true});
const isVisible = () => !disposed && hostVisible && !document.hidden;
function toast(text) { $('#toast').textContent=text; $('#toast').hidden=false; clearTimeout(toastTimer); toastTimer=setTimeout(()=>$('#toast').hidden=true,4200); }
function userBusy() { return !!inflight?.user || queue.some(item=>item.user); }
function schedulePump() { if(!pumpTimer&&!disposed)pumpTimer=setTimeout(()=>{pumpTimer=0;pump();},0); }
function send(cmd,fields={},options={}) {
  if(!bridge||disposed)return Promise.reject(Error('WebView2 bridge unavailable'));
  const key=options.key;
  const existing=key && [inflight,...queue].find(item=>item?.key===key);
  if(existing)return existing.promise;
  let resolve,reject;
  const promise=new Promise((yes,no)=>{resolve=yes;reject=no;});
  const item={cmd,fields,user:options.user!==false,key,oneWay:!!options.oneWay,promise,resolve,reject,id:`ui-${Date.now()}-${++serial}`,timer:0};
  queue.push(item);renderInspector();schedulePump();return promise;
}
function pump() {
  if(inflight||disposed||!queue.length)return;
  // User input outranks queued polling/thumbnail work. A transport request already in
  // flight is allowed to finish; we never send two messages into the native slot.
  const index=queue.findIndex(item=>item.user);
  const item=queue.splice(index<0?0:index,1)[0];
  if(!item.user&&!isVisible()&&!item.oneWay){item.reject(cancelled());schedulePump();return;}
  inflight=item;
  const fields=typeof item.fields==='function'?item.fields():item.fields;
  const timeout=(item.cmd==='pickSceneTexture'||item.cmd.startsWith('pickWebMedia'))?300000:17000;
  item.timer=setTimeout(()=>finish(item,null,Error('Controller không phản hồi.')),timeout);
  try {
    bridge.postMessage({v:1,id:item.id,cmd:item.cmd,...fields});
    if(item.oneWay){clearTimeout(item.timer);inflight=null;item.resolve(null);renderInspector();schedulePump();}
  } catch(error){finish(item,null,error);}
}
function finish(item,reply,error) {
  if(inflight!==item)return;
  clearTimeout(item.timer);inflight=null;
  if(reply?.state)render(reply.state);
  if(error)item.reject(error);else if(reply?.ok)item.resolve(reply);else item.reject(Error(reply?.error||'Yêu cầu không thành công.'));
  renderInspector();schedulePump();
}
function cancelQueued(predicate) {
  const removed=queue.filter(predicate);queue=queue.filter(item=>!predicate(item));
  for(const item of removed)item.reject(cancelled());
  renderInspector();
}
function isWeb(path) { return /\/(project\.json|index\.html)$/i.test(path); }
function name(path) { const parts=path.split(/[\\/]/);return (isWeb(path)?parts.at(-2):parts.at(-1))||path; }
function isImage(path) { return /\.(png|jpe?g)$/i.test(path); }
function kind(path) { return isWeb(path)?'web':isImage(path)?'image':'video'; }
function format(path) { if(isWeb(path))return 'WEB'; if(isImage(path))return /\.png$/i.test(path)?'PNG':'JPEG'; if(/\.mkv$/i.test(path))return 'MKV';return /\.webm$/i.test(path)?'WebM':'MP4'; }
function stopPreview() { const v=$('#preview');v.pause();v.removeAttribute('src');v.load();v.hidden=true;previewActive=false;$('#preview-button').innerHTML='<svg><use href="#i-play"/></svg>Xem preview (tắt tiếng)'; }
function setSelected(path) { if(selected!==path)stopPreview();selected=path;renderInspector();updateSelection();loadWebControls();if(isImage(path)&&isVisible())requestThumbnail(path); }
function updateSelection(){for(const [path,card]of thumbnailCards){card.classList.toggle('selected',path===selected);card.setAttribute('aria-pressed',String(path===selected));}}
function thumbnails(){return new Map((Array.isArray(state?.thumbnails)?state.thumbnails:[]).filter(t=>t&&typeof t.path==='string').map(t=>[t.path,t]));}
function thumbnailAvailable(){return Array.isArray(state?.thumbnails);}
function safeThumbnailUrl(url){try{const parsed=new URL(url,location.href);return parsed.protocol==='file:'?parsed.href:null;}catch{return null;}}
function updateThumbnail(card,path,near=card.dataset.near==='true') {
  const art=card.querySelector('.card-art'),caption=card.querySelector('.card-copy small'),item=thumbnails().get(path);
  if(isWeb(path)){caption.textContent='Nền Wallpaper Engine';return;}
  const current=art.querySelector('img');
  const url=item?.status==='ready'?safeThumbnailUrl(item.url):null;
  const imageFailed=url&&failedImages.get(path)===url;
  if(!near||!url||imageFailed){if(current)current.remove();art.classList.remove('has-thumbnail');}
  if(near&&url&&!imageFailed&&current?.getAttribute('src')!==url){
    if(current)current.remove();const img=document.createElement('img');img.alt='';img.loading='lazy';img.decoding='async';img.className='thumbnail';
    img.addEventListener('load',()=>{if(card.isConnected&&card.dataset.near==='true')art.classList.add('has-thumbnail');});
    img.addEventListener('error',()=>{failedImages.set(path,url);img.remove();art.classList.remove('has-thumbnail');art.dataset.thumbnailStatus='error';caption.textContent='Không đọc được thumbnail';});
    img.src=url;art.prepend(img);
  }
  art.dataset.thumbnailStatus=imageFailed?'error':item?.status||'unrequested';
  if(imageFailed||item?.status==='error'){caption.textContent='Thumbnail chưa sẵn sàng · artwork dự phòng';caption.title=item?.error||'Không tải được ảnh thumbnail.';}
  else if(item?.status==='pending'||item?.status==='loading'||item?.status==='queued'){caption.textContent='Đang chuẩn bị thumbnail…';caption.title='';}
  else if(url){caption.textContent=isImage(path)?'Ảnh local':'Video local · kiểm tra khi áp dụng';caption.title='';}
  else {caption.textContent=isImage(path)?'Ảnh local':'Video local · artwork dự phòng';caption.title='';}
}
function requestThumbnail(path){
  if(isWeb(path)||!thumbnailAvailable()||requestedThumbnails.has(path))return;
  const retry=thumbnailRetries.get(path);if(retry&&(retry.attempts>=3||Date.now()<retry.after))return;
  const item=thumbnails().get(path);
  if(item?.status==='ready'||item?.status==='error'||['pending','loading','queued'].includes(item?.status))return;
  requestedThumbnails.add(path);
  send('requestThumbnail',{path},{user:false,key:`thumbnail:${path}`}).catch(error=>{
    if(error.cancelled)requestedThumbnails.delete(path);
    else if(error.message==='thumbnail-queue-full'){requestedThumbnails.delete(path);const prior=thumbnailRetries.get(path);thumbnailRetries.set(path,{attempts:(prior?.attempts||0)+1,after:Date.now()+5000});}
  });
}
function releaseThumbnailViewport(){
  thumbnailObserver?.disconnect();thumbnailObserver=null;
  cancelQueued(item=>item.cmd==='requestThumbnail');
  for(const [path,card]of thumbnailCards){card.dataset.near='false';updateThumbnail(card,path,false);}
}
function observeThumbnails(){
  if(!isVisible()||$('#library-view').hidden)return;
  thumbnailObserver?.disconnect();
  thumbnailObserver=new IntersectionObserver(entries=>{
    for(const entry of entries){const card=entry.target,path=card.dataset.path;card.dataset.near=String(entry.isIntersecting);updateThumbnail(card,path,entry.isIntersecting);
      if(entry.isIntersecting)requestThumbnail(path);
      else cancelQueued(item=>item.key===`thumbnail:${path}`);
    }
  },{root:matchMedia('(max-width:820px)').matches?null:$('#library-view'),rootMargin:'160px 0px',threshold:0});
  for(const card of thumbnailCards.values())thumbnailObserver.observe(card);
}
function renderLibrary(force=false) {
  const paths=state?.library||[],query=$('#search').value.trim().toLocaleLowerCase('vi'), filter=$('#kind-filter').value;
  const key=JSON.stringify([paths,state?.assignment,query,filter,$('#sort').value,state?.playback]);
  if(!force&&key===lastLibrary){for(const [path,card]of thumbnailCards){updateThumbnail(card,path);if(card.dataset.near==='true')requestThumbnail(path);}return;}
  lastLibrary=key;
  const shown=paths.filter(path=>(!filter||kind(path)===filter)&&name(path).toLocaleLowerCase('vi').includes(query));
  if($('#sort').value==='name')shown.sort((a,b)=>name(a).localeCompare(name(b),'vi'));else shown.reverse();
  const focusedPath=document.activeElement?.closest('.card')?.dataset.path;
  releaseThumbnailViewport();thumbnailCards.clear();$('#library').replaceChildren();
  for(const path of shown){
    const card=document.createElement('button');card.type='button';card.className='card'+(path===selected?' selected':'');card.dataset.path=path;card.setAttribute('aria-pressed',String(path===selected));card.setAttribute('aria-label',`Chọn ${name(path)}`);card.title=path;
    const art=document.createElement('div');art.className='card-art';let hue=0;for(const ch of path)hue=(hue+ch.codePointAt(0))%70;art.style.setProperty('--hue',String(115+hue));art.innerHTML=`<svg><use href="#i-file"/></svg><span class="card-badge">${format(path)} · LOCAL</span>`;
    if(path===state.assignment&&['playing','paused','pausing','resuming','loading'].includes(state.playback)){const badge=document.createElement('span');badge.className='assigned';badge.textContent=labels[state.playback];art.append(badge);}
    const copy=document.createElement('div');copy.className='card-copy';const title=document.createElement('strong');title.textContent=name(path).replace(/\.(mp4|mkv|webm|png|jpe?g)$/i,'');const sub=document.createElement('small');copy.append(title,sub);card.append(art,copy);
    card.addEventListener('click',()=>setSelected(path));card.addEventListener('keydown',cardKeys);thumbnailCards.set(path,card);$('#library').append(card);updateThumbnail(card,path,false);
  }
  $('#empty').hidden=paths.length>0;$('#no-results').hidden=!paths.length||shown.length>0;
  $('#no-results-query').textContent=query||$('#kind-filter').selectedOptions[0].text;$('#count').textContent=paths.length;$('#library-footer').textContent=`${paths.length} nền local${(query||filter)?` · ${shown.length} kết quả`:''}`;
  if(focusedPath&&thumbnailCards.has(focusedPath))thumbnailCards.get(focusedPath).focus({preventScroll:true});observeThumbnails();
}
function cardKeys(event){
  const cards=[...thumbnailCards.values()],index=cards.indexOf(event.currentTarget);let next=index;
  if(event.key==='ArrowRight')next++;else if(event.key==='ArrowLeft')next--;
  else if(event.key==='ArrowDown'||event.key==='ArrowUp'){
    const width=event.currentTarget.getBoundingClientRect().width,gap=parseFloat(getComputedStyle($('#library')).columnGap)||0;
    const columns=Math.max(1,Math.round(($('#library').clientWidth+gap)/(width+gap)));next+=event.key==='ArrowDown'?columns:-columns;
  }else if(event.key==='Home')next=0;else if(event.key==='End')next=cards.length-1;else return;
  event.preventDefault();next=Math.min(cards.length-1,Math.max(0,next));setSelected(cards[next].dataset.path);cards[next].focus();
}
function updateImageInspector(image,assigned){
  const preview=$('#image-preview'), note=$('#image-preview-status');
  const entry=image?thumbnails().get(selected):null;
  const url=entry?.status==='ready'?safeThumbnailUrl(entry.url):null;
  if(url&&preview.getAttribute('src')!==url){preview.src=url;preview.hidden=false;}
  else if(!url){preview.hidden=true;preview.removeAttribute('src');}
  if(!image)return;
  $('#image-size').textContent=assigned&&state?.activeBackend==='image-local'&&state.source.width?state.source.width+' × '+state.source.height:'Đọc khi áp dụng';
  note.textContent=entry?.status==='error'?'Không tạo được ảnh xem trước.':url?'Ảnh xem trước':'Đang chuẩn bị ảnh xem trước…';
}
function sceneCompatibility(slot) {
  const layers = state?.native?.['skippedLayers' + slot] || 0;
  const effects = state?.native?.['skippedEffects' + slot] || 0;
  const scripts = state?.native?.['skippedScripts' + slot] || 0;
  const parts = [];
  if (layers) parts.push(`${layers} lớp`);
  if (effects) parts.push(`${effects} hiệu ứng`);
  if (scripts) parts.push(`${scripts} script`);
  return parts.length ? 'Thiếu ' + parts.join(', ') : '';
}

function renderSecondaryControls(isProject, active, busy) {
  const native = state?.native;
  const canApply = state?.activeBackend === 'native-scene' && native?.secondaryAvailable;
  const canPause = ['native-scene','native-video'].includes(state?.activeBackend) && native?.outputs >= 2;
  $('#secondary-controls').hidden = !canApply && !canPause;
  const assign = $('#apply-secondary');
  assign.hidden = !canApply;
  assign.disabled = !canApply || !isProject || !active || busy || !!native.pendingB;
  const pause = $('#pause-secondary');
  pause.hidden = !canPause;
  pause.disabled = !active || busy;
  pause.textContent = native?.pausedB ? 'Tiếp tục màn phụ' : 'Tạm dừng màn phụ';
  const status = $('#secondary-status');
  status.textContent = native?.pendingB ? 'Đang chuẩn bị hình nền màn phụ…'
    : native?.errorB ? 'Màn phụ đang giữ hình nền trước.'
    : [native?.assignmentB ? name(native.assignmentB) : '', sceneCompatibility('B')].filter(Boolean).join(' · ');
  status.hidden = !status.textContent;
}

function renderInspector(){
  const has=!!selected,assigned=selected===state?.assignment,active=['playing','paused','pausing','resuming'].includes(state?.playback),busy=userBusy();
  $('#selected-name').textContent=has?name(selected).replace(/\.(mp4|mkv|webm|png|jpe?g)$/i,''):'Chọn một nền';$('#selected-path').textContent=has?selected:'Thông tin và điều khiển sẽ xuất hiện tại đây.';
  const web=has&&isWeb(selected),image=has&&isImage(selected),mkv=has&&format(selected)==='MKV';
  const nativeVideo = state?.backends?.some(item => item.id === 'native-video' && item.available);
  const detail = $('#native-detail-note');
  const source = state?.source;
  const output = state?.output;
  const playingNativeVideo = assigned && state?.activeBackend === 'native-video' &&
    source?.width > 0 && source?.height > 0 && output?.width > 0 && output?.height > 0;
  detail.hidden = !playingNativeVideo;
  if (playingNativeVideo) {
    const scale = Math.max(output.width / source.width, output.height / source.height);
    const sizing = scale > 1.001 ? ' · Đang phóng' : scale < 0.999 ? ' · Đang thu nhỏ'
      : source.width === output.width && source.height === output.height ? ' · 1:1' : ' · Cắt theo màn';
    detail.textContent = `Nguồn ${source.width} × ${source.height} → màn ${output.width} × ${output.height}${sizing}`;
  }
  $('#web-inspector').hidden=!web;$('#video-inspector').hidden=web||image;$('#image-inspector').hidden=!image;
  $('#source-type').textContent=web?'WALLPAPER ENGINE':image?'ẢNH LOCAL':'LOCAL VIDEO';
  $('#import-image').disabled=busy;
  updateImageInspector(image,assigned);
  $('#preview-button').hidden=web||image;$('#preview-scope').hidden=web||image;
  $('#import-web').disabled=busy;$('#discover-web').disabled=busy;
  $('#video-format').textContent=has?format(selected):'—';
  $('#poster-label').textContent=has?`${format(selected)} · LOCAL`:'CHƯA CHỌN VIDEO';
  $('#preview-scope').textContent=nativeVideo?'Preview luôn tắt tiếng. Video nền dùng Media Foundation.'
    :mkv?'MKV phát qua Blood VP khi áp dụng lên desktop. Preview trong thư viện hỗ trợ MP4 và WebM.':'Preview thủ công, luôn tắt tiếng. Nền chỉ nhận video không có audio track.';
  $('#apply').disabled=!has||!state||busy||state.playback==='loading';$('#apply').setAttribute('aria-busy',String(busy));$('#preview-button').disabled=!has||mkv||!isVisible();
  $('#pause').disabled=!active||busy;$('#stop').disabled=(!state?.workerPid&&!state?.validationPid&&!state?.assignment&&state?.playback!=='recovering')||busy;$('#import').disabled=busy;$('#import-empty').disabled=busy;$('#quit').disabled=busy;
  renderSecondaryControls(web, active, busy);
  const paused=['paused','pausing'].includes(state?.playback);$('#pause span').textContent=paused?'Tiếp tục':'Tạm dừng';$('#pause use').setAttribute('href',paused?'#i-play':'#i-pause');
  $('#source-size').textContent=assigned&&state?.source?.width?`${state.source.width} × ${state.source.height}`:'Chưa kiểm tra';
  $('#source-rate').textContent=assigned&&state?.source?.fpsDen?`${(state.source.fpsNum/state.source.fpsDen).toFixed(3).replace(/\.?0+$/,'')} fps`:'Theo PTS nguồn';
  const fps = $('#scene-fps');
  const fpsForm = $('#scene-fps-form');
  $('#scene-fps-settings').hidden = !state?.capabilities?.targetFps;
  fpsForm.querySelector('button').disabled = busy;
  if (fps.dataset.saved !== String(state?.sceneFps ?? 30)) {
    fps.value = fps.dataset.saved = String(state?.sceneFps ?? 30);
  }
  const quality = $('#scene-quality-form');
  quality.querySelector('button').disabled = busy || !state;
  const shadow = quality.elements.shadowQuality;
  const savedShadow = state?.sceneQuality?.shadows === false ? 'disabled' : state?.sceneQuality?.shadowQuality ?? 'medium';
  if (shadow.dataset.saved !== savedShadow) shadow.value = shadow.dataset.saved = savedShadow;
  quality.elements.pcss.disabled = !['high', 'ultra'].includes(shadow.value);
  const volumetrics = quality.elements.volumetrics;
  const savedVolumetrics = state?.sceneQuality?.volumetrics ?? 'medium';
  if (volumetrics.dataset.saved !== savedVolumetrics) volumetrics.value = volumetrics.dataset.saved = savedVolumetrics;
  for (const input of quality.querySelectorAll('input')) {
    const saved = state?.sceneQuality?.[input.name] ?? (input.name !== 'pcss');
    if (input.dataset.saved !== String(saved)) {
      input.checked = saved;
      input.dataset.saved = String(saved);
    }
  }
  const loading = $('#video-read-mode');
  const savedMode = state?.videoReadMode ?? 'fromdisk';
  $('#video-loading-settings').hidden = !nativeVideo;
  $('#video-loading-form button').disabled = busy || state?.playback === 'loading' || !!state?.validationPid;
  if (loading.dataset.saved !== savedMode) loading.value = loading.dataset.saved = savedMode;
  const loopMode = $('#video-loop-mode');
  const savedLoopMode = state?.videoLoopMode ?? 'default';
  $('#video-loop-form button').disabled = busy || !state;
  if (loopMode.dataset.saved !== savedLoopMode) loopMode.value = loopMode.dataset.saved = savedLoopMode;
  const monitorAudio = $('#video-monitor-audio');
  const monitorAudioId = state?.videoAudioMonitorId ?? '';
  $('#video-monitor-audio-form').hidden = !monitorAudioId;
  $('#video-monitor-audio-form button').disabled = busy || !monitorAudioId;
  const savedMonitorAudio = state?.videoAudioMonitorEnabled ?? true;
  if (monitorAudio.dataset.monitorId !== monitorAudioId || monitorAudio.dataset.saved !== String(savedMonitorAudio)) {
    monitorAudio.checked = savedMonitorAudio;
    monitorAudio.dataset.monitorId = monitorAudioId;
    monitorAudio.dataset.saved = String(savedMonitorAudio);
  }
  const audioOutput = $('#video-audio-output');
  const savedAudioOutput = state?.videoAudioOutput ?? true;
  $('#video-audio-output-form button').disabled = busy || !state;
  if (audioOutput.dataset.saved !== String(savedAudioOutput)) {
    audioOutput.checked = savedAudioOutput;
    audioOutput.dataset.saved = String(savedAudioOutput);
  }
  $('#power-playback-form button').disabled = busy || !state;
  $('#window-playback-form button').disabled = busy || !state;
  for (const [id, saved] of [
    ['#display-sleep-playback', state?.powerPlayback?.displaySleep ?? 'stop'],
    ['#battery-playback', state?.powerPlayback?.onBattery ?? 'run'],
    ['#window-focused-playback', state?.windowPlayback?.focused ?? 'run'],
    ['#window-maximized-playback', state?.windowPlayback?.maximized ?? 'pause'],
    ['#window-fullscreen-playback', state?.windowPlayback?.fullscreen ?? 'pause']
  ]) {
    const select = $(id);
    if (select.dataset.saved !== saved) select.value = select.dataset.saved = saved;
  }
  $('#backend-select').value=nativeVideo?'native-video':state?.backend||'blood-vp';
  const mpv=state?.backends?.find(item=>item.id==='mpv-high');
  $('#backend-select option[value="mpv-high"]').disabled=mpv?.available===false;
  $('#backend-select option[value="native-video"]').hidden=!nativeVideo;
  $('#backend-select option[value="blood-vp"]').hidden=!!nativeVideo;
  $('#backend-select option[value="mpv-high"]').hidden=!!nativeVideo;
  $('#backend-select').disabled=!state||!!nativeVideo||busy||!!state.workerPid||!!state.validationPid||!!state.assignment||state.playback==='recovering';
  $('#backend-note').textContent=nativeVideo?'Media Foundation phát Video trong bản Feather Native.'
    :mpv?.available===false?'Blood đang dùng được. Chuẩn bị thư viện mpv local đúng phiên bản để bật mpv High.':state?.backend==='mpv-high'?'mpv High là ứng viên. Dừng nền trước khi đổi; ảnh/pacing chưa được nghiệm thu tương đương.':'Blood VP dùng cho tệp video SDR im lặng. Gói Video WE dùng worker tương thích nếu có sẵn.';
  $('#error').hidden=!state?.error;$('#error').textContent=errorText(state?.error||'');
}
function render(next){
  if(!next||!Array.isArray(next.library))return;
  if(state&&Number.isFinite(next.revision)&&Number.isFinite(state.revision)&&next.revision<state.revision)return;
  state=next;if(!state.library.includes(selected)){stopPreview();selected=state.assignment&&state.library.includes(state.assignment)?state.assignment:state.library.at(-1)||'';}
  $('#connection-dot').classList.add('online');$('#connection-label').textContent='Đã kết nối';$('#playback-state').textContent=labels[state.playback]||state.playback;
  $('#state-dot').className=state.playback;$('#display-size').textContent=state.output?.width?`${state.output.width} × ${state.output.height} · ${state.output.scaling==='contain-to-primary'?'Vừa màn hình':state.output.scaling==='cover'?'Lấp đầy':'Kéo giãn'}`:'Nền chạy sau icon desktop';
  $('#session-status').textContent=state.workerPid?`Worker ${state.workerPid} · ${state.playback==='paused'?'giữ state':state.activeBackend==='application-local'?'Application Win32':state.activeBackend==='we-video'?'Video WE · libmpv':state.activeBackend==='native-video'?'Video Native':state.activeBackend==='native-scene'?'Scene Native':state.activeBackend==='scene-local'?'Scene Vulkan':state.activeBackend==='web-local'?'WebView2':state.activeBackend==='image-local'?'GDI+':state.backend==='mpv-high'?'mpv High':'Blood VP'}`:'Controller sẵn sàng';renderLibrary();renderInspector();loadWebControls();renderSceneRevision();if(isImage(selected)&&isVisible())requestThumbnail(selected);
  const compatibility = sceneCompatibility('A');
  if (compatibility) $('#session-status').textContent += ' · ' + compatibility;
  // Native uiReady is one-way. Serialize it after the reply, before background
  // work can occupy the native request slot; it needs no fabricated success.
  if(!rendered){rendered=true;send('uiReady',{}, {user:true,key:'uiReady',oneWay:true}).catch(()=>{});}
}
async function command(cmd,fields={},message=''){try{const result=await send(cmd,fields);if(message)toast(message);return result;}catch(error){if(!error.cancelled&&error.message!=='cancelled')toast(errorText(error.message));return null;}}
if(bridge)bridge.addEventListener('message',event=>{
  const reply=event.data;
  if(reply?.event==='uiVisibility'){hostVisible=reply.visible!==false;visibilityChanged();return;}
  if(!inflight||reply?.id!==inflight.id)return;finish(inflight,reply);
});
function bootstrap(){if(!isVisible())return Promise.resolve(null);return send('bootstrap',{}, {user:false,key:'bootstrap'}).catch(error=>{if(!error.cancelled){$('#connection-dot').classList.remove('online');$('#connection-label').textContent='Đang kết nối lại';}return null;});}
function polling(){clearInterval(poll);poll=0;if(isVisible())poll=setInterval(bootstrap,1200);}
function visibilityChanged(){if(!isVisible()){stopPreview();releaseThumbnailViewport();cancelQueued(item=>!item.user);}else{bootstrap();observeThumbnails();}polling();renderInspector();}
async function applySecondary() {
  if ($('#apply-secondary').disabled) return;
  const path = selected;
  const project = await command('wallpaperProjectInfo', { path });
  if (!project || selected !== path) return;
  if (project.wallpaperKind !== 'scene') {
    toast('Chọn một hình nền Scene cho màn phụ.');
    return;
  }
  await command('apply', { wallpaperId: path, monitorId: 'secondary' });
}

async function applySelected(){
  if($('#apply').disabled)return;
  const path=selected;
  if(isWeb(path)){
    const project=await command('wallpaperProjectInfo',{path});
    if(!project||selected!==path)return;
    if(project.wallpaperKind==='application'){
      const dialog=$('#application-confirm');
      if(dialog.open)return;
      $('#application-executable').textContent=project.applicationExecutable;
      dialog.returnValue='cancel';
      dialog.addEventListener('close',()=>{
        if(dialog.returnValue==='run')command('applyApplication',{wallpaperId:path},'Đang mở nền Application.');
      },{once:true});
      dialog.showModal();
      return;
    }
  }
  command('apply',{wallpaperId:path,monitorId:'primary'},'Đang tải nền. Bạn có thể đóng cửa sổ.');
}
$('#import').addEventListener('click',()=>command('pickFile',{},'Đã thêm video vào thư viện.'));$('#import-empty').addEventListener('click',()=>$('#import').click());
bindWebControls();
$('#import-image').addEventListener('click',()=>command('pickImage',{},'Đã thêm ảnh vào thư viện.'));
$('#apply-secondary').addEventListener('click', applySecondary);
$('#pause-secondary').addEventListener('click', () =>
  command(state?.native?.pausedB ? 'resume' : 'pause', { monitorId: 'secondary' }));
$('#kind-filter').addEventListener('change',()=>renderLibrary());
$('#search').addEventListener('input',()=>renderLibrary());$('#sort').addEventListener('change',()=>renderLibrary());$('#clear-search').addEventListener('click',()=>{$('#search').value='';$('#kind-filter').value='';renderLibrary();$('#search').focus();});
$('#apply').addEventListener('click',applySelected);$('#pause').addEventListener('click',()=>command(['paused','pausing'].includes(state.playback)?'resume':'pause'));$('#stop').addEventListener('click',()=>command('stop',{},'Đã dừng nền và giải phóng worker.'));$('#quit').addEventListener('click',()=>command('quit'));
$('#preview-button').addEventListener('click',()=>{if(previewActive){stopPreview();return;}if(!selected||!isVisible())return;const v=$('#preview');v.muted=true;v.src=new URL('file:///'+selected.replace(/\\/g,'/').split('/').map((part,i)=>i===0?part:encodeURIComponent(part)).join('/')).href;v.hidden=false;previewActive=true;$('#preview-button').textContent='Đóng preview';v.play().catch(()=>{stopPreview();toast('Không phát được preview trong WebView2.');});});
$('#preview').addEventListener('volumechange',()=>{if(!$('#preview').muted)$('#preview').muted=true;});
$('#preview').addEventListener('error',()=>{if(!previewActive)return;stopPreview();toast('WebView2 không đọc được preview này. Backend video sẽ kiểm tra riêng khi áp dụng.');});
function view(settings){$('#library-view').hidden=settings;$('#settings-view').hidden=!settings;$('#page-name').textContent=settings?'Cài đặt':'Thư viện';$('#nav-library').classList.toggle('active',!settings);$('#nav-settings').classList.toggle('active',settings);$('#nav-library').setAttribute('aria-current',settings?'false':'page');$('#nav-settings').setAttribute('aria-current',settings?'page':'false');if(settings){stopPreview();releaseThumbnailViewport();}else observeThumbnails();}
$('#nav-library').addEventListener('click',()=>view(false));$('#nav-settings').addEventListener('click',()=>view(true));
document.addEventListener('visibilitychange',visibilityChanged);
document.addEventListener('keydown',event=>{if(event.key==='Escape')stopPreview();if((event.ctrlKey||event.metaKey)&&event.key==='Enter'){event.preventDefault();applySelected();}});
window.addEventListener('pagehide',()=>{disposed=true;clearInterval(poll);clearTimeout(pumpTimer);stopPreview();releaseThumbnailViewport();cancelQueued(()=>true);if(inflight){clearTimeout(inflight.timer);inflight.reject(cancelled());inflight=null;}});
bootstrap();polling();

$('#scene-fps-form').addEventListener('submit', async event => {
  event.preventDefault();
  const fps = $('#scene-fps');
  if (!fps.reportValidity()) return;
  const result = await command('setSceneFps', {sceneFps: fps.valueAsNumber}, 'Đã lưu giới hạn FPS của Scene.');
  if (!result) fps.value = String(state?.sceneFps ?? 30);
});
$('#scene-quality-form [name=shadowQuality]').addEventListener('change', event => {
  event.currentTarget.form.elements.pcss.disabled = !['high', 'ultra'].includes(event.currentTarget.value);
});
$('#scene-quality-form').addEventListener('submit', async event => {
  event.preventDefault();
  const form = event.currentTarget;
  const inputs = [...form.querySelectorAll('input')];
  const sceneQuality = Object.fromEntries(inputs.map(input => [input.name, input.checked]));
  sceneQuality.shadows = form.elements.shadowQuality.value !== 'disabled';
  sceneQuality.shadowQuality = sceneQuality.shadows ? form.elements.shadowQuality.value : state?.sceneQuality?.shadowQuality ?? 'medium';
  sceneQuality.volumetrics = form.elements.volumetrics.value;
  const result = await command('setSceneQuality', {sceneQuality}, 'Đã lưu hiệu ứng Scene.');
  if (!result) {
    for (const input of inputs) input.checked = state?.sceneQuality?.[input.name] ?? (input.name !== 'pcss');
    const shadow = form.elements.shadowQuality;
    shadow.value = shadow.dataset.saved ?? 'medium';
    form.elements.volumetrics.value = form.elements.volumetrics.dataset.saved ?? 'medium';
    form.elements.pcss.disabled = !['high', 'ultra'].includes(shadow.value);
  }
});
$('#video-loading-form').addEventListener('submit', async event => {
  event.preventDefault();
  const select = $('#video-read-mode');
  const result = await command('setVideoReadMode', {videoReadMode: select.value}, 'Đã lưu cách nạp video.');
  if (!result) select.value = state?.videoReadMode ?? 'fromdisk';
});
$('#video-loop-form').addEventListener('submit', async event => {
  event.preventDefault();
  const select = $('#video-loop-mode');
  const result = await command('setVideoLoopMode', {videoLoopMode: select.value}, 'Đã lưu chế độ lặp Video.');
  if (!result) select.value = state?.videoLoopMode ?? 'default';
});
$('#video-monitor-audio-form').addEventListener('submit', async event => {
  event.preventDefault();
  const output = $('#video-monitor-audio');
  const result = await command('setVideoMonitorAudio', {
    videoAudioMonitorId: output.dataset.monitorId, videoAudioOutput: output.checked,
  }, 'Đã lưu âm thanh cho màn hình Video.');
  if (!result) output.checked = state?.videoAudioMonitorEnabled ?? true;
});
$('#video-audio-output-form').addEventListener('submit', async event => {
  event.preventDefault();
  const output = $('#video-audio-output');
  const result = await command('setVideoAudioOutput', {videoAudioOutput: output.checked}, 'Đã lưu tùy chọn âm thanh Video.');
  if (!result) output.checked = state?.videoAudioOutput ?? true;
});
$('#power-playback-form').addEventListener('submit', async event => {
  event.preventDefault();
  const display = $('#display-sleep-playback'), battery = $('#battery-playback');
  const result = await command('setPowerPlayback', {
    powerPlayback: {displaySleep: display.value, onBattery: battery.value}
  }, 'Đã lưu chính sách phát theo nguồn điện.');
  if (!result) {
    display.value = state?.powerPlayback?.displaySleep ?? 'stop';
    battery.value = state?.powerPlayback?.onBattery ?? 'run';
  }
});
$('#window-playback-form').addEventListener('submit', async event => {
  event.preventDefault();
  const fields = ['focused', 'maximized', 'fullscreen'];
  const controls = fields.map(field => $(`#window-${field}-playback`));
  const windowPlayback = Object.fromEntries(fields.map((field, index) => [field, controls[index].value]));
  const result = await command('setWindowPlayback', {windowPlayback}, 'Đã lưu chính sách phát theo cửa sổ.');
  if (!result) controls.forEach(control => { control.value = control.dataset.saved; });
});
$('#backend-select').addEventListener('change',event=>command('setBackend',{backend:event.target.value},'Đã lưu backend; áp dụng video để bắt đầu.'));

function errorText(code){
  if(code==='invalid-web-media-path')return 'Không mở được đường dẫn media hoặc định dạng không phù hợp.';
  if(code==='expected-web-media-property')return 'Mục này không phải thiết lập tệp hoặc thư mục của nền Web.';
  if(!code)return '';
  if(code==='invalid-scene-texture-file')return 'Không mở được tệp PNG, JPEG, GIF hoặc MP4 đã chọn.';
  if(code.includes('application-confirmation-required'))return 'Hãy xác nhận chạy tệp EXE từ nút Áp dụng.';
  if(code.includes('source-or-ancestor-lock'))return 'Không mở được nguồn: file/thư mục đang bị khóa, hoặc đường dẫn qua junction/symlink chưa hỗ trợ. Đóng chương trình đang sửa file rồi thử lại.';
  if(code.includes('source-validation'))return 'Nguồn không qua kiểm tra. Xem nhật ký kiểm tra để biết tài nguyên hoặc tính năng gặp lỗi.';
  if(code.startsWith('vp9-decoder-unavailable'))return 'Windows chưa có bộ giải mã VP9 dùng được cho WebM. Nền đang phát được giữ lại.';
  if(code==='matroska-requires-blood-vp'||code==='webm-requires-blood-vp')return 'Chọn Blood VP để áp dụng MKV hoặc WebM.';
  if(code.includes('mpv-library'))return 'Thư viện mpv chưa sẵn sàng hoặc sai phiên bản. Chuẩn bị thư viện local đúng bản; bạn vẫn có thể Dừng và chọn Blood VP.';
  if(code==='scene-fps-out-of-range')return 'Chọn FPS từ 1 đến 240.';
  if(code==='scene-fps-unavailable')return 'Bản Feather này chưa hỗ trợ đổi FPS của Scene.';
  if(code==='video-audio-output-unavailable')return 'Bản Feather này chưa hỗ trợ đổi đầu ra âm thanh Video.';
  if(code==='video-read-mode-unavailable')return 'Bản Feather này chưa hỗ trợ đổi cách nạp video.';
  if(code==='invalid-power-playback')return 'Chọn một chế độ phát hợp lệ cho màn hình và nguồn pin.';
  if(code==='invalid-window-playback')return 'Chọn một chế độ phát hợp lệ cho mỗi trạng thái cửa sổ.';
  if(code.includes('stop-before-backend'))return 'Dừng nền trước khi đổi backend.';
  if(code.includes('worker-control-timeout'))return 'Worker không xác nhận điều khiển đúng hạn và đã được dừng. Bấm Dừng rồi áp dụng lại video.';
  if(code.includes('backend-policy-violation'))return 'Worker đã dừng vì cấu hình chất lượng thay đổi ngoài policy. Bấm Dừng rồi áp dụng lại; app không tự đổi backend.';
  if(code.includes('config-save-failed'))return 'Chưa lưu được cấu hình. Kiểm tra quyền ghi thư mục ứng dụng rồi thử lại.';
  return code;
}
