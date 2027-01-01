'use strict';
let webControlPath = '', webControlRequest = 0;
let resetPath = '';
const pendingEdits = new Map();

function saveEffect(path,key,value,immediate) {
  const id=JSON.stringify([path,key]);
  clearTimeout(pendingEdits.get(id));
  const submit=()=>{
    pendingEdits.delete(id);
    command('setWebProperty',{path,properties:{[key]:value}});
  };
  if(immediate)submit();else pendingEdits.set(id,setTimeout(submit,100));
}

function rgbHex(value) {
  if (/^#[\da-f]{6}$/i.test(value)) return value;
  if (/^#[\da-f]{3}$/i.test(value)) return '#' + [...value.slice(1)].map(x => x+x).join('');
  const rgb = String(value).trim().split(/\s+/).map(Number);
  if (rgb.length !== 3 || rgb.some(x => !Number.isFinite(x) || x < 0 || x > 1)) return '#000000';
  return '#' + rgb.map(x => Math.round(x*255).toString(16).padStart(2,'0')).join('');
}

function rgbTriplet(value) {
  return (value.slice(1).match(/../g)||[]).map(x=>String(parseInt(x,16)/255)).join(' ');
}

// Wallpaper metadata supplies a bounded expression, never executable JavaScript.
function compileDisplayCondition(expression, fallback = true) {
  if (!expression) return () => fallback;
  if (expression.length > 4096) return () => fallback;
  const tokenPattern = /\s+|\|\||&&|===|!==|==|!=|<=|>=|[!<>()?:,+*/%\[\]-]|\.(?!\d)|"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?|[a-zA-Z_][\w-]*(?=\s*\.\s*value\b)|[a-zA-Z_]\w*/gy;
  const tokens = [];
  for (let offset = 0; offset < expression.length; offset = tokenPattern.lastIndex) {
    tokenPattern.lastIndex = offset;
    const match = tokenPattern.exec(expression);
    if (!match || tokens.length >= 160) return () => fallback;
    if (match[0].trim()) tokens.push(match[0]);
  }
  let at = 0;
  const take = token => tokens[at] === token && (++at > 0);
  function expect(token) {
    if (!take(token)) throw new Error('Invalid display condition');
  }
  function operand() {
    if (take('(')) {
      const inner = condition();
      expect(')');
      return inner;
    }
    if (take('[')) {
      const items = [];
      while (!take(']')) {
        items.push(condition());
        if (take(']')) break;
        expect(',');
      }
      return values => items.map(item => item(values));
    }
    const token = tokens[at++];
    if (token === 'undefined') return () => undefined;
    if (token === 'true' || token === 'false' || token === 'null') {
      const value = JSON.parse(token);
      return () => value;
    }
    if (token?.startsWith('"')) {
      const value = JSON.parse(token);
      return () => value;
    }
    if (token?.startsWith("'")) {
      const value = token.slice(1, -1).replace(/\\(['\\])/g, '$1');
      return () => value;
    }
    if (token && Number.isFinite(Number(token))) {
      const value = Number(token);
      return () => value;
    }
    if (!token || !/^[A-Za-z_][\w-]*$/.test(token)) throw new Error('Invalid operand');
    expect('.');
    expect('value');
    return values => values.get(token);
  }
  const sequence = value => typeof value === 'string' || Array.isArray(value);
  function primary() {
    let read = operand();
    while (tokens[at] === '.' || tokens[at] === '[') {
      const receiver = read;
      if (take('[')) {
        const index = condition();
        expect(']');
        read = values => {
          const value = receiver(values), offset = index(values);
          return sequence(value) && Number.isSafeInteger(offset) && offset >= 0 ? value[offset] : undefined;
        };
        continue;
      }
      expect('.');
      const member = tokens[at++];
      if (member === 'length') {
        read = values => {
          const value = receiver(values);
          return sequence(value) ? value.length : undefined;
        };
        continue;
      }
      if (!textMethods.has(member)) throw new Error('Invalid text function');
      expect('(');
      const argument = tokens[at] === ')' ? () => undefined : condition();
      const second = take(',') ? condition() : () => undefined;
      expect(')');
      read = values => {
        const value = receiver(values);
        return sequence(value) ? textMethods.get(member)(value,argument(values),second(values)) : undefined;
      };
    }
    return read;
  }
  function unary() {
    if (take('!')) {
      const read = unary();
      return values => !read(values);
    }
    const sign = take('-') ? -1 : take('+') ? 1 : 0;
    if (!sign) return primary();
    const read = unary();
    return values => sign * Number(read(values) ?? 0);
  }
  function chain(next, operators) {
    let left = next();
    while (operators.has(tokens[at])) {
      const operator = operators.get(tokens[at++]);
      const previous = left;
      const right = next();
      left = values => operator(previous, right, values);
    }
    return left;
  }
  const textMethods = new Map([
    ['includes',(value,argument,start) => value.includes(argument,start)],
    ['startsWith',(value,argument,start) => typeof value === 'string' ? value.startsWith(argument,start) : undefined],
    ['endsWith',(value,argument,end) => typeof value === 'string' ? value.endsWith(argument,end) : undefined],
    ['indexOf',(value,argument,start) => value.indexOf(argument,start)],
    ['split',(value,argument,limit) => typeof value === 'string' ? value.split(argument,limit ?? 1024) : undefined],
  ]);
  const multiply = new Map([
    ['*',(a,b,v) => a(v) * b(v)], ['/',(a,b,v) => a(v) / b(v)], ['%',(a,b,v) => a(v) % b(v)],
  ]);
  const add = new Map([
    ['+',(a,b,v) => { const left = a(v), right = b(v); return left === undefined ? right : right === undefined ? left : left + right; }],
    ['-',(a,b,v) => (a(v) ?? 0) - (b(v) ?? 0)],
  ]);
  const numeric = new Map([
    ['<',(a,b,v) => a(v) < b(v)], ['<=',(a,b,v) => a(v) <= b(v)],
    ['>',(a,b,v) => a(v) > b(v)], ['>=',(a,b,v) => a(v) >= b(v)],
  ]);
  const equality = new Map([
    ['==',(a,b,v) => a(v) == b(v)], ['!=',(a,b,v) => a(v) != b(v)],
    ['===',(a,b,v) => a(v) === b(v)], ['!==',(a,b,v) => a(v) !== b(v)],
  ]);
  const and = new Map([['&&',(a,b,v) => a(v) && b(v)]]);
  const or = new Map([['||',(a,b,v) => a(v) || b(v)]]);
  const product = () => chain(unary, multiply);
  const sum = () => chain(product, add);
  const compare = () => chain(sum, numeric);
  const equal = () => chain(compare, equality);
  const both = () => chain(equal, and);
  function condition() {
    const test = chain(both, or);
    if (!take('?')) return test;
    const yes = condition();
    expect(':');
    const no = condition();
    return values => test(values) ? yes(values) : no(values);
  }
  try {
    const predicate = condition();
    return at === tokens.length ? values => Boolean(predicate(values)) : () => fallback;
  } catch {
    return () => fallback;
  }
}

function effectValue(value) {
  return value?.externalImage ?? value;
}

function makeEffect(path,p,onValue) {
  const row=document.createElement('label'), label=document.createElement('span');
  row.className='effect-control';
  label.textContent=p.label.split(/<br\b/i)[0].replace(/<[^>]*>/g,'').trim()||p.key;
  if (p.kind === 'file' || p.kind === 'directory') {
    row.classList.add('web-media-control');
    const selection = document.createElement('span');
    const picker = document.createElement('button'), clear = document.createElement('button');
    selection.className = 'web-media-selection';
    picker.type = clear.type = 'button';
    picker.className = clear.className = 'secondary';
    picker.textContent = p.kind === 'directory' ? 'Chọn thư mục' : 'Chọn tệp';
    clear.textContent = 'Bỏ chọn';
    clear.setAttribute('aria-label', 'Bỏ chọn ' + label.textContent);
    let current = typeof p.value === 'string' ? p.value : '';
    const display = (value) => {
      current = value;
      selection.textContent = value || 'Chưa chọn';
      clear.disabled = !value;
    };
    display(current);
    picker.addEventListener('click', async () => {
      picker.disabled = clear.disabled = true;
      try {
        const cmd = p.kind === 'directory' ? 'pickWebMediaFolder' :
          p.fileType === 'video' ? 'pickWebMediaVideo' : 'pickWebMediaImage';
        const reply = await command(cmd, {path, properties: {[p.key]: null}});
        const selected = reply?.webMediaSelection?.[p.key];
        if (webControlPath !== path || typeof selected !== 'string') return;
        display(selected);
        onValue(p.key, selected);
      } finally {
        picker.disabled = false;
        clear.disabled = !current;
      }
    });
    clear.addEventListener('click', async () => {
      picker.disabled = clear.disabled = true;
      try {
        const reply = await command('setWebProperty', {path, properties: {[p.key]: ''}});
        if (!reply?.ok || webControlPath !== path) return;
        display('');
        onValue(p.key, '');
      } finally {
        picker.disabled = false;
        clear.disabled = !current;
      }
    });
    row.append(label, selection, picker, clear);
    return row;
  }
  if (p.kind === 'usershortcut') {
    row.classList.add('scene-texture-control');
    const kind = document.createElement('select'), target = document.createElement('input');
    const apply = document.createElement('button');
    for (const [value, text] of [['','Chưa gán'],['file','Mở tệp'],['directory','Mở thư mục'],['web','Mở trang web'],['cmd','Chạy lệnh']]) {
      kind.add(new Option(text, value));
    }
    kind.setAttribute('aria-label', 'Loại lối tắt');
    kind.value = p.value?.kind || '';
    target.type = 'text';
    target.maxLength = 2048;
    target.setAttribute('aria-label', 'Đích của lối tắt');
    target.value = p.value?.target || '';
    const refreshTarget = () => {
      target.hidden = !kind.value;
      target.placeholder = kind.value === 'web' ? 'https://example.com' : kind.value === 'cmd' ? '' : 'C:\\…';
    };
    refreshTarget();
    kind.addEventListener('change', refreshTarget);
    apply.type = 'button';
    apply.className = 'secondary';
    apply.textContent = 'Lưu lối tắt';
    apply.addEventListener('click', async () => {
      apply.disabled = true;
      try {
        const value = kind.value ? {kind: kind.value, target: target.value.trim()} : '';
        const reply = await command('setSceneShortcut', {path, properties: {[p.key]: value}});
        if (reply?.ok && webControlPath === path) onValue(p.key, value);
      } finally {
        apply.disabled = false;
      }
    });
    row.append(label, kind, target, apply);
    return row;
  }
  const input=document.createElement(p.kind==='combo'?'select':'input');
  const sceneTexture=p.kind==='scenetexture';
  const textProperty=p.kind==='textinput'||sceneTexture;
  input.dataset.property=p.key;
  if(p.kind==='combo'){
    p.choices.forEach((item,index)=>input.add(new Option(item.label,String(index))));
    input.value=String(p.choices.findIndex(item=>item.value===p.value));
  } else if(p.kind==='bool'){
    input.type='checkbox';input.checked=p.value;
  } else if(p.kind==='color'){
    input.type='color';input.value=rgbHex(p.value);
  } else if(textProperty){
    input.type='text';input.maxLength=1024;input.value=effectValue(p.value);
    if(sceneTexture){
      input.placeholder='materials/ảnh.tex';
      input.title='Đường dẫn tương đối của ảnh trong project';
    }
  } else {
    input.type='range';input.min=p.min;input.max=p.max;input.step=p.step;input.value=p.value;
  }
  row.append(label,input);
  if(sceneTexture){
    row.classList.add('scene-texture-control');
    const pick = document.createElement('button');
    pick.type = 'button';
    pick.className = 'secondary';
    pick.textContent = 'Chọn tệp';
    pick.addEventListener('click', async () => {
      pick.disabled = true;
      const reply = await command('pickSceneTexture',{path,properties:{[p.key]:null}});
      pick.disabled = false;
      const file = reply?.sceneTextureSelection?.[p.key];
      if(webControlPath !== path || typeof file !== 'string') return;
      input.value = file;
      onValue(p.key,file);
    });
    row.append(pick);
  }
  let output=null;
  if(p.kind==='slider'){output=document.createElement('output');output.textContent=String(p.value);row.append(output);}
  const changed=(immediate)=>{
    if(output)output.textContent=input.value;
    const value=p.kind==='bool'?input.checked:p.kind==='color'?rgbTriplet(input.value):
      p.kind==='combo'?p.choices[Number(input.value)]?.value:textProperty?input.value:input.valueAsNumber;
    if(value!==undefined){
      onValue(p.key,value);
      saveEffect(path,p.key,value,immediate);
    }
  };
  if(p.kind==='slider'||p.kind==='color')input.addEventListener('input',()=>changed(false));
  input.addEventListener('change',()=>changed(true));
  return row;
}

async function loadWebControls(){
  const path=isWeb(selected)?selected:'';
  if(path===webControlPath)return;
  webControlPath=path;
  const request=++webControlRequest, controls=$('#web-controls'), note=$('#web-controls-note');
  controls.replaceChildren();
  if(!path)return;
  note.textContent='Đang đọc thuộc tính…';
  const chunks = [];
  let pageOffset = 0, pageToken = '';
  while (pageOffset !== null) {
    const page = await command('webPropertiesPage', {path, pageOffset, pageToken});
    if (request !== webControlRequest) return;
    if (!page || typeof page.pageChunk !== 'string' || !page.pageToken ||
        (pageToken && page.pageToken !== pageToken) ||
        (page.nextPageOffset !== null && (!Number.isSafeInteger(page.nextPageOffset) || page.nextPageOffset <= pageOffset))) {
      note.textContent = 'Không đọc được thuộc tính của nền.';
      return;
    }
    chunks.push(page.pageChunk);
    pageOffset = page.nextPageOffset;
    pageToken = page.pageToken;
  }
  let reply;
  try { reply = JSON.parse(chunks.join('')); }
  catch { note.textContent = 'Không đọc được thuộc tính của nền.'; return; }
  const properties=reply.webProperties||[];
  const values = new Map(properties.map(p => [p.key,effectValue(p.value)]));
  const refresh = () => {
    for (const {row, show, disable} of rows) {
      row.hidden = !show(values);
      if (disable) row.disabled = disable(values);
    }
  };
  const onValue = (key,value) => { values.set(key,value); refresh(); };
  const rows = [];
  let container = controls;
  const layout = (reply.webLayout || []).map(item => ({ ...item, layout: true }));
  for (const p of [...properties, ...layout].sort((a,b) => a.order - b.order)) {
    if (p.layout && p.kind === 'groupend') { container = controls; continue; }
    let row, disable;
    if (!p.layout) {
      row = makeEffect(path,p,onValue);
      if (p.noneditable || p.disabledcondition) {
        const fieldset = document.createElement('fieldset');
        fieldset.className = 'effect-fieldset';
        fieldset.append(row);
        row = fieldset;
        disable = p.noneditable ? () => true : compileDisplayCondition(p.disabledcondition, false);
      }
      container.append(row);
    } else if (p.kind === 'group') {
      row = document.createElement('details');
      const heading = document.createElement('summary');
      heading.textContent = p.label;
      row.append(heading);
      controls.append(row);
      container = row;
    } else {
      row = document.createElement(p.kind === 'title' ? 'h4' : 'p');
      row.textContent = p.label;
      container.append(row);
    }
    rows.push({ row, show: compileDisplayCondition(p.condition), disable });
  }
  if (properties.length) {
    const reset = document.createElement('button');
    reset.type = 'button';
    reset.className = 'secondary full';
    reset.textContent = 'Khôi phục thiết lập';
    reset.addEventListener('click', async () => {
      reset.disabled = true;
      for (const [id, timer] of pendingEdits) {
        if (JSON.parse(id)[0] !== path) continue;
        clearTimeout(timer);
        pendingEdits.delete(id);
      }
      const reply = await command('resetWallpaperProperties', { path });
      if (selected !== path) return;
      if (!reply) { reset.disabled = false; return; }
      resetPath = path;
      renderSceneRevision();
    });
    controls.append(reset);
  }
  refresh();
  note.textContent=reply.wallpaperKind==='application'?'Feather yêu cầu xác nhận trước khi chạy tệp EXE.':reply.webSkipped?'Bỏ qua '+reply.webSkipped+' thuộc tính ngoài phạm vi.':!rows.length?'Nền này không có hiệu ứng chỉnh được.':'';
}

async function addWeb(cmd,fields={}){
  const reply=await command(cmd,fields,'Đã thêm nền vào thư viện.');
  if(reply?.webPath)setSelected(reply.webPath);
}

function bindWebControls(){
  $('#import-web').addEventListener('click',()=>addWeb('pickWeb'));
  $('#discover-web').addEventListener('click',async()=>{
    $('#web-picker').hidden=false;
    const list=$('#web-sources'), status=$('#web-discovery-status'), add=$('#add-discovered');
    list.replaceChildren();add.disabled=true;status.textContent='Đang tìm trong thư viện Steam…';
    const reply=await command('discoverWeb');
    for(const entry of reply?.webSources||[])list.add(new Option(entry.title+(entry.kind==='scene'?' (Scene)':entry.kind==='video'?' (Video)':entry.kind==='application'?' (Application)':' (Web)'),entry.path));
    add.disabled=!list.options.length;
    status.textContent=list.options.length?'':reply?'Không tìm thấy nền Wallpaper Engine đã tải.':'Không đọc được thư viện Steam.';
    if(list.options.length)list.focus();
  });
  $('#web-picker').addEventListener('submit',event=>{
    event.preventDefault();
    const path=$('#web-sources').value;
    if(path)addWeb('openWeb',{path});
  });
}

let lastSceneError = '';
function renderSceneRevision() {
  const note = $('#scene-revision');
  const active = ['scene-local', 'native-scene', 'web-local', 'we-video', 'native-video'].includes(state?.activeBackend) && state.assignment === selected;
  note.hidden = !active;
  if (resetPath && resetPath === selected && (!active || !state.wallpaperSettingsPending)) {
    resetPath = '';
    webControlPath = '';
    loadWebControls();
  }
  if (!active) { lastSceneError=''; return; }
  if (state.wallpaperSettingsError) {
    note.textContent = 'Cập nhật nền thất bại. Feather giữ thiết lập đã lưu.';
    const error = JSON.stringify([selected,state.workerGeneration,state.wallpaperPersistedRevision,state.wallpaperSettingsError]);
    if (error !== lastSceneError) {
      lastSceneError = error;
      webControlPath = '';
      loadWebControls();
    }
  } else {
    lastSceneError = '';
    note.textContent = state.wallpaperSettingsPending ? 'Đang cập nhật nền…' : '';
  }
}
