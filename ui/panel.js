(() => {
  // Opening ui/panel.html in a plain browser must still lay out, so the bridge is optional.
  const tauri = window.__TAURI__;
  const core = tauri ? tauri.core : { invoke: async (cmd) => { throw new Error('no-bridge:' + cmd); } };
  const evt = tauri ? tauri.event : { listen: async () => () => {} };

  const el = (id) => document.getElementById(id);
  const log = el('log');
  const input = el('text');

  const PRESETS = [
    { id: 'groq', name: 'Groq — سريع جدًا', baseUrl: 'https://api.groq.com/openai/v1', model: 'llama-3.3-70b-versatile', hint: 'console.groq.com ← API Keys', vision: 'has vision models', speed: 'الأَسرع' },
    { id: 'google', name: 'Google AI Studio — Gemini', baseUrl: 'https://generativelanguage.googleapis.com/v1beta/openai', model: 'gemini-2.5-flash', hint: 'aistudio.google.com ← Get API key', vision: 'has vision models', speed: 'سريع' },
    { id: 'deepseek', name: 'DeepSeek', baseUrl: 'https://api.deepseek.com/v1', model: 'deepseek-chat', hint: 'platform.deepseek.com ← API Keys', vision: 'text only', speed: 'سريع — و«reasoner» يتأخر' },
    { id: 'moonshot', name: 'Kimi (Moonshot)', baseUrl: 'https://api.moonshot.ai/v1', model: 'kimi-k2.6', hint: 'platform.moonshot.ai ← API Keys', vision: 'some models see images', speed: 'متوسط' },
    { id: 'xai', name: 'xAI Grok', baseUrl: 'https://api.x.ai/v1', model: 'grok-4.20-0309-non-reasoning', hint: 'console.x.ai ← API Keys', vision: 'has vision models', speed: 'سريع — والاسم الذي فيه reasoning يتأخر' },
    { id: 'cerebras', name: 'Cerebras — أسرع استنتاج', baseUrl: 'https://api.cerebras.ai/v1', model: 'llama-3.1-70b', hint: 'cloud.cerebras.ai ← API Keys', vision: 'text only', speed: 'الأَسرع' },
    { id: 'mistral', name: 'Mistral AI', baseUrl: 'https://api.mistral.ai/v1', model: 'mistral-large-latest', hint: 'console.mistral.ai ← API Keys', vision: 'has vision models', speed: 'متوسط' },
    { id: 'openrouter', name: 'OpenRouter — موديلات كثيرة', baseUrl: 'https://openrouter.ai/api/v1', model: 'google/gemini-2.5-flash', hint: 'openrouter.ai ← Keys', vision: 'depends on model', speed: 'حسب الموديل' },
    { id: 'custom', name: 'مخصص (رابطك)', baseUrl: '', model: '', hint: 'رابطك أنت — ما عدا OpenAI', vision: 'depends', speed: '' },
  ];

  const PERSONA_TONE = {
    rabeen: '🧊 رزين',
    nashit: '⚡ نشِط',
    naeis: '😴 ناعس',
  };

  // rate/pitch mirrors voice::tone() in Rust so the device voice keeps the same persona.
  const TONE = { rabeen: [-1, 0], nashit: [3, 2], naeis: [-4, -3] };

  const TASKS = {
    sum: { ask: 'لخّص ما تراه أمامك في ثلاث نقاط قصيرة، وأهم نقطة أولًا.' },
    translate: { ask: 'ترجم النص الظاهر أمامك: إلى العربية إن كان إنجليزيًا، وإلى الإنجليزية إن كان عربيًا.' },
    reply: { ask: 'اكتب ردًا جاهزًا أنسخه وألصقه، مبنيًا على النص الظاهر أمامك، بلا مقدّمات.' },
    explain: { ask: 'اشرح ما تراه أمامك نقطة نقطة بأسلوب مبسّط وعملي.' },
  };

  const isMobileUA = /android|iphone|ipad|mobile/i.test(navigator.userAgent);

  // بنية اللوحة: قائمة جانبية برقم، والاسم والعنوان يظهرون في الشريط
  const SECTIONS = {
    home: { n: '٠١', name: 'الرئيسية', title: 'فقاعة Hali فوق شاشتك.' },
    voice: { n: '٠٢', name: 'الصوت', title: 'صوت Hali: صوتك أنت، لا صوت افتراضي.' },
    tasks: { n: '٠٣', name: 'المهام', title: 'تشير عليها، Hali يسأل عنها.' },
    memory: { n: '٠٤', name: 'الذاكرة', title: 'يذكر ما تخبّره له.' },
    setup: { n: '٠٥', name: 'الإعدادات', title: 'مزوّدك ومفتاحك، على جهازك.' },
  };

  function showSection(key) {
    const sec = SECTIONS[key] ? key : 'home';
    document.body.dataset.sec = sec;
    el('sectionName').textContent = SECTIONS[sec].name;
    el('eyebrow').textContent = SECTIONS[sec].n + ' · ' + SECTIONS[sec].name;
    el('secTitle').textContent = SECTIONS[sec].title;
    for (const btn of document.querySelectorAll('#rail button')) {
      btn.classList.toggle('on', btn.dataset.sec === sec);
    }
    if (sec === 'voice') probeVoice();
  }

  function toast(text, kind) {
    const box = el('toast');
    if (!box) return;
    box.textContent = text;
    box.dataset.kind = kind || 'ok';
    box.hidden = false;
    clearTimeout(toast.timer);
    toast.timer = setTimeout(() => {
      box.hidden = true;
    }, 4200);
  }

  const state = {
    cfg: {
      baseUrl: '',
      model: '',
      persona: 'rabeen',
      autoSpeak: false,
      gaming: false,
      screenOn: false,
      memoryOn: true,
      micOn: false,
      micGain: 100,
      shortcut: 'Ctrl+Alt+Space',
    },
    screen: false,
    screenSeeded: false,
    busy: false,
    stream: null,
    image: null,
    imageName: '',
    pendingTask: null,
    warnedVoice: false,
    probedVoice: false,
  };

  const isDesktop = () => (state.cfg.platform || (isMobileUA ? 'mobile' : 'desktop')) !== 'mobile';

  if (isMobileUA) document.body.dataset.platform = 'mobile';

  // The engine measures the provider in milliseconds; the owner reads seconds.
  function secs(ms) {
    if (!ms || ms < 1) return '—';
    return (ms / 1000).toFixed(1) + ' ث';
  }

  function line(kind, text) {
    const node = document.createElement('div');
    node.className = 'msg ' + kind;
    node.textContent = text;
    log.appendChild(node);
    log.scrollTop = log.scrollHeight;
    return node;
  }

  function setState(next) {
    document.body.dataset.state = next;
    const words = {
      idle: 'المحرّك عزم — جاهز',
      listening: 'يسمعك الآن…',
      screen: 'يمسك شاشتك',
      reading: 'يقرأ الصورة',
      thinking: 'يحلل',
      speaking: 'يتكلم',
      error: 'خطأ',
    };
    el('statusLine').textContent = words[next] || next;
    const color = next === 'error' ? 'var(--rose)' : next === 'idle' ? 'var(--accent)' : 'var(--amber)';
    el('dot').style.background = color;
    el('dot').style.boxShadow = '0 0 8px ' + color;
    el('stop').hidden = next === 'idle' || next === 'error';
  }

  function busy(on) {
    state.busy = on;
    el('send').disabled = on;
    el('send').textContent = on ? '…' : '↵';
    for (const chip of document.querySelectorAll('#tasks button')) chip.disabled = on;
    setState(on ? 'thinking' : 'idle');
  }

  /* ---------------- speech ---------------- */

  function isArabic(text) {
    let ar = 0;
    let en = 0;
    for (const ch of text) {
      if (/[؀-ۿ]/.test(ch)) ar += 1;
      else if (/[A-Za-z]/.test(ch)) en += 1;
    }
    return ar >= en;
  }

  function deviceSpeak(text, persona) {
    const synth = window.speechSynthesis;
    if (!synth) {
      if (!state.warnedVoice) {
        state.warnedVoice = true;
        line('note', 'جهازك ما يعطي صوتًا من داخل التطبيق — عزم يكتب ردوده فقط.');
      }
      return;
    }
    synth.cancel();
    const utter = new SpeechSynthesisUtterance(text);
    const arabic = isArabic(text);
    utter.lang = arabic ? 'ar-SA' : 'en-US';
    const tone = TONE[persona] || TONE.rabeen;
    utter.rate = Math.min(1.6, Math.max(0.6, 1 + tone[0] * 0.12));
    utter.pitch = Math.min(1.6, Math.max(0.5, 1 + tone[1] * 0.12));
    const voices = synth.getVoices() || [];
    const want = arabic ? 'ar' : 'en';
    const match = voices.find((v) => (v.lang || '').toLowerCase().startsWith(want));
    if (match) utter.voice = match;
    if (arabic && !match) {
      line('note', isMobileUA
        ? 'ما فيه صوت عربي في الجهاز — أضفه من الإعدادات ← اللغة ← تحويل النص إلى كلام، وإلا ستُقرأ العربية بحروف إنجليزية.'
        : 'ما فيه صوت عربي على الجهاز — سيُقرأ بحرف إنجليزي. ثبّت حزمة العربية لتسمع نايف.');
    }
    utter.onstart = () => setState('speaking');
    utter.onend = () => {
      if (document.body.dataset.state === 'speaking') setState('idle');
    };
    utter.onerror = () => setState('idle');
    synth.speak(utter);
  }

  async function say(text, persona) {
    if (!text) return;
    const voice = state.cfg.voice || {};
    if (voice.ready) {
      try {
        await core.invoke('speak_text', { text, persona: persona || state.cfg.persona });
        return;
      } catch (error) {
        line('note', 'النطق المحلي: ' + String(error));
      }
    }
    deviceSpeak(text, persona || state.cfg.persona);
  }

  /* ---------------- push-to-talk ---------------- */

  // التسجيل يعمل بالضغط فقط: لا مستمع في الخلفية، ولا عيّنة تبقى في الذاكرة بعد الإرسال.
  const ears = { stream: null, rec: null, nodes: null, chunks: [], mime: '', started: 0, cap: null, cancelled: false };

  const EAR_SAY = {
    'azm-mic-off': 'بطاقة «المايك» مطفأة — فعّلها من الإعدادات.',
    'azm-ear-none': 'لا محرّك تحويل جاهز: شغّل خادم الصوت أو اضبط مفتاح Groq.',
    'azm-ear-off': 'خادم الصوت المحلي مطفأ الآن — ردّ على نفسه أو استبدله.',
    'azm-ear-silent': 'ما سمع المحرّك كلامًا — قرّب المايك أو ارفع الحساسية.',
    'azm-ear-empty': 'لم يصل صوت إلى المحرّك.',
    'azm-ear-large': 'التسجيل أطول مما يحمله المحرّك.',
    'azm-ear-b64': 'تلف التسجيل وهو يُقرأ — اضغط وسجّل مقطعًا أقصر.',
    'azm-ear-503': 'خادم صوتك يقول إن المحوّل عنده مطفأ — شغّله بـ faster-whisper.',
    'azm-ear-413': 'التسجيل كبير جدًا للمزوّد.',
    'azm-ear-401': 'المزوّد رفض المفتاح.',
    'azm-ear-403': 'المزوّد يمنع هذا المسار.',
    'azm-ear-429': 'المزوّد مكدّس الآن — أعد المحاولة بعد لحظة.',
  };

  function earSay(code) {
    const raw = String(code || '').replace(/^Error:\s*/, '').trim();
    if (EAR_SAY[raw]) return EAR_SAY[raw];
    const status = raw.match(/azm-ear-(\d{3})/);
    if (status) return 'المزوّد ردّ ' + status[1] + ' على طلب التحويل.';
    if (raw.indexOf('azm-ear-') === 0) return 'التحويل الصوتي: ' + raw;
    return raw || 'سبب غير معروف';
  }

  const engineName = (via) => (via === 'sidecar' ? 'خادم صوتك المحلي' : via === 'groq' ? 'Groq whisper' : '');

  function toBase64(blob) {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onerror = () => reject(new Error('azm-ear-empty'));
      reader.onload = () => resolve(String(reader.result || '').split(',').pop());
      reader.readAsDataURL(blob);
    });
  }

  function dropMic() {
    clearTimeout(ears.cap);
    // stop() يُخرج آخر قطعة ثم يستدعي onstop، فلا تقطع المخزن قبل التسليم.
    if (ears.rec && ears.rec.state !== 'inactive') {
      try { ears.rec.stop(); } catch (error) { /* already closed */ }
    }
    if (ears.stream) for (const track of ears.stream.getTracks()) track.stop();
    if (ears.nodes && ears.nodes.ctx) ears.nodes.ctx.close().catch(() => {});
    ears.stream = null;
    ears.rec = null;
    ears.nodes = null;
    paintMic();
  }

  function cancelMic() {
    ears.cancelled = true;
    dropMic();
  }

  function paintMic() {
    const btn = el('mic');
    if (!btn) return;
    const stt = state.cfg.stt || {};
    const armed = isDesktop() && !!state.cfg.micOn;
    btn.hidden = !armed;
    const recording = !!ears.stream;
    btn.dataset.arm = recording ? 'ready' : armed ? (stt.ready ? 'ready' : 'dead') : 'idle';
    btn.classList.toggle('rec', recording);
    btn.textContent = recording ? '⏹ أرسل' : '🎙 تكلّم';
    btn.title = recording
      ? 'انتهيت؟ اضغط لتحويل كلامك إلى سؤال'
      : !armed
        ? 'فعّل المايك من بطاقات الإعدادات'
        : !stt.ready
          ? 'لا محرّك تحويل جاهز — ' + (stt.note || '')
          : 'اضغط وتكلّم — ' + engineName(stt.via);
  }

  async function toggleMic() {
    if (ears.stream) {
      dropMic();
      setState('idle');
      return;
    }
    const stt = state.cfg.stt || {};
    if (!state.cfg.micOn) {
      showSection('setup');
      toast('المايك مطفأ من بطاقة «المايك».', 'bad');
      line('note', EAR_SAY['azm-mic-off']);
      return;
    }
    if (!isDesktop()) return;
    if (!stt.ready) {
      showSection('setup');
      toast(earSay('azm-ear-none'), 'bad');
      line('note', (stt.note || earSay('azm-ear-none')));
      return;
    }
    if (state.busy) {
      line('note', 'أنا منشغل بردّ — اضغط «إيقاف» أولًا.');
      return;
    }
    if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia || !window.MediaRecorder) {
      line('note', 'الويبفيو هذا لا يعطي ميكروفونًا — حدّث WebView2 من إعدادات ويندوز.');
      return;
    }
    let stream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({
        audio: { echoCancellation: true, noiseSuppression: true },
      });
    } catch (error) {
      const blocked = error && /denied|notallowed|permission/i.test(error.name + ' ' + error.message);
      line(
        'note',
        blocked
          ? 'ويندوز يمنع التطبيق من المايك: الإعدادات ← الخصوصية ← الميكروفون.'
          : 'المايك ما فتح: ' + ((error && error.name) || error)
      );
      toast(blocked ? 'المايك محجوب بإعدادات الخصوصية.' : 'المايك ما فتح.', 'bad');
      return;
    }
    ears.mime = ['audio/webm;codecs=opus', 'audio/webm', 'audio/ogg;codecs=opus', 'audio/mp4']
      .find((type) => window.MediaRecorder.isTypeSupported(type)) || '';
    ears.chunks = [];
    ears.started = Date.now();
    let source = stream;
    if (window.AudioContext || window.webkitAudioContext) {
      // الحساسية تضاعف مستوى الإشارة قبل أن تتحول إلى سؤال — مقبض حقيقي لا زينة.
      const ctx = new (window.AudioContext || window.webkitAudioContext)();
      const shaper = ctx.createGain();
      shaper.gain.value = Math.max(0.6, Math.min(2.2, (state.cfg.micGain || 100) / 100));
      const out = ctx.createMediaStreamDestination();
      ctx.createMediaStreamSource(stream).connect(shaper);
      shaper.connect(out);
      ears.nodes = { ctx, shaper };
      source = out.stream;
    }
    try {
      ears.rec = ears.mime ? new MediaRecorder(source, { mimeType: ears.mime }) : new MediaRecorder(source);
    } catch (error) {
      line('note', 'المسجّل لا يقبل صيغة الصوت هذه: ' + ((error && error.name) || error));
      if (ears.nodes) ears.nodes.ctx.close().catch(() => {});
      ears.nodes = null;
      for (const track of stream.getTracks()) track.stop();
      return;
    }
    ears.stream = stream;
    ears.rec.ondataavailable = (event) => {
      if (event.data && event.data.size) ears.chunks.push(event.data);
    };
    ears.rec.onstop = deliver;
    ears.rec.start();
    ears.cap = setTimeout(() => {
      if (ears.stream) dropMic();
    }, 45000);
    setState('listening');
    paintMic();
    toast('أسجل — تكلّم، ثم اضغط «أرسل».');
  }

  async function deliver() {
    const blob = new Blob(ears.chunks, { type: ears.mime || 'audio/webm' });
    const seconds = Math.max(0.4, (Date.now() - ears.started) / 1000);
    ears.chunks = [];
    if (ears.cancelled) {
      ears.cancelled = false;
      setState('idle');
      line('note', 'ألغيت التسجيل — لم أرسل شيئًا.');
      return;
    }
    setState('thinking');
    if (blob.size < 200) {
      setState('idle');
      line('note', 'المقطع كان صامتًا أو أقصر من أن يُقرأ — جرّب «' + Math.round(seconds * 10) / 10 + 'ث»؟');
      return;
    }
    try {
      const out = await core.invoke('listen', { audio: await toBase64(blob), mime: ears.mime || 'audio/webm' });
      const text = String(out.text || '').trim();
      setState('idle');
      if (!text) {
        line('note', 'المحرّك رّد بلا كلام (' + engineName(out.via) + ').');
        return;
      }
      line('note', 'سمعتُ ' + Math.round(seconds) + 'ث بـ' + engineName(out.via) + ': ' + text);
      await ask(text, state.screen);
    } catch (error) {
      setState('idle');
      line('note', earSay(error));
      toast(earSay(error), 'bad');
    }
  }

  /* ---------------- paint ---------------- */

  function stat(ok, big, small, fallback) {
    return '<b>' + (ok ? big : '✕') + '</b>' + (ok ? small : fallback || '');
  }

  // أي مصدر صوت يُسمع الآن — يكتب الحقيقة، بما فيها سبب الرجوع للنايف
  function voiceNote(voice, clone) {
    if (voice.via === 'clone') {
      return 'صوتك المستنسخ من عيّناتك (' + (clone.model || 'XTTS-v2') + ') عبر ' + (clone.url || voice.url || 'خادم جهازك') + '.';
    }
    if (!isDesktop()) {
      return 'على الجوال صوت جهازك بنفس نبرة الشخصية — الاستنسخة تحتاج خادم الصوت على كمبيوتر.';
    }
    if (voice.via === 'sapi') {
      return 'نايف (Naayf) المحلي: ' + (clone.note || 'خادم الصوت المستنسخ ما رّد — شغّله لتسمع صوتك.');
    }
    if (window.speechSynthesis) {
      return 'Hali يقرأ على صوت جهازك الآن — ما فيه نايف ولا خادم استنساخ على هذا الجهاز.';
    }
    return 'ما فيه مصدر صوت محلي جاهز — شغّل خادم الاستنساخ أو ثبّت صوتًا عربيًا في النظام.';
  }

  // اسأل المحرك عن خادم صوتك المستنسخ — يحدّث البطاقة ولا يعطّل اللوحة لو مطفأ
  async function probeVoice() {
    if (!isDesktop()) return;
    try {
      state.cfg.voice = Object.assign(state.cfg.voice || {}, await core.invoke('voice_probe'));
      state.probedVoice = true;
    } catch (error) {
      state.cfg.voice = Object.assign(state.cfg.voice || {}, {
        clone: { ready: false, note: 'المحرك ما ردّ: ' + String(error) },
      });
    }
    paint();
  }

  function paintNotes() {
    const box = el('notes');
    if (!box) return;
    const list = state.cfg.noteList || [];
    box.innerHTML = '';
    if (!list.length) {
      const empty = document.createElement('p');
      empty.className = 'noteEmpty';
      empty.textContent = 'لا ملاحظات بعد. اللي تخزّنه هنا يحضر مع عزم في ردوده القادمة.';
      box.appendChild(empty);
      return;
    }
    for (const note of list) {
      const item = document.createElement('div');
      item.className = 'noteItem';
      const text = document.createElement('span');
      text.textContent = note.text;
      const drop = document.createElement('button');
      drop.className = 'mini';
      drop.title = 'احذفها';
      drop.textContent = '✕';
      drop.addEventListener('click', async () => {
        const keep = list.filter((n) => n !== note).map((n) => n.text);
        try {
          await core.invoke('clear_notes');
          for (const one of keep) {
            state.cfg = Object.assign(state.cfg, await core.invoke('save_note', { text: one }));
          }
        } catch (error) {
          line('note', 'ما حذف: ' + String(error));
        }
        paint();
      });
      item.appendChild(text);
      item.appendChild(drop);
      box.appendChild(item);
    }
  }

  function paintImg() {
    const tag = el('imgTag');
    if (!tag) return;
    tag.hidden = !state.image;
    if (state.image) {
      const kb = Math.round((state.image.length / 1024) * 10) / 10;
      el('imgName').textContent = (state.imageName || 'صورة') + ' · ' + kb + 'KB';
    }
  }

  // كل بطاقة تكتب حالتها الحقيقية: المفتاح يغيّر الإعداد، والسطر يقول ماذا سيصير.
  function paintCaps() {
    const cap = (boxId, noteId, on, live, off) => {
      const box = el(boxId);
      if (box) box.checked = !!on;
      const note = el(noteId);
      if (!note) return;
      note.textContent = (on ? 'يعمل · ' : 'متوقف · ') + (on ? live : off);
      note.classList.toggle('live', !!on);
      note.classList.toggle('dead', !on);
    };
    cap('capScreen', 'capScreenNote', state.cfg.screenOn, 'تُلتقط مع كل سؤال', 'تُرسل فقط حين تضغط «شاشة»');
    cap('capMemory', 'capMemoryNote', state.cfg.memoryOn, 'ملاحظاتك تُقرأ مع السؤال', 'ملاحظاتك مطوية عن السؤال');
    cap('capSpeak', 'capSpeakNote', state.cfg.autoSpeak, 'يقرأ كل رد', 'لا يقرأ إلا بالطلب');
    cap('capGaming', 'capGamingNote', state.cfg.gaming, 'رد من سطر بصوت عالٍ', 'ردود عادية على الشاشة');
    const stt = state.cfg.stt || {};
    const sttNote = el('capSttNote');
    if (sttNote) {
      const engine = engineName(stt.via);
      sttNote.textContent = !state.cfg.micOn
        ? 'متوقف · الزر مخفي حتى تفتحه'
        : stt.ready
          ? 'يعمل · ' + engine + ' — اضغط وتكلّم'
          : 'المايك مفتوح لكن ' + (stt.note || 'لا محرّك تحويل');
      sttNote.classList.toggle('live', !!state.cfg.micOn && !!stt.ready);
      sttNote.classList.toggle('dead', !state.cfg.micOn);
      sttNote.classList.toggle('warn', !!state.cfg.micOn && !stt.ready);
    }
    const gain = el('micGain');
    if (gain) {
      gain.value = String(state.cfg.micGain || 100);
      gain.disabled = !state.cfg.micOn;
      el('gainVal').textContent = Math.round(state.cfg.micGain || 100) + '٪';
      el('gainRow').classList.toggle('off', !state.cfg.micOn);
    }
    paintMic();
  }

  function paint() {
    document.body.dataset.platform = state.cfg.platform || (isMobileUA ? 'mobile' : 'desktop');
    document.body.dataset.setup = state.cfg.missing ? '1' : '0';
    el('warn').textContent = state.cfg.missing || '';
    el('baseUrl').value = state.cfg.baseUrl || '';
    el('model').value = state.cfg.model || '';
    el('voiceUrl').value = state.cfg.voiceUrl || '';
    el('shortcut').value = state.cfg.shortcut || 'Ctrl+Alt+Space';
    el('screen').classList.toggle('on', state.screen);
    el('speak').classList.toggle('on', !!state.cfg.autoSpeak);
    el('gaming').classList.toggle('on', !!state.cfg.gaming);
    if (!state.screenSeeded) {
      // البطاقة هي الافتراضي المحفوظ، ورقاقة «شاشة» فوق سؤال واحد فقط.
      state.screen = !!state.cfg.screenOn;
      state.screenSeeded = true;
    }
    paintCaps();
    el('attachBtn').classList.toggle('on', !!state.image);
    for (const chip of document.querySelectorAll('#personas button')) {
      chip.classList.toggle('on', chip.dataset.persona === (state.cfg.persona || 'rabeen'));
    }

    const blind = state.cfg.provider && state.cfg.provider.vision === false;
    for (const id of ['screen', 'attachBtn']) {
      el(id).dataset.blind = blind ? '1' : '0';
      el(id).title = blind
        ? 'الموديل الحالي ما يشوف الصور — بدّله من الإعدادات'
        : id === 'screen'
          ? 'يلتقط شاشتك ويرسلها مع سؤالك'
          : 'صورة من جهازك يسأل عنها عزم';
    }

    const memory = state.cfg.memory || {};
    el('statMemory').innerHTML = stat(
      memory.loaded,
      memory.entries || 0,
      'مدخل معرفة' + (memory.doors ? ' · ' + memory.doors + ' باب' : ''),
      'لا ملف معرفة لعزم'
    );
    const voice = state.cfg.voice || {};
    const clone = voice.clone || {};
    const viaName = { clone: 'مستنسخ', file: 'ملف', sapi: 'NAAYF', device: 'جهاز' }[voice.via] || '—';
    el('statVoice').innerHTML = voice.ready
      ? stat(true, viaName, voice.via === 'clone' ? clone.label || 'صوتك من عيّناتك'
        : voice.via === 'sapi' ? 'عربي + إنجليزي بنفس النبرة'
        : 'صوت النظام')
      : stat(!!window.speechSynthesis, 'جهاز', isDesktop() ? 'صوت النظام بدل SAPI' : 'صوت أندرويد');
    el('voiceSource').textContent = voiceNote(voice, clone);
    const provider = state.cfg.provider || {};
    el('statProvider').innerHTML =
      '<b>' + (provider.model ? (provider.hasKey ? '✓' : '⚙') : '✕') + '</b>' +
      (provider.model
        ? provider.model + (state.cfg.inherited ? ' · من عزم' : provider.hasKey ? ' · مفتاح' : ' · بلا مفتاح')
        : 'غير مضبوط');
    el('statCapture').innerHTML = isDesktop()
      ? stat(state.cfg.capture && state.cfg.capture.ready, 'GDI', 'لقطة محلية')
      : '<b>✕</b>على الجوال: أرفق صورة';

    el('noteCount').textContent = state.cfg.notes || 0;
    paintNotes();
    paintImg();
  }

  async function pushSettings() {
    try {
      const next = await core.invoke('save_settings', {
        baseUrl: el('baseUrl').value,
        model: el('model').value,
        persona: state.cfg.persona,
        autoSpeak: !!state.cfg.autoSpeak,
        shortcut: el('shortcut').value,
        voiceUrl: el('voiceUrl').value,
        gaming: state.cfg.gaming,
        screenOn: !!state.cfg.screenOn,
        micOn: !!state.cfg.micOn,
        micGain: Number(state.cfg.micGain) || 100,
        quietNotes: !state.cfg.memoryOn,
      });
      state.cfg = Object.assign(state.cfg, next);
      paint();
    } catch (error) {
      line('note', 'ما حفظ: ' + String(error));
    }
  }

  function seedPresets() {
    const box = el('preset');
    for (const p of PRESETS) {
      const opt = document.createElement('option');
      opt.value = p.id;
      opt.textContent = p.name;
      box.appendChild(opt);
    }
    box.addEventListener('change', () => {
      const hit = PRESETS.find((p) => p.id === box.value);
      if (!hit) return;
      el('baseUrl').value = hit.baseUrl;
      el('model').value = hit.model;
      const fine = el('presetVision');
      fine.dataset.vision = hit.vision;
      fine.title = 'رؤية الصور: ' + hit.vision + (hit.speed ? ' · السرعة: ' + hit.speed : '');
      fine.textContent =
        'رؤية الصور عند هذا المزوّد: ' + hit.vision + (hit.speed ? ' · السرعة: ' + hit.speed : '') + '.';
    });
  }

  /* ---------------- asking ---------------- */

  async function ask(text, useScreen) {
    if (!text || state.busy) return;
    input.value = '';
    line('me', text);
    state.stream = null;
    const withScreen = !!useScreen && isDesktop();
    const image = state.image;
    busy(true);
    if (withScreen || image) setState('reading');
    try {
      await core.invoke('ask', { text, withScreen, image });
    } catch (error) {
      if (!state.stream) line('note', 'لم يصل رد: ' + String(error));
      busy(false);
    }
  }

  async function send(event) {
    if (event) event.preventDefault();
    await ask(input.value.trim(), state.screen);
  }

  async function runTask(key, opts) {
    const task = TASKS[key];
    if (!task || state.busy) return;
    if (!state.image && !isDesktop()) {
      if (opts && opts.skipPicker) return;
      state.pendingTask = key;
      line('note', 'هذه المهمة تحتاج صورة على الجوال — اختر صورة وأنا أبدأ.');
      el('attach').click();
      return;
    }
    if (!state.image && isDesktop()) {
      state.screen = true;
      paint();
    }
    await ask(task.ask, !state.image);
  }

  function appendDelta(part) {
    if (!state.stream) state.stream = line('ai', '');
    state.stream.textContent += part;
    log.scrollTop = log.scrollHeight;
  }

  async function saveNote() {
    const box = el('note');
    const text = box.value.trim();
    if (!text) return;
    try {
      state.cfg = Object.assign(state.cfg, await core.invoke('save_note', { text }));
      box.value = '';
      paint();
    } catch (error) {
      line('note', 'ما حفظت الملاحظة: ' + String(error));
    }
  }

  /* ---------------- boot ---------------- */

  async function boot() {
    let greeted = false;
    seedPresets();
    showSection(document.body.dataset.sec || 'home');

    try {
      state.cfg = Object.assign(state.cfg, await core.invoke('status'));
    } catch (error) {
      line('note', 'الفقاعة ما اتصلت بالمحرك: ' + String(error));
    }
    document.body.dataset.platform = state.cfg.platform || (isMobileUA ? 'mobile' : 'desktop');
    paint();

    const hot = state.cfg.shortcutState || {};
    const keys = hot.keys || state.cfg.shortcut || 'Ctrl+Alt+Space';
    const call = hot.active === false
      ? ''
      : '<br />نادِ من أي برنامج: ' + keys;
    const ear = state.cfg.stt || {};
    const shout = state.cfg.micOn && ear.ready
      ? '<br />بستناك تضغط 🎙 وتنادي على Hali'
      : '';
    log.innerHTML = isDesktop()
      ? '<div class="msg empty"><b>Hali فوق شاشتك · المحرّك عزم</b>اكتب سؤالك أو اضغط الميكروفون، أو فعّل «شاشة» ليسأل عن اللي قدامك، أو اختر مهمة من القسم الثالث.' +
        call +
        shout +
        '</div>'
      : '<div class="msg empty"><b>Hali معك</b>اكتب سؤالك، أو أرفق «صورة» وسألك عنها، أو اختر مهمة جاهزة.<br />النطق بصوت جهازك، بنفس نبرة سطح المكتب.</div>';

    await Promise.all([
      evt.listen('azm://status', ({ payload }) => {
        if (!payload) return;
        if (payload.s === 'idle' && state.busy) return;
        setState(payload.s);
      }),
      evt.listen('azm://delta', ({ payload }) => {
        if (payload && payload.t) appendDelta(payload.t);
      }),
      evt.listen('azm://answer', ({ payload }) => {
        if (!payload || !payload.t) return;
        const where = state.image ? 'صورة + ' : state.screen ? 'شاشة + ' : '';
        const meta = document.createElement('span');
        meta.className = 'meta';
        meta.textContent =
          where +
          payload.t.length +
          ' حرف · أول حرف ' +
          secs(payload.firstMs) +
          ' · المجموع ' +
          secs(payload.totalMs) +
          (payload.retried ? ' · على موديل سريع' : '');
        if (state.stream) {
          state.stream.textContent = payload.t;
          if (payload.blocked) state.stream.classList.add('blocked');
          state.stream.appendChild(meta);
          state.stream = null;
        } else {
          const node = line('ai', payload.t);
          if (payload.blocked) node.classList.add('blocked');
          node.appendChild(meta);
        }
        log.scrollTop = log.scrollHeight;
        busy(false);
        if (!payload.speak) return;
        // Windows owns its engines; the phone has none in Rust, so the WebView speaks.
        if (isDesktop()) setState('speaking');
        else deviceSpeak(payload.t, (state.cfg && state.cfg.persona) || 'rabeen');
      }),
      evt.listen('azm://error', ({ payload }) => {
        const m = 'خطأ: ' + (payload && payload.m ? payload.m : 'غير معروف');
        line('note', m);
        toast(m, 'bad');
        busy(false);
        setState('error');
      }),
      evt.listen('azm://need-setup', ({ payload }) => {
        showSection('setup');
        toast((payload && payload.m) || 'أكمل الإعدادات أول', 'bad');
        busy(false);
      }),
      evt.listen('azm://notice', ({ payload }) => {
        if (!payload || !payload.m) return;
        line('note', payload.m);
        toast(payload.m);
      }),
      evt.listen('azm://speaking', ({ payload }) => {
        if (payload && payload.on) setState('speaking');
        else if (document.body.dataset.state === 'speaking') setState('idle');
        if (!payload || payload.on) return;
        const voice = state.cfg.voice || {};
        if (payload.via) voice.via = payload.via;
        if (payload.via === 'clone') voice.ready = true;
        state.cfg.voice = voice;
        if (payload.fallback) toast('الاستنسخة ما رّدّت (' + payload.fallback + ') — نطقتُ بنايف.', 'bad');
        paint();
      }),
      evt.listen('azm://voice', ({ payload }) => {
        if (!payload) return;
        state.cfg.voice = payload;
        paint();
      }),
      evt.listen('azm://stt', ({ payload }) => {
        if (!payload) return;
        state.cfg.stt = payload;
        paint();
      }),
      evt.listen('azm://visibility', ({ payload }) => {
        if (!payload || !payload.open) return;
        setTimeout(() => input.focus(), 60);
        // الترحيب يُسمَع مرة في الجلسة، ويُشغَّل كملف جاهز لا باستدعاء محرك.
        if (greeted || !isDesktop() || !state.cfg.autoSpeak) return;
        greeted = true;
        core.invoke('say_line', { line: 'welcome' }).catch(() => {});
      }),
    ]);

    el('ask').addEventListener('submit', send);
    el('close').addEventListener('click', () => core.invoke('close_panel'));
    for (const btn of document.querySelectorAll('#rail button')) {
      btn.addEventListener('click', () => showSection(btn.dataset.sec));
    }
    el('save').addEventListener('click', async () => {
      const key = el('key').value.trim();
      if (key) {
        try {
          state.cfg = Object.assign(state.cfg, await core.invoke('save_key', { key }));
          el('key').value = '';
        } catch (error) {
          line('note', 'المفتاح ما حفظ: ' + String(error));
        }
      }
      await pushSettings();
      line('note', 'حفظت. ' + (state.cfg.missing || 'كل شي جاهز.'));
    });
    el('stop').addEventListener('click', () => {
      if (ears.stream) cancelMic();
      core.invoke('stop_turn');
      if (window.speechSynthesis) window.speechSynthesis.cancel();
      busy(false);
    });
    el('screen').addEventListener('click', () => {
      state.screen = !state.screen;
      paint();
    });
    el('mic').addEventListener('click', () => toggleMic());
    el('gainRow').addEventListener('click', (event) => event.stopPropagation());
    el('gainRow').addEventListener('pointerdown', (event) => event.stopPropagation());
    el('micGain').addEventListener('input', () => {
      state.cfg.micGain = Number(el('micGain').value) || 100;
      el('gainVal').textContent = Math.round(state.cfg.micGain) + '٪';
      // التسجيل مفتوح الآن؟ اضبط المستوى فورًا بدل انتظار المقطع التالي.
      if (ears.nodes && ears.nodes.shaper) {
        ears.nodes.shaper.gain.value = Math.max(0.6, Math.min(2.2, state.cfg.micGain / 100));
      }
    });
    el('micGain').addEventListener('change', () => {
      pushSettings();
      line('note', 'حساسية الالتقاط ' + Math.round(state.cfg.micGain) + '٪ — تُطبَّق على كل تسجيل بعد الآن.');
    });
    el('speak').addEventListener('click', () => {
      state.cfg.autoSpeak = !state.cfg.autoSpeak;
      paint();
      pushSettings();
    });
    el('gaming').addEventListener('click', () => {
      state.cfg.gaming = !state.cfg.gaming;
      paint();
      pushSettings();
      line(
        'note',
        state.cfg.gaming
          ? 'وضع الألعاب: ردّ من سطر، يُقرأ بصوت عالٍ، واللوحة تختفي بعد الرد.'
          : 'رجعنا للوضع العادي.'
      );
    });
    el('attachBtn').addEventListener('click', () => el('attach').click());
    el('imgDrop').addEventListener('click', () => {
      state.image = null;
      state.imageName = '';
      el('attach').value = '';
      paint();
    });
    const CAPS = {
      capScreen: () => {
        state.cfg.screenOn = el('capScreen').checked;
        state.screen = state.cfg.screenOn;
      },
      capMemory: () => {
        state.cfg.memoryOn = el('capMemory').checked;
      },
      capSpeak: () => {
        state.cfg.autoSpeak = el('capSpeak').checked;
      },
      capGaming: () => {
        state.cfg.gaming = el('capGaming').checked;
      },
      capStt: () => {
        state.cfg.micOn = el('capStt').checked;
        if (!state.cfg.micOn && ears.stream) cancelMic();
      },
    };
    for (const id in CAPS) {
      el(id).addEventListener('change', async () => {
        CAPS[id]();
        paint();
        await pushSettings();
      });
    }
    el('startChat').addEventListener('click', () => {
      el('text').focus();
    });
    el('attach').addEventListener('change', (event) => {
      const file = event.target.files && event.target.files[0];
      if (!file) return;
      if (!/^image\//.test(file.type || '')) {
        line('note', 'الملف ليس صورة: ' + file.name);
        return;
      }
      const reader = new FileReader();
      reader.onerror = () => line('note', 'ما قدرت أقرأ الملف.');
      reader.onload = () => {
        const data = String(reader.result || '');
        if (data.length > 6800000) {
          line('note', 'الصورة كبيرة (' + Math.round(data.length / 1048576) + 'MB) — جرّب أصغر.');
          return;
        }
        state.image = data;
        state.imageName = file.name;
        paint();
        const task = state.pendingTask;
        state.pendingTask = null;
        if (task) runTask(task, { skipPicker: true });
        else line('note', 'أرفقتها — اسأل Hali عنها الآن.');
      };
      reader.readAsDataURL(file);
    });
    for (const chip of document.querySelectorAll('#tasks button')) {
      chip.addEventListener('click', () => runTask(chip.dataset.task));
    }
    el('noteSave').addEventListener('click', saveNote);
    el('note').addEventListener('keydown', (event) => {
      if (event.key === 'Enter') {
        event.preventDefault();
        saveNote();
      }
    });
    el('notesClear').addEventListener('click', async () => {
      try {
        state.cfg = Object.assign(state.cfg, await core.invoke('clear_notes'));
        paint();
        line('note', 'فرّغت ملاحظات الفقاعة.');
      } catch (error) {
        line('note', 'ما فرّغ: ' + String(error));
      }
    });

    for (const chip of document.querySelectorAll('#personas button')) {
      chip.addEventListener('click', () => {
        state.cfg.persona = chip.dataset.persona;
        paint();
        pushSettings();
        say('تمام، أنا ' + PERSONA_TONE[chip.dataset.persona].replace(/^\S+\s/, ''), chip.dataset.persona);
      });
    }
    el('voiceUrl').addEventListener('change', async () => {
      await pushSettings();
      await probeVoice();
    });
    el('testVoice').addEventListener('click', async () => {
      await probeVoice();
      say(
        isDesktop()
          ? 'هذا صوت Hali — المستنسخ من عيّناتك إن كان خادمك شغالًا، ونايف إن لم يكن.'
          : 'هذا صوت Hali على جهازك، بنفس النبرة.',
        state.cfg.persona
      );
    });
    el('testScreen').addEventListener('click', async () => {
      const out = await core.invoke('probe_screen');
      line(
        'note',
        out.ok
          ? 'لقطة نجحت: ' + out.width + '×' + out.height + ' · ' + Math.round(out.chars / 1024) + 'KB'
          : 'لقطة فشلت: ' + out.error
      );
    });

    document.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') {
        if (ears.stream) {
          cancelMic();
          setState('idle');
          return;
        }
        core.invoke('close_panel');
      }
      if (
        event.key === 'Enter' &&
        !event.shiftKey &&
        document.activeElement !== input &&
        document.activeElement !== el('note')
      ) {
        input.focus();
      }
    });

    if (window.speechSynthesis) window.speechSynthesis.onvoiceschanged = () => paint();

    // اللوحة تفتح حيث تركها صاحبها: الشريط وقائمة الأرقام كلاهما مقبض تحريك،
    // والأزرار فوقهما تبقى أزرارًا لأن السحب يتخطّاها. وعلى الجوال النافذة واحدة
    // وملء الشاشة، فلا معنى لمقبض تحريك هناك.
    if (isDesktop()) {
      window.makeDraggable(el('barHandle'), 'panel');
      window.makeDraggable(el('rail'), 'panel');
    } else {
      el('barHandle').removeAttribute('title');
    }

    setTimeout(() => input.focus(), 120);
  }

  boot();
})();
