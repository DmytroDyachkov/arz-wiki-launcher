// ARZ Wiki Launcher — интерфейс. Работает без сборщика: API Tauri берём из window.__TAURI__.
const T = window.__TAURI__;
const invoke = T ? T.core.invoke : async () => { throw new Error('Нет Tauri (открыто в браузере)'); };
const $ = (s) => document.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];
// Экономия трафика: лаунчер не выходит в интернет. Картинки из сети запрещаем политикой, чтобы не грузились даже из сохранённых данных.
const SAVER = localStorage.getItem('arzSaver') === '1';
if (SAVER) {
  const m = document.createElement('meta');
  m.httpEquiv = 'Content-Security-Policy';
  m.content = "img-src 'self' data: asset: http://asset.localhost";
  document.head.prepend(m);
  document.documentElement.classList.add('saver');
}
// Действие, которому нужен интернет: в режиме экономии объясняем и предлагаем выключить его
function needNet(st) {
  if (!SAVER) return false;
  if (st) setStatus(st, 'Включена экономия трафика: лаунчер не выходит в интернет.', 'err');
  toast('saver', 'info', 'Включена экономия трафика', 'Для этого лаунчеру нужен интернет.', { label: 'Выключить экономию', run: () => setSaver(false) }, 8000);
  return true;
}
async function setSaver(on) {
  try { await invoke('saver_set', { on }); } catch (e) { toast('saver', 'err', 'Не удалось переключить режим', String(e)); $('#ui-saver').checked = SAVER; return; }
  localStorage.setItem('arzSaver', on ? '1' : '0');
  sessionStorage.setItem('arzSaverToast', on ? '1' : '0');
  location.reload();
}
const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));

// Все настройки из концепта. flag — что получает игра; unv — ключ найден в чужом коде, официально не подтверждён.
const OPTIONS = [
  { group: 'Графика', items: [
    { key: 'hdr', label: 'Поддержка HDR', flag: '-allow_hdr', help: 'Включает вывод в HDR-режиме на мониторах с HDR. В официальном лаунчере это опция hdrResolution. На обычном мониторе толку нет.' },
    { key: 'grass', label: 'Доп. растительность', flag: '-enable_grass', help: 'Добавляет траву и кусты на землю. Красивее, но съедает FPS на слабых ПК.' },
    { key: 'new_textures', label: 'Новые текстуры', flag: '-trees_new', help: 'Новые модели деревьев и улучшенная графика. Влияет и на файлы: из манифеста берётся вариант «future» вместо обычного, поэтому после включения стоит проверить файлы.' },
    { key: 'windowed', label: 'Запуск в окне', flag: '-window', help: 'Игра запускается в окне, а не на весь экран. Удобно, чтобы быстро переключаться на браузер или Discord.' },
    { key: 'old_window', label: 'Старый оконный режим', flag: '-old_window', unv: true, help: 'Старый способ оконного режима (ключ -old_window). Помогает, если новый оконный режим мерцает или неверно масштабирует. Нельзя вместе с «Запуск в окне».' },
    { key: 'modern_scale', label: 'Современное масштабирование', flag: '-modern_scale', help: 'Корректное масштабирование интерфейса игры на широких мониторах и больших разрешениях (ключ -modern_scale).' },
    { key: 'ui_optimize', label: 'Оптимизация интерфейсов', flag: '-t', unv: true, help: 'Облегчённый режим для слабых ПК: меньше нагрузки от интерфейсов. В официальном лаунчере, вероятно, это опция shitPc (ключ -t).' },
  ]},
  { group: 'Игра', items: [
    { key: 'preload', label: 'Предзагрузка', flag: '-ldo', help: 'Игра заранее загружает модели и текстуры. Дольше заходит, но меньше подлагиваний и «прозрачных» домов во время игры. Нужно 8 ГБ ОЗУ и больше.' },
    { key: 'new_auth', label: 'Новая авторизация', flag: '-auth_cef_enable', help: 'Новое окно входа в аккаунт (на CEF, как в браузере) вместо старого диалога SA-MP.' },
    { key: 'test_branch', label: 'Тестовая ветка', flag: 'CDN /staging', unv: true, help: 'Файлы берутся из тестовой ветки (staging) — там новые обновления до релиза. Обычно нужен пароль сервера (-z). Может работать нестабильно.' },
    { key: 'dialog_ids', label: 'Показывать ID диалогов', flag: '-show_dialog_ids', unv: true, help: 'Показывает номер (ID) каждого диалогового окна. Нужно авторам скриптов и биндеров, игрокам — нет.' },
    { key: 'disable_cef', label: 'Отключить libcef.asi', flag: 'файл', help: 'Переименовывает libcef.asi в libcef.asi.off перед запуском (обратно — когда выключите). Без него не грузятся браузерные интерфейсы Аризоны: помогает при вылетах из-за CEF, но часть меню пропадёт.' },
    { key: 'd3dx9_43', label: 'Патч D3DX9 25 ⇒ 43', flag: '-use_d3dx9_43', unv: true, help: 'Игра использует более новую библиотеку d3dx9_43 вместо d3dx9_25. Помогает при вылетах с ошибкой d3dx9_25.dll на новых Windows.' },
  ]},
  { group: 'Система', items: [
    { key: 'check_base', label: 'Проверка базовых файлов', flag: 'перед запуском', help: 'Перед каждым запуском сверяет файлы в корне папки игры (gta_sa.exe, samp.dll и т.д.) с официальным манифестом и предупреждает, если что-то изменено.' },
    { key: 'auto_clean', label: 'Автоочистка', flag: 'перед запуском', help: 'Перед запуском удаляет логи (*.log) и дампы падений (*.dmp) в папке игры и в moonloader. Ваши скрипты и настройки не трогает.' },
    { key: 'high_priority', label: 'Высокий приоритет gta_sa.exe', flag: 'Windows', help: 'Ставит игре высокий приоритет процессора. Может прибавить FPS, если в фоне что-то работает.' },
    { key: 'kill_hung', label: 'Закрывать зависшую GTA', flag: 'перед запуском', help: 'Перед запуском закрывает «висящие» gta_sa.exe и enb.exe, из-за которых игра пишет, что уже запущена.' },
    { key: 'fix_registry', label: 'Фикс реестра SAMP/GameUX', flag: 'реестр', help: 'Записывает ник и путь к игре в HKCU\\Software\\SAMP и исправляет запись GameUX, из-за которой Windows долго «думает» перед стартом игры. Только ваш раздел реестра, права администратора не нужны.' },
    { key: 'tray', label: 'Сворачивать в трей', flag: 'лаунчер', help: 'После запуска игры лаунчер прячется в трей (возле часов). Открыть — клик по значку.' },
  ]},
];

// Запоминаем последние удачные ответы: если интернет пропал, показываем их, а не пустой экран
// в экономии трафика убираем из сохранённых данных ссылки на картинки, чтобы окно даже не пыталось их грузить
const noNetImg = (v) => (Array.isArray(v) ? v.map(noNetImg) : v && typeof v === 'object'
  ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, (k === 'image' || k === 'icon') && typeof x === 'string' && /^https?:/i.test(x) ? '' : noNetImg(x)])) : v);
const cache = {
  get: (k) => { try { const c = JSON.parse(localStorage.getItem('arzCache.' + k)); return SAVER && c ? { at: c.at, v: noNetImg(c.v) } : c; } catch (e) { return null; } },
  set: (k, v) => { try { localStorage.setItem('arzCache.' + k, JSON.stringify({ at: Date.now(), v })); } catch (e) {} },
};
const clock = (ms) => new Date(ms).toLocaleTimeString('ru', { hour: '2-digit', minute: '2-digit' });
// Битая картинка: прячем её (под ней остаётся номер, буква или цвет карточки)
document.addEventListener('error', (e) => { if (e.target.tagName === 'IMG' && !e.target.id) e.target.remove(); }, true);

// ---------- уведомления ----------
// id не даёт показать одно и то же дважды; action = { label, run }
function toast(id, kind, title, text = '', action = null, ms = 8000) {
  let el = document.querySelector(`.toast[data-id="${id}"]`);
  if (!el) { el = document.createElement('div'); el.dataset.id = id; $('#toasts').appendChild(el); }
  el.className = 'toast ' + kind;
  el.innerHTML = `<i class="toast-ic">${{ ok: '✓', err: '!', info: 'i', promo: '★' }[kind] || 'i'}</i>
    <div class="grow"><b>${esc(title)}</b>${text ? `<span>${esc(text)}</span>` : ''}</div>
    ${action ? `<button class="toast-act">${esc(action.label)}</button>` : ''}<button class="toast-x" title="Скрыть">✕</button>`;
  el.querySelector('.toast-x').onclick = () => el.remove();
  if (action) el.querySelector('.toast-act').onclick = () => { el.remove(); action.run(); };
  clearTimeout(el._t);
  if (ms) el._t = setTimeout(() => el.remove(), ms);
}
const toastHide = (id) => document.querySelector(`.toast[data-id="${id}"]`)?.remove();

const state = { settings: null, servers: [], pings: {}, selected: null, filter: 'all', feed: null, official: null };
// Настройки вида лаунчера живут на этом ПК (не в файле настроек игры)
const ui = { get: (k, d) => { const v = localStorage.getItem('arzUi.' + k); return v == null ? d : v === '1'; }, set: (k, v) => localStorage.setItem('arzUi.' + k, v ? '1' : '0') };

// ---------- подсказки «?» ----------
const tip = $('#tip');
document.addEventListener('mouseover', (e) => {
  const h = e.target.closest('.help');
  if (!h) { tip.hidden = true; return; }
  tip.textContent = h.dataset.help;
  tip.hidden = false;
  const r = h.getBoundingClientRect();
  const left = Math.min(r.left, window.innerWidth - 340);
  tip.style.left = Math.max(8, left) + 'px';
  const top = r.bottom + 8;
  tip.style.top = (top + tip.offsetHeight > window.innerHeight ? r.top - tip.offsetHeight - 8 : top) + 'px';
});

// ---------- адрес ссылки в углу, как в браузере ----------
document.addEventListener('mouseover', (e) => {
  const u = e.target.closest ? e.target.closest('[data-url], [data-ad]') : null, bar = $('#linkbar');
  if (!u) { bar.classList.remove('on'); return; }
  bar.textContent = (u.dataset.url || u.dataset.ad).replace(/[?&]utm_.*$/, '');
  bar.classList.add('on');
});
document.documentElement.addEventListener('mouseleave', () => $('#linkbar').classList.remove('on'));

// ---------- вкладки и ссылки ----------
$$('.tab').forEach((b) => b.addEventListener('click', () => {
  $$('.tab').forEach((x) => x.classList.toggle('active', x === b));
  $$('.page').forEach((p) => p.classList.toggle('active', p.id === 'page-' + b.dataset.tab));
  $('.content').scrollTop = 0;
}));
// Настройки — выезжающая справа панель
function drawer(open) {
  $('#drawer').classList.toggle('open', open);
  $('#drawer-veil').hidden = !open;
  if (open) loadGameCfg();
}
document.addEventListener('click', (e) => {
  const d = e.target.closest('[data-drawer]');
  if (d) drawer(d.dataset.drawer === 'open');
});
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') drawer(false); });
document.addEventListener('click', (e) => {
  const g = e.target.closest('[data-goto]');
  if (g) { const b = document.querySelector(`.tab[data-tab="${g.dataset.goto}"]`); if (b) b.click(); }
});
$$('.tab').forEach((b) => b.addEventListener('click', () => { document.body.dataset.page = b.dataset.tab; }));
document.body.dataset.page = 'home';
document.addEventListener('click', (e) => {
  const u = e.target.closest('[data-url]');
  if (u) { e.preventDefault(); openUrl(u.dataset.url); }
});
function openUrl(url) {
  if (T && T.opener) T.opener.openUrl(url).catch(() => {});
}

function setStatus(el, text, kind = '') { el.textContent = text; el.className = 'status ' + kind; }
const fmtMB = (b) => (b / 1048576).toFixed(b > 104857600 ? 0 : 1).replace('.', ',') + ' МБ';

// ---------- настройки ----------
async function loadSettings() {
  state.settings = await invoke('get_settings');
  const s = state.settings;
  $('#nick').value = s.nick || '';
  $('#ui-photo').checked = ui.get('photo', true);
  $('#ui-snow').checked = ui.get('snow', true);
  $('#ui-tray').checked = !!s.opts.tray_close;
  applySimple();
  $('#ui-payday').checked = !!s.payday_notify;
  $('#ui-saver').checked = !!s.opts.saver;
  // настройки перенесли с другого ПК или поменяли снаружи — приводим окно в соответствие
  if (!!s.opts.saver !== SAVER) { localStorage.setItem('arzSaver', s.opts.saver ? '1' : '0'); location.reload(); }
  $('#ui-promo').checked = ui.get('promoNotify', true);
  $('#ui-scrnotify').checked = ui.get('scriptNotify', true);
  $('#ui-srvup').checked = ui.get('srvUpNotify', true);
  drawFoot();
  renderBuilds();
  $('#mini-nick').value = s.nick || '';
  document.body.classList.toggle('mode-mini', s.ui_mode === 'mini');
  $('#game-dir').value = s.game_dir || '';
  $('#upd-dir').textContent = s.game_dir || 'не выбрана';
  $('#mem').value = String(s.mem || 2048);
  $('#cdn').value = String(s.cdn || 0);
  $('#srv-pass').value = s.server_password || '';
  renderOptions();
  renderAccounts();
}

let saveTimer;
function saveSettings() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(async () => {
    try {
      await invoke('save_settings', { settings: state.settings });
      setStatus($('#set-status'), 'Сохранено', 'ok');
      updatePreview();
    } catch (e) { setStatus($('#set-status'), 'Не сохранилось: ' + e, 'err'); }
  }, 250);
}

function renderOptions() {
  const s = state.settings;
  $('#opts').innerHTML = OPTIONS.map((g) => `
    <div class="card"><div class="card-head"><span>${g.group}</span></div>
    ${g.items.map((o) => `
      <label class="opt">
        <span class="switch"><input type="checkbox" data-opt="${o.key}" ${s.opts[o.key] ? 'checked' : ''}><span></span></span>
        <span class="opt-label">${esc(o.label)}${o.unv ? '<span class="tag-unv" title="Ключ взят из открытых источников, официально не подтверждён">?</span>' : ''}
          <div class="opt-key">${esc(o.flag)}</div></span>
        <span class="help" data-help="${esc(o.help)}">?</span>
      </label>`).join('')}
    </div>`).join('');
  $$('[data-opt]').forEach((cb) => cb.addEventListener('change', () => {
    s.opts[cb.dataset.opt] = cb.checked;
    // -window и -old_window вместе нельзя
    if (cb.checked && cb.dataset.opt === 'windowed') s.opts.old_window = false;
    if (cb.checked && cb.dataset.opt === 'old_window') s.opts.windowed = false;
    if (cb.dataset.opt === 'new_textures') setTimeout(() => setStatus($('#set-status'), 'Текстуры переключены. Откройте «Файлы» → «Проверить все файлы», чтобы докачать нужный вариант.', 'ok'), 400);
    $$('[data-opt]').forEach((x) => { x.checked = !!s.opts[x.dataset.opt]; });
    saveSettings();
  }));
}

$('#game-dir').addEventListener('change', (e) => {
  state.settings.game_dir = e.target.value.trim(); $('#upd-dir').textContent = state.settings.game_dir; saveSettings();
  // папка активной сборки меняется вместе с этим полем — перечитываем список
  setTimeout(async () => { state.settings.builds = (await invoke('get_settings')).builds; renderBuilds(); }, 700);
});
$('#mem').addEventListener('change', (e) => { state.settings.mem = +e.target.value; saveSettings(); });
$('#cdn').addEventListener('change', (e) => { state.settings.cdn = +e.target.value; saveSettings(); });
$('#srv-pass').addEventListener('change', (e) => { state.settings.server_password = e.target.value; saveSettings(); });
$('#nick').addEventListener('input', (e) => { state.settings.nick = e.target.value.trim(); $('#mini-nick').value = e.target.value; syncAccount(); setStatus($('#play-status'), 'Готово к запуску игры'); saveSettings(); });
$('#game-dir-pick').addEventListener('click', async () => {
  const dir = await T.dialog.open({ directory: true, title: 'Папка с gta_sa.exe' });
  if (dir) { $('#game-dir').value = dir; $('#game-dir').dispatchEvent(new Event('change')); }
});
$('#game-dir-detect').addEventListener('click', async () => {
  const dir = await invoke('detect_game_dir');
  if (dir) { $('#game-dir').value = dir; $('#game-dir').dispatchEvent(new Event('change')); }
  else setStatus($('#set-status'), 'Официальный лаунчер не найден — укажите папку вручную', 'err');
});

// ---------- серверы ----------
async function loadServers(withPing = false) {
  if (SAVER) {
    const c = cache.get('servers');
    if (c && !state.servers.length) showServers(c.v);
    $('#srv-total').textContent = c ? `Экономия трафика · список на ${new Date(c.at).toLocaleDateString('ru')}` : 'Экономия трафика';
    if (!c) $('#srv-list').innerHTML = '<li class="no-net"><b>Список серверов ещё не загружался</b><span>Выключите экономию трафика в настройках хотя бы один раз — лаунчер запомнит список.</span></li>';
    renderSelected();
    return;
  }
  if (!state.servers.length) {
    const c = cache.get('servers');
    if (c) showServers(c.v); else $('#srv-total').textContent = 'Загрузка…';
  }
  clearTimeout(state.srvRetry);
  try {
    const r = await invoke('get_servers');
    cache.set('servers', r);
    showServers(r);
    if (state.offline) { state.offline = false; toastHide('net'); toast('net-ok', 'ok', 'Связь восстановлена', 'Список серверов снова обновляется.', null, 4000); loadFeed().catch(() => {}); loadOfficial().catch(() => {}); }
    if (withPing || !Object.keys(state.pings).length) pingAll();
  } catch (e) {
    console.warn('servers', e);
    state.offline = true;
    const c = cache.get('servers');
    $('#srv-total').textContent = c ? `Данные на ${clock(c.at)}` : 'Нет связи';
    toast('net', 'err', navigator.onLine ? 'Не получается связаться с Arizona RP' : 'Нет интернета',
      (c ? `Показываю список серверов на ${clock(c.at)}. ` : '') + 'Проверьте интернет или VPN. Повторю сам через 15 секунд.',
      { label: 'Повторить', run: () => loadServers(true) }, 0);
    renderSelected();
    if (!state.servers.length) $('#srv-list').innerHTML = '<li class="no-net"><b>Список серверов не загрузился</b><span>Проверьте интернет или VPN — лаунчер попробует ещё раз сам.</span></li>';
    state.srvRetry = setTimeout(() => loadServers(false), 15000);
  }
}
window.addEventListener('online', () => { if (!SAVER) loadServers(true); });
window.addEventListener('offline', () => { if (SAVER) return; state.offline = true; toast('net', 'err', 'Нет интернета', 'Проверьте подключение. Как только связь вернётся, лаунчер обновится сам.', null, 0); });

function showServers(r) {
    state.servers = r.servers;
    const total = r.servers.reduce((a, s) => a + s.online, 0);
    $('#srv-total').textContent = `${total.toLocaleString('ru')} игроков онлайн`;
    $('#tab-count').textContent = r.servers.length;
    countUp($('#hero-online'), total);
    drawHistory(r.servers);
    renderPromos();
    if (!state.selected) {
      state.selected = r.servers.find((s) => s.number === state.settings.last_server) || null;
    } else {
      state.selected = r.servers.find((s) => s.number === state.selected.number) || state.selected;
    }
    renderServers(); renderSelected(); fillServerSelect(); renderMini(); renderAccounts();
    promoNotify(); srvWatch(); renderEvents();
}

// ---------- логотипы серверов и акции ----------
// Пока логотип грузится, в кружке виден номер сервера
document.addEventListener('load', (e) => { if (e.target.matches && e.target.matches('.srv-ic img')) e.target.classList.add('in'); }, true);
const srvIcon = (x, cls = '') => `<span class="srv-ic ${cls}"><i>${x.number}</i>${x.icon ? `<img src="${esc(x.icon)}" alt="" loading="lazy">` : ''}</span>`;
// Акции сервера из API Аризоны: множитель опыта (x2/x4 PayDay) и доната
function promosOf(x) {
  const p = [];
  if (x.experience > 1) p.push({ k: 'pd' + x.experience, cls: 'pd', t: `x${x.experience} PayDay`, h: `Множитель опыта ×${x.experience} — по данным API Arizona RP` });
  if (x.donate > 1) p.push({ k: 'dn' + x.donate, cls: 'dn', t: `x${x.donate} донат`, h: `Множитель пополнения ×${x.donate} — по данным API Arizona RP` });
  return p;
}
const promoHtml = (x) => promosOf(x).map((p) => `<span class="promo-tag ${p.cls}" title="${esc(p.h)}">${esc(p.t)}</span>`).join('');
function renderPromos() {
  if (SAVER) { state.promoList = []; $('#promos').innerHTML = ''; $('#chip-promo').hidden = true; $('#payday-x').hidden = true; return; } // старые данные об акциях только запутают
  const by = {};
  state.servers.forEach((s) => promosOf(s).forEach((p) => { (by[p.k] = by[p.k] || { ...p, n: [] }).n.push(s); }));
  // общий множитель проекта, если по серверам он не указан
  const o = state.official || {};
  promosOf({ experience: o.experience, donate: o.donate }).forEach((p) => { if (!by[p.k]) by[p.k] = { ...p, n: state.servers }; });
  const list = Object.values(by), all = state.servers.length;
  const where = (p) => (p.n.length === all ? 'на всех серверах' : p.n.length <= 2 ? p.n.map((s) => s.name).join(', ') : `серверов: ${p.n.length}`);
  state.promoList = list.map((p) => ({ ...p, where: where(p) }));
  $('#promos').innerHTML = list.map((p) => `<button class="promo-tag big ${p.cls}" data-promo title="${esc(p.h)}">${esc(p.t)} · ${esc(where(p))}</button>`).join('');
  const any = state.servers.some((s) => promosOf(s).length);
  $('#chip-promo').hidden = !any;
  if (!any && state.filter === 'promo') { state.filter = 'all'; $$('#srv-filter .chip').forEach((x) => x.classList.toggle('active', x.dataset.f === 'all')); }
  const sel = state.selected && promosOf(state.selected).find((p) => p.cls === 'pd');
  $('#payday-x').hidden = !sel;
  if (sel) $('#payday-x').textContent = sel.t.split(' ')[0];
  // уведомляем только о новых акциях
  const key = list.map((p) => p.k).sort().join(','), was = localStorage.getItem('arzPromo') || '';
  if (key !== was) {
    localStorage.setItem('arzPromo', key);
    const fresh = list.filter((p) => !was.split(',').includes(p.k));
    if (fresh.length) toast('promo', 'promo', 'Сейчас акция: ' + fresh.map((p) => p.t).join(', '), fresh.map(where).join('; '), { label: 'Серверы', run: showPromoServers }, 12000);
  }
}
function showPromoServers() {
  document.querySelector('.tab[data-tab="servers"]').click();
  const c = $('#chip-promo'); (c.hidden ? document.querySelector('#srv-filter .chip') : c).click();
}
document.addEventListener('click', (e) => { if (e.target.closest('[data-promo]')) showPromoServers(); });

// Все серверы пингуются параллельно в Rust; результаты приходят событиями по мере готовности.
let pingTimer;
function onPing(p) {
  state.pings[p.number] = p;
  clearTimeout(pingTimer);
  pingTimer = setTimeout(() => { renderServers(); renderSelected(); }, 80);
}
if (T) T.event.listen('ping-result', ({ payload }) => onPing(payload));
function pingAll() {
  if (SAVER) return;
  const list = state.servers.map((s) => [s.number, s.host, s.port]);
  invoke('ping_servers', { list }).then((res) => res.forEach(onPing))
    .catch((e) => { $('#srv-total').textContent = 'пинг: ' + e; });
}

function pingHtml(n) {
  const p = state.pings[n];
  if (!p) return SAVER ? '<span class="ping" title="Экономия трафика: пинг не измеряется">—</span>' : '<span class="ping">…</span>';
  if (p.ms == null) return '<span class="ping bad" title="Сервер не ответил на пинг">—</span>';
  const cls = p.ms < 60 ? 'good' : p.ms < 120 ? 'mid' : 'bad';
  return `<span class="ping ${cls}" title="${p.method === 'samp' ? 'SA-MP query' : 'ICMP ping'}">${p.ms < 1 ? '&lt;1' : p.ms} мс</span>`;
}

function renderServers() {
  const s = state.settings;
  const q = $('#srv-search').value.trim().toLowerCase();
  let list = state.servers.filter((x) => !q || x.name.toLowerCase().includes(q) || String(x.number) === q);
  if (state.filter === 'fav') list = list.filter((x) => s.favorites.includes(x.number));
  if (state.filter === 'pin') list = list.filter((x) => s.pinned.includes(x.number));
  if (state.filter === 'promo') list = list.filter((x) => promosOf(x).length);
  list.sort((a, b) => (s.pinned.includes(b.number) - s.pinned.includes(a.number)) || a.number - b.number);
  const pinged = Object.values(state.pings).filter((p) => p.ms != null);
  const best = pinged.length > 3 ? pinged.reduce((a, b) => (b.ms < a.ms ? b : a)).number : null;
  $('#srv-list').innerHTML = list.map((x) => {
    const pct = x.maxplayers ? Math.min(100, Math.round((x.online / x.maxplayers) * 100)) : 0;
    const heat = pct >= 80 ? 'hot' : pct >= 50 ? 'warm' : 'cool';
    const fav = s.favorites.includes(x.number), pin = s.pinned.includes(x.number);
    return `<li class="srv ${heat} ${state.selected && state.selected.number === x.number ? 'selected' : ''}" data-n="${x.number}">
      <div class="srv-top">
        ${srvIcon(x)}
        <span class="srv-name">${esc(x.name)}${x.password ? ' 🔒' : ''}<small>№ ${x.number}${x.recommended ? ' · новичкам' : ''}</small></span>
        ${best === x.number ? '<span class="srv-tag best" title="Самый низкий пинг с вашего ПК">⚡</span>' : heat === 'hot' ? '<span class="srv-tag hot" title="Сервер почти заполнен">🔥</span>' : ''}
        <span class="srv-actions">
          <button class="pinbtn ${pin ? 'on' : ''}" data-pin="${x.number}" title="${pin ? 'Открепить' : 'Закрепить сверху'}">⤒</button>
          <button class="star ${fav ? 'on' : ''}" data-fav="${x.number}" title="${fav ? 'Убрать из избранного' : 'В избранное'}">★</button>
        </span>
      </div>
      <div class="srv-host"><span>${esc(x.host)}:${x.port}</span>${pingHtml(x.number)}</div>
      ${promosOf(x).length ? `<div class="srv-promos">${promoHtml(x)}</div>` : ''}
      <span class="bar"><i style="width:${pct}%"></i></span>
      <div class="srv-foot"><span>Онлайн: <b>${x.online}</b> / ${x.maxplayers}${x.queue ? ' · очередь ' + x.queue : ''}</span>
        <button class="srv-play" data-play="${x.number}">Играть</button></div>
    </li>`;
  }).join('') || '<li class="muted empty">Ничего не найдено</li>';
}

$('#srv-list').addEventListener('click', (e) => {
  const s = state.settings;
  const fav = e.target.closest('[data-fav]'), pin = e.target.closest('[data-pin]');
  const toggle = (arr, n) => (arr.includes(n) ? arr.splice(arr.indexOf(n), 1) : arr.push(n));
  if (fav) { toggle(s.favorites, +fav.dataset.fav); saveSettings(); renderServers(); srvWatch(); return; }
  if (pin) { toggle(s.pinned, +pin.dataset.pin); saveSettings(); renderServers(); return; }
  const li = e.target.closest('.srv');
  if (!li) return;
  state.selected = state.servers.find((x) => x.number === +li.dataset.n);
  s.last_server = state.selected.number; saveSettings();
  renderServers(); renderSelected(); renderMini();
  if (e.target.closest('[data-play]')) $('#play-btn').click();
});
$('#srv-search').addEventListener('input', renderServers);
$$('#srv-filter .chip').forEach((b) => b.addEventListener('click', () => {
  state.filter = b.dataset.f;
  $$('#srv-filter .chip').forEach((x) => x.classList.toggle('active', x === b));
  renderServers();
}));
$('#srv-refresh').addEventListener('click', () => loadServers(true));

function renderSelected() {
  const x = state.selected;
  $('.srv-card .dot').hidden = !x;
  if (!x) { $('#play-btn').disabled = true; return; }
  $('#play-btn').disabled = !!state.playBusy; // пока идёт запуск или обновление, кнопку не включаем
  $('#sel-meta').textContent = `${x.host}:${x.port}`;
  const p = state.pings[x.number];
  $('#sel-online').textContent = `${x.host}${p && p.ms != null ? ' · ' + (p.ms < 1 ? '<1' : p.ms) + ' мс' : ''}`;
  $('#sel-icon').innerHTML = srvIcon(x).replace(/^<span[^>]*>|<\/span>$/g, '');
  $('#sel-name').textContent = x.name;
  $('#sel-count').textContent = x.online;
  renderPromos();
  syncAccount();
  updatePreview();
}

async function updatePreview() {
  const x = state.selected;
  if (!x || !state.settings) return;
  $('#cmd-preview').textContent = await invoke('preview_command', { host: x.host, port: x.port, nick: currentNick() || 'Nick_Name' });
}

// ---------- запуск ----------
function currentNick() { return $('#nick').value.trim(); }

async function doLaunch(st, safe = false) {
  if (state.gameUpdating) { setStatus(st, 'Игра обновляется. Дождитесь конца загрузки.', 'err'); return false; }
  const x = state.selected;
  const nick = currentNick();
  if (!x) { setStatus(st, 'Выберите сервер', 'err'); return false; }
  if (!/^[A-Za-z0-9_\[\]\.\$@=()]{3,24}$/.test(nick)) { setStatus(st, 'Ник: 3–24 латинских символа, например Nick_Name', 'err'); return false; }
  try {
    if (state.settings.opts.check_base && !SAVER) {
      setStatus(st, 'Проверяю базовые файлы…');
      const r = await invoke('check_files', { onlyBase: true });
      if (r.changed.length && !await ask(`Изменено базовых файлов: ${r.changed.length} (${r.changed.slice(0, 5).map((c) => c.path).join(', ')}). Всё равно запустить?`, 'Запустить')) {
        setStatus(st, 'Запуск отменён. Скачайте файлы во вкладке «Файлы игры».', 'err');
        return false;
      }
    }
    setStatus(st, 'Запускаю…');
    const r = await invoke('launch_game', { host: x.host, port: x.port, nick, server: x.name, safe });
    setStatus(st, `Игра запущена (PID ${r.pid}).${r.notes.length ? '\n' + r.notes.join(' · ') : ''}`, 'ok');
    $('#cmd-preview').textContent = r.command;
    setTimeout(() => refreshKill().catch(() => {}), 3000);
    return true;
  } catch (e) {
    setStatus(st, String(e), 'err');
    return false;
  }
}

$('#play-btn').addEventListener('click', async () => {
  if (state.playBusy) return;
  state.playBusy = true;
  $('#play-btn').disabled = true;
  try { if (state.gameUpd) await updateGame(); else await doLaunch($('#play-status')); }
  finally { state.playBusy = false; $('#play-btn').disabled = !state.selected; }
});

// ---------- обновление игры вместо «Играть» ----------
// Лаунчер узнаёт метку версии списка файлов на CDN Аризоны (короткий запрос). Сменилась — сверяет сборку.
// Есть отличия — кнопка «Играть» становится «Обновить» и докачивает только их.
async function checkGameUpdate(force = false) {
  if (SAVER || !state.settings || state.gameUpdating) return;
  try { state.gameUpd = await invoke('game_update_check', { force }); } catch (e) { console.warn('game update', e); return; }
  drawPlay();
}
function drawPlay() {
  const u = state.gameUpd, b = $('#play-btn');
  b.classList.toggle('is-update', !!u);
  b.querySelector('b').textContent = u ? 'ОБНОВИТЬ' : 'ИГРАТЬ';
  b.title = u ? `Вышло обновление Аризоны. Скачаю только изменённые файлы с официального CDN: ${u.files} шт., ${fmtMB(u.bytes)}` : '';
  if (u && !state.gameUpdating) setStatus($('#play-status'), `Вышло обновление игры: ${fmtMB(u.bytes)}. Без него Аризона может не пустить на сервер.`);
  else if (!u && $('#play-status').textContent.startsWith('Вышло обновление игры')) setStatus($('#play-status'), 'Готово к запуску игры');
}
async function updateGame() {
  const u = state.gameUpd, st = $('#play-status');
  if (!u || needNet(st)) return;
  if (await invoke('game_count')) { setStatus(st, 'Сначала закройте игру: файлы запущенной игры не заменить.', 'err'); return; }
  state.gameUpdating = true;
  setStatus(st, 'Обновляю игру…');
  try {
    await invoke('download_files', { paths: u.paths, dir: null });
    state.gameUpdating = false;
    await checkGameUpdate(true);
    if (state.gameUpd) setStatus(st, `Обновилось не всё: осталось файлов ${state.gameUpd.files}. Нажмите «Обновить» ещё раз.`, 'err');
    else { setStatus(st, 'Игра обновлена. Можно играть', 'ok'); toast('gupd', 'ok', 'Игра обновлена', 'Скачаны только изменённые файлы с CDN Аризоны.', null, 5000); }
  } catch (e) {
    setStatus(st, 'Обновление не скачалось: ' + e, 'err');
  }
  state.gameUpdating = false;
  $('#dock-line').style.width = '0';
}
setInterval(() => checkGameUpdate(), 30 * 60000);

$('#play-safe').addEventListener('click', async () => {
  const b = $('#play-safe');
  b.disabled = true;
  if (await doLaunch($('#play-status'), true)) toast('safe', 'info', 'Игра запущена без скриптов', 'Не вылетает? Значит, виноват скрипт: отключайте их по одному во вкладке «Сборки». MoonLoader вернётся сам, когда закроете игру.', null, 15000);
  b.disabled = false;
});

// ---------- аккаунты ----------
function fillServerSelect() {
  const opts = state.servers.map((s) => `<option value="${s.number}" data-icon="${esc(s.icon || '')}">${s.number}. ${esc(s.name)}</option>`).join('');
  const cur = $('#acc-server').value;
  $('#acc-server').innerHTML = opts;
  const ed = cur || (accById($('#acc-id').value) || {}).server; // форму могли открыть раньше, чем загрузился список
  if (ed) $('#acc-server').value = ed;
  const su = $('#su-server').value || (state.selected && state.selected.number);
  $('#su-server').innerHTML = opts;
  if (su) $('#su-server').value = su;
}
const serverName = (n) => (state.servers.find((s) => s.number === n) || { name: '#' + n }).name;

function renderAccounts() {
  const a = state.settings.accounts;
  $('#acc-list').innerHTML = a.length ? a.map((x) => `
    <li class="acc">
      ${accIcon(x)}
      <div class="acc-info"><b>${esc(x.nick)}</b><span class="muted small">${esc(serverName(x.server))}${x.has_password ? ' · пароль сохранён' : ''}${accBuild(x) ? ' · сборка «' + esc(accBuild(x).name) + '»' : ''}</span></div>
      <button class="btn btn-accent" data-acc-play="${x.id}">Играть</button>
      ${x.has_password ? `<button class="btn" data-acc-pass="${x.id}" title="Скопировать пароль в буфер">Пароль</button>` : ''}
      <button class="btn" data-acc-edit="${x.id}">Изменить</button>
      <button class="btn" data-acc-del="${x.id}" title="Удалить аккаунт и пароль">✕</button>
      ${x.note ? `<div class="acc-note">${esc(x.note)}</div>` : ''}
    </li>`).join('') : '<li class="acc-empty"><b>＋</b>Аккаунтов пока нет.<br>Заполните форму справа: ник, сервер и, если хотите, пароль.</li>';
  syncAccount();
}
const accById = (id) => state.settings && state.settings.accounts.find((a) => a.id === id);
const accIcon = (a) => { const s = state.servers.find((x) => x.number === a.server); return s ? srvIcon(s) : `<span class="srv-ic"><i>${a.server}</i></span>`; };

const accBuild = (a) => (a.build && (state.settings.builds || []).find((b) => b.id === a.build)) || null;

// Аккаунт, которому соответствует введённый ник (сначала — на выбранном сервере)
function currentAccount() {
  const nick = currentNick(), l = state.settings ? state.settings.accounts : [];
  return l.find((x) => x.nick === nick && state.selected && x.server === state.selected.number) || l.find((x) => x.nick === nick) || null;
}
// Буква-аватар и заметка под ником
function syncAccount() {
  const nick = currentNick(), a = currentAccount();
  $('#avatar').textContent = nick ? nick[0] : '?';
  const n = $('#acc-note-show');
  n.hidden = !(a && a.note);
  n.textContent = a ? a.note : '';
}

// ---------- всплывающие списки ----------
function placePop(pop, anchor, w) {
  pop.hidden = false;
  const r = anchor.getBoundingClientRect();
  pop.style.width = (w || r.width) + 'px';
  pop.style.left = Math.max(8, Math.min(r.right - pop.offsetWidth, innerWidth - pop.offsetWidth - 8)) + 'px';
  const down = r.bottom + 8 + pop.offsetHeight <= innerHeight - 8;
  pop.style.top = Math.max(8, down ? r.bottom + 8 : r.top - pop.offsetHeight - 8) + 'px';
}
function closePops() { $$('.pop').forEach((p) => { p.hidden = true; }); $$('.open-pop').forEach((b) => b.classList.remove('open-pop')); }
document.addEventListener('mousedown', (e) => { if (!e.target.closest('.pop, #acc-open, #build-open, .psel')) closePops(); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') closePops(); });
window.addEventListener('resize', closePops);

$('#acc-open').addEventListener('click', () => {
  const pop = $('#acc-pop');
  if (!pop.hidden) { closePops(); return; }
  const cur = currentAccount();
  pop.innerHTML = '<div class="pop-head">Мои аккаунты</div><div class="pop-list">' + (state.settings.accounts.map((a) => `
    <button class="pop-acc ${cur && cur.id === a.id ? 'on' : ''}" data-pick="${esc(a.id)}">${accIcon(a)}
      <span class="grow"><b>${esc(a.nick)}</b><small>${esc(serverName(a.server))}${a.has_password ? ' · пароль сохранён' : ''}</small>${a.note ? `<em>${esc(a.note)}</em>` : ''}</span>
      ${cur && cur.id === a.id ? '<i class="tick">✓</i>' : ''}</button>`).join('') || '<div class="pop-empty">Сохранённых аккаунтов пока нет</div>')
    + '</div><div class="pop-foot"><button class="btn btn-blue" data-acc-add>＋ Добавить аккаунт</button><button class="btn" data-goto="accounts">Управлять</button></div>';
  placePop(pop, pop.ownerDocument.querySelector('.acc-card'));
  $('#acc-open').classList.add('open-pop');
});
$('#acc-pop').addEventListener('click', (e) => {
  const p = e.target.closest('[data-pick]');
  if (p) pickAccount(state.settings.accounts.find((a) => a.id === p.dataset.pick));
  else if (e.target.closest('[data-acc-add]')) accAdd(true);
  else if (!e.target.closest('[data-goto]')) return;
  closePops();
});

// Красивая замена системного <select>: сам select остаётся в форме, мы только рисуем его
function prettySelect(sel) {
  const b = document.createElement('button');
  b.type = 'button'; b.className = 'input psel';
  sel.hidden = true; sel.after(b);
  const row = (o) => `${o.dataset.icon ? `<span class="srv-ic sm"><img src="${esc(o.dataset.icon)}" alt=""></span>` : ''}<span class="grow">${esc(o.textContent)}</span>`;
  const draw = () => { const o = sel.options[sel.selectedIndex]; b.innerHTML = (o ? row(o) : '<span class="grow">—</span>') + '<svg viewBox="0 0 24 24"><path d="M6 9l6 6 6-6"/></svg>'; };
  const proto = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value');
  Object.defineProperty(sel, 'value', { get() { return proto.get.call(this); }, set(v) { proto.set.call(this, v); draw(); } });
  new MutationObserver(draw).observe(sel, { childList: true });
  sel.addEventListener('change', draw);
  b.addEventListener('click', (e) => {
    e.preventDefault();
    const pop = $('#sel-pop');
    if (b.classList.contains('open-pop')) { closePops(); return; }
    closePops();
    const opts = [...sel.options];
    pop.innerHTML = (opts.length > 10 ? '<input class="input pop-search" placeholder="Найти…" spellcheck="false">' : '') + '<div class="pop-list"></div>';
    const list = pop.querySelector('.pop-list');
    const fill = (q) => { list.innerHTML = opts.filter((o) => o.textContent.toLowerCase().includes(q)).map((o) => `<button class="pop-opt ${o.value === sel.value ? 'on' : ''}" data-v="${esc(o.value)}">${row(o)}</button>`).join('') || '<div class="pop-empty">Ничего не найдено</div>'; };
    fill('');
    list.onclick = (ev) => { const o = ev.target.closest('[data-v]'); if (!o) return; sel.value = o.dataset.v; sel.dispatchEvent(new Event('change')); closePops(); };
    const s = pop.querySelector('.pop-search');
    if (s) s.oninput = () => fill(s.value.trim().toLowerCase());
    placePop(pop, b);
    b.classList.add('open-pop');
    if (s) s.focus();
    list.querySelector('.on')?.scrollIntoView({ block: 'center' });
  });
  draw();
}
['#acc-server', '#acc-build', '#su-server', '#mem', '#cdn', '#gal-date', '#gal-kind', '#gal-server', '#gal-nick', '#gal-build', '#gal-sort'].forEach((s) => prettySelect($(s)));

// Открыть форму нового аккаунта: подставляем текущий ник и сервер, чтобы осталось нажать «Сохранить»
function accAdd(prefill) {
  document.querySelector('.tab[data-tab="accounts"]').click();
  accForm(null);
  const nick = currentNick();
  if (prefill && nick && !state.settings.accounts.some((x) => x.nick === nick)) $('#acc-nick').value = nick;
  if (state.selected) $('#acc-server').value = state.selected.number;
  const f = $('#acc-form');
  f.classList.remove('flash'); void f.offsetWidth; f.classList.add('flash');
  ($('#acc-nick').value ? $('#acc-pass') : $('#acc-nick')).focus();
  setStatus($('#acc-status'), 'Впишите ник и нажмите «Сохранить». Пароль — по желанию.');
}
$('#acc-add').addEventListener('click', () => accAdd(false));
$('#acc-quick').addEventListener('click', () => accAdd(true));

function accForm(x) {
  $('#acc-id').value = x ? x.id : '';
  $('#acc-nick').value = x ? x.nick : '';
  $('#acc-note').value = x ? x.note : '';
  $('#acc-pass').value = '';
  $('#acc-build').value = x && accBuild(x) ? x.build : '';
  if (x) $('#acc-server').value = x.server;
  $('#acc-form-title').textContent = x ? 'Изменить аккаунт' : 'Новый аккаунт';
}

$('#acc-save').addEventListener('click', async () => {
  // список серверов не загрузился — у старого аккаунта сервер не меняем, новый сохранять рано
  const server = +$('#acc-server').value || (accById($('#acc-id').value) || {}).server;
  if (!server) { setStatus($('#acc-status'), 'Список серверов ещё не загрузился. Подождите немного и сохраните ещё раз.', 'err'); return; }
  const account = { id: $('#acc-id').value, nick: $('#acc-nick').value.trim(), server, note: $('#acc-note').value.trim(), build: $('#acc-build').value, has_password: false };
  const active = currentAccount(); // до сохранения: после правки ник может уже не совпасть
  try {
    state.settings.accounts = (await invoke('account_save', { account, password: $('#acc-pass').value || null })).accounts;
    renderAccounts(); accForm(null);
    // правили выбранный аккаунт — над кнопкой «Играть» сразу новый ник и сервер; ник был пуст — подставляем новый
    if (account.id && active && active.id === account.id) pickAccount(state.settings.accounts.find((a) => a.id === account.id));
    else if (!account.id && !currentNick()) pickAccount(state.settings.accounts[state.settings.accounts.length - 1]);
    setStatus($('#acc-status'), 'Аккаунт сохранён. Выбирайте его в списке слева или кнопкой со стрелкой у ника.' + (account.id ? '' : ' Если персонажа ещё нет — нажмите «Играть» и пройдите регистрацию в игре.'), 'ok');
  } catch (e) { setStatus($('#acc-status'), String(e), 'err'); }
});
$('#acc-new').addEventListener('click', () => accForm(null));

$('#acc-list').addEventListener('click', async (e) => {
  const id = (k) => e.target.closest(`[data-${k}]`)?.dataset[k.replace(/-(\w)/g, (_, c) => c.toUpperCase())];
  const acc = (i) => state.settings.accounts.find((a) => a.id === i);
  let i;
  if ((i = id('acc-edit'))) accForm(acc(i));
  else if ((i = id('acc-del'))) {
    if (!await ask('Удалить аккаунт и его сохранённый пароль?', 'Удалить')) return;
    const active = currentAccount();
    state.settings.accounts = (await invoke('account_delete', { id: i })).accounts; renderAccounts();
    if ($('#acc-id').value === i) accForm(null); // удалили тот, что открыт в форме
    if (active && active.id === i) pickAccount(state.settings.accounts[0] || { nick: '' }); // удалили выбранный — берём следующий или чистим ник
  } else if ((i = id('acc-pass'))) {
    const p = await invoke('account_password', { id: i });
    if (p) { await navigator.clipboard.writeText(p); setStatus($('#acc-status'), 'Пароль скопирован. Вставьте его в игре (Ctrl+V).', 'ok'); }
  } else if ((i = id('acc-play'))) {
    await pickAccount(acc(i));
    $$('.tab')[0].click();
    $('#play-btn').click();
  }
});

async function pickAccount(a) {
  if (!a) { syncAccount(); return; }
  const b = accBuild(a);
  if (b && b !== activeBuild()) {
    try { applyBuilds(await invoke('build_use', { id: b.id })); toast('build', 'ok', `Сборка «${b.name}» выбрана`, `Она привязана к аккаунту ${a.nick}.`, null, 4000); }
    catch (e) { toast('build', 'err', 'Не удалось выбрать сборку', String(e)); }
  }
  $('#nick').value = a.nick; $('#mini-nick').value = a.nick; state.settings.nick = a.nick;
  const srv = state.servers.find((s) => s.number === a.server);
  if (srv) { state.selected = srv; state.settings.last_server = srv.number; }
  saveSettings(); renderServers(); renderSelected(); renderMini();
  syncAccount();
  setStatus($('#play-status'), 'Готово к запуску игры');
}

// ---------- сборки игры ----------
const sameDir = (a, b) => { const n = (s) => String(s || '').trim().replace(/[\\/]+$/, '').replace(/\//g, '\\').toLowerCase(); return !!n(a) && n(a) === n(b); };
const activeBuild = () => (state.settings.builds || []).find((b) => sameDir(b.dir, state.settings.game_dir)) || null;
const buildIc = (b) => `<span class="srv-ic build-ic"><i>${esc((b.name || '?')[0].toUpperCase())}</i></span>`;
function applyBuilds(s) {
  // берём только сборки: ник или сервер могли поменять, но ещё не записать на диск
  Object.assign(state.settings, { builds: s.builds, game_dir: s.game_dir, installing: s.installing });
  $('#game-dir').value = s.game_dir || '';
  $('#upd-dir').textContent = s.game_dir || 'не выбрана';
  renderBuilds(); updatePreview();
  if (s.game_dir !== lastGameDir) { lastGameDir = s.game_dir; state.gameUpd = null; drawPlay(); checkGameUpdate(); }
}
let lastGameDir = null;
function renderBuilds() {
  const l = state.settings.builds || [], act = activeBuild();
  $('#build-name').textContent = act ? act.name : (l.length ? 'не выбрана' : 'добавьте папку с игрой');
  $('#mini-build-name').textContent = act ? act.name : (l.length ? 'не выбрана' : 'нет сборок');
  $('#mini-builds').innerHTML = l.length ? l.map((b) => `<li data-mini-b="${esc(b.id)}" class="${act && act.id === b.id ? 'on' : ''}" title="${esc(b.dir)}"><b>${esc(b.name)}</b></li>`).join('')
    : '<li data-mini-b=""><b>Добавить сборку</b></li>';
  const ab = $('#acc-build').value;
  $('#acc-build').innerHTML = '<option value="">Не менять</option>' + l.map((b) => `<option value="${esc(b.id)}">${esc(b.name)}</option>`).join('');
  $('#acc-build').value = l.some((b) => b.id === ab) ? ab : '';
  $('#build-list').innerHTML = l.length ? l.map((b) => `
    <li class="acc" data-b-row="${esc(b.id)}">
      ${buildIc(b)}
      <div class="acc-info"><b>${esc(b.name)}${act && act.id === b.id ? ' <span class="news-tag new">активна</span>' : ''}</b><span class="muted small" title="${esc(b.dir)}">${b.parent ? `форк от «${esc(b.parent)}» · ` : ''}${esc(b.dir)}</span></div>
      ${act && act.id === b.id ? '' : `<button class="btn btn-accent" data-b-use="${esc(b.id)}">Выбрать</button>`}
      <button class="btn" data-b-drop="${esc(b.id)}" title="Поставить в эту сборку скачанный архив или скрипт. Можно и просто перетащить файл сюда">＋ Скрипт</button>
      <button class="btn" data-b-ml="${esc(b.id)}" title="Открыть папку moonloader этой сборки — сюда кладут Lua-скрипты">moonloader</button>
      <button class="btn" data-b-exp="${esc(b.id)}" title="Сохранить моды этой сборки в один файл .arzbuild — чтобы отправить другу или выложить в каталог">Поделиться</button>
      <button class="btn" data-b-fork="${esc(b.id)}" title="Сделать копию этой сборки в новой папке. Потом меняйте в копии моды и скрипты, исходная не пострадает">Форк</button>
      <button class="btn" data-b-edit="${esc(b.id)}">Изменить</button>
      <button class="btn" data-b-del="${esc(b.id)}" title="Убрать из списка. Файлы игры останутся на диске">✕</button>
      ${b.note ? `<div class="acc-note">${esc(b.note)}</div>` : ''}
    </li>`).join('') : '<li class="acc-empty"><b>＋</b>Сборок пока нет.<br>Добавьте папку с игрой или скачайте игру с нуля.</li>';
  $('#build-cmp').hidden = l.length < 2;
  loadSnaps();
}
// Разделы вкладки «Сборки»
function buildPane(name) {
  $$('#bp-tabs .chip').forEach((c) => c.classList.toggle('active', c.dataset.bp === name));
  $$('#page-files .bp').forEach((p) => { p.hidden = p.id !== 'bp-' + name; });
  if (name === 'cat' && !catLoaded) loadCatalog();
  if (name === 'junk') junkInit();
  $('.content').scrollTop = 0;
}
document.querySelector('.tab[data-tab="files"]').addEventListener('click', (e) => { if (e.isTrusted && !$('#builds-new').hidden) buildPane('scr'); });
$('#bp-tabs').addEventListener('click', (e) => { const c = e.target.closest('[data-bp]'); if (c) buildPane(c.dataset.bp); });
function showCard(sel) {
  buildPane('mine');
  const f = $(sel); f.hidden = false; f.classList.remove('flash'); void f.offsetWidth; f.classList.add('flash');
  f.scrollIntoView({ block: 'nearest' });
}
const parentDir = (d) => String(d || '').trim().replace(/[\\/]+$/, '').replace(/[\\/][^\\/]+$/, '');
function buildForm(b, fork) {
  state.forkOf = fork ? b : null;
  $('#build-id').value = b && !fork ? b.id : '';
  $('#build-nm').value = b && !fork ? b.name : '';
  $('#build-dir').value = b ? (fork ? parentDir(b.dir) : b.dir) : '';
  $('#build-note').value = b && !fork ? b.note : '';
  $('#build-form-title').textContent = fork ? `Форк сборки «${b.name}»` : b ? 'Изменить сборку' : 'Новая сборка';
  $('#build-dir-lbl').textContent = fork ? 'Где создать папку форка' : 'Папка с игрой (где gta_sa.exe)';
  $('#build-save').textContent = fork ? 'Создать форк' : 'Сохранить';
  if (b) showCard('#build-form'); else $('#build-form').hidden = true;
  if (fork) {
    $('#build-nm').focus();
    setStatus($('#build-status'), 'Дайте форку название. Лаунчер скопирует папку игры целиком — это несколько минут и столько же места на диске.');
  }
}
if (T) T.event.listen('copy-progress', ({ payload: [done, total] }) => {
  $('#copy-bar').style.width = (total ? done / total * 100 : 0).toFixed(1) + '%';
  setStatus($('#build-status'), `Копирую: ${fmtMB(done)} из ${fmtMB(total)}`);
});
async function buildFork(src) {
  const name = $('#build-nm').value.trim(), parent = $('#build-dir').value.trim(), st = $('#build-status');
  if (!name) { setStatus(st, 'Дайте форку название, например «Зимняя».', 'err'); return; }
  if (!parent) { setStatus(st, 'Выберите, где создать папку форка.', 'err'); return; }
  $('#build-save').disabled = true; $('#copy-prog').hidden = false; $('#copy-cancel').hidden = false; $('#copy-bar').style.width = '0';
  setStatus(st, 'Считаю файлы…');
  try {
    applyBuilds(await invoke('build_copy', { id: src.id, name, parent, note: $('#build-note').value.trim() }));
    buildForm(null);
    toast('build', 'ok', `Форк «${name}» готов`, `Копия сборки «${src.name}». Выберите её в списке, чтобы играть.`);
  } catch (e) { setStatus(st, String(e), 'err'); }
  $('#build-save').disabled = false; $('#copy-prog').hidden = true; $('#copy-cancel').hidden = true;
}
$('#copy-cancel').addEventListener('click', () => invoke('build_copy_cancel'));
function buildAdd() {
  document.querySelector('.tab[data-tab="files"]').click();
  buildForm(null);
  showCard('#build-form');
  $('#build-nm').focus();
  setStatus($('#build-status'), 'Впишите название, выберите папку с игрой и нажмите «Сохранить».');
}
async function buildUse(id) {
  try {
    applyBuilds(await invoke('build_use', { id }));
    const b = activeBuild();
    toast('build', 'ok', `Сборка «${b ? b.name : ''}» выбрана`, 'Кнопка «Играть» запустит игру из этой папки.', null, 4000);
  } catch (e) { toast('build', 'err', 'Не удалось выбрать сборку', String(e)); }
}
$('#build-add').addEventListener('click', buildAdd);
$('#build-new').addEventListener('click', () => buildForm(null));
$('#build-dir-pick').addEventListener('click', async () => {
  const dir = await T.dialog.open({ directory: true, title: state.forkOf ? 'Где создать папку форка' : 'Папка с gta_sa.exe' });
  if (dir) $('#build-dir').value = dir;
});
$('#build-save').addEventListener('click', async () => {
  if (state.forkOf) { buildFork(state.forkOf); return; }
  const id = $('#build-id').value;
  const build = { id, name: $('#build-nm').value, dir: $('#build-dir').value, note: $('#build-note').value.trim(), parent: ((state.settings.builds || []).find((b) => b.id === id) || {}).parent || '' };
  try {
    applyBuilds(await invoke('build_save', { build }));
    buildForm(null);
    toast('build', 'ok', 'Сборка сохранена', 'Переключайте сборки в списке или кнопкой «Сборка» над «Играть».', null, 5000);
  } catch (e) { setStatus($('#build-status'), String(e), 'err'); }
});
$('#build-list').addEventListener('click', async (e) => {
  const get = (k) => e.target.closest(`[data-b-${k}]`)?.getAttribute(`data-b-${k}`);
  let i;
  if ((i = get('use'))) buildUse(i);
  else if ((i = get('ml'))) invoke('build_open_dir', { id: i }).then((ok) => { if (!ok) toast('ml', 'info', 'Папки moonloader нет', 'В этой сборке MoonLoader не установлен. Открыл папку игры.'); }).catch((err) => toast('ml', 'err', 'Папка не открылась', String(err)));
  else if ((i = get('fork'))) buildForm(state.settings.builds.find((b) => b.id === i), true);
  else if ((i = get('edit'))) buildForm(state.settings.builds.find((b) => b.id === i));
  else if ((i = get('del'))) {
    if (!await ask('Убрать сборку из списка? Файлы игры останутся на диске.', 'Убрать')) return;
    applyBuilds(await invoke('build_delete', { id: i }));
  }
});
$('#build-open').addEventListener('click', () => {
  const pop = $('#build-pop');
  if (!pop.hidden) { closePops(); return; }
  closePops();
  const act = activeBuild();
  pop.innerHTML = '<div class="pop-head">Сборки игры</div><div class="pop-list">' + ((state.settings.builds || []).map((b) => `
    <button class="pop-acc ${act && act.id === b.id ? 'on' : ''}" data-b-pick="${esc(b.id)}">${buildIc(b)}
      <span class="grow"><b>${esc(b.name)}</b><small>${esc(b.dir)}</small>${b.note ? `<em>${esc(b.note)}</em>` : ''}</span>
      ${act && act.id === b.id ? '<i class="tick">✓</i>' : ''}</button>`).join('') || '<div class="pop-empty">Сборок пока нет</div>')
    + '</div><div class="pop-foot"><button class="btn btn-blue" data-b-add>＋ Добавить сборку</button><button class="btn" data-goto="files">Управлять</button></div>';
  placePop(pop, $('#build-open'));
  $('#build-open').classList.add('open-pop');
});
$('#build-pop').addEventListener('click', (e) => {
  const p = e.target.closest('[data-b-pick]');
  if (p) buildUse(p.dataset.bPick);
  else if (e.target.closest('[data-b-add]')) buildAdd();
  else if (!e.target.closest('[data-goto]')) return;
  closePops();
});

// Обновление всех сборок: сверяем все сразу, потом докачиваем во все сразу
let allScan = {}, allRows = {};
function allRow(dir, text, kind = '', pct = null) {
  const li = allRows[dir];
  if (!li) return;
  if (text != null) { const s = li.querySelector('.all-st'); s.textContent = text; s.className = 'all-st ' + kind; }
  if (pct != null) li.querySelector('.progress-bar').style.width = pct + '%';
}
$('#all-check').addEventListener('click', async () => {
  if (needNet($('#all-status'))) return;
  const bs = state.settings.builds || [];
  if (!bs.length) { setStatus($('#all-status'), 'Сначала добавьте хотя бы одну сборку.', 'err'); return; }
  $('#all-check').disabled = true; $('#all-dl').disabled = true;
  allScan = {}; allRows = {};
  $('#all-list').innerHTML = '';
  bs.forEach((b) => {
    const li = document.createElement('li');
    li.innerHTML = `${buildIc(b)}<div class="grow"><b>${esc(b.name)}</b><span class="all-st">жду список файлов…</span><div class="progress"><div class="progress-bar"></div></div></div>`;
    $('#all-list').appendChild(li); allRows[b.dir] = li;
  });
  setStatus($('#all-status'), 'Сверяю файлы всех сборок с CDN Аризоны…');
  await Promise.all(bs.map(async (b) => {
    try {
      const r = await invoke('check_files', { onlyBase: false, dir: b.dir });
      allScan[b.dir] = r;
      allRow(b.dir, r.changed.length ? `отличается файлов: ${r.changed.length} (${fmtMB(r.download_bytes)})` : `всё в порядке, проверено ${r.total}`, r.changed.length ? 'warn' : 'ok', 100);
    } catch (e) { allRow(b.dir, String(e), 'err', 0); }
  }));
  const need = Object.values(allScan).filter((r) => r.changed.length);
  const bytes = need.reduce((a, r) => a + r.download_bytes, 0);
  $('#all-check').disabled = false;
  $('#all-dl').disabled = !need.length;
  $('#all-dl').textContent = need.length ? `Скачать изменённое во все (${fmtMB(bytes)})` : 'Скачать изменённое во все';
  setStatus($('#all-status'), need.length ? `Нужно обновить сборок: ${need.length}. Нажмите «Скачать изменённое во все».` : 'Все сборки в порядке.', need.length ? '' : 'ok');
});
$('#all-dl').addEventListener('click', async () => {
  const need = Object.entries(allScan).filter(([, r]) => r.changed.length);
  if (!need.length) return;
  if (!await ask('Скачать изменённые файлы во все сборки?\n\nФайлы игры, которые вы заменили модами, вернутся к оригиналу. Скрипты и настройки moonloader не трогаются.', 'Скачать')) return;
  $('#all-dl').disabled = true; $('#all-check').disabled = true;
  setStatus($('#all-status'), 'Скачиваю во все сборки сразу…');
  let fail = 0;
  await Promise.all(need.map(async ([dir, r]) => {
    allRow(dir, 'скачиваю…', '', 0);
    try {
      const n = await invoke('download_files', { paths: r.changed.map((c) => c.path), dir });
      allRow(dir, `обновлено файлов: ${n}`, 'ok', 100); delete allScan[dir];
    } catch (e) { fail++; allRow(dir, 'ошибка: ' + e, 'err'); }
  }));
  $('#all-check').disabled = false; $('#all-dl').disabled = !fail;
  setStatus($('#all-status'), fail ? `Не обновилось сборок: ${fail}. Попробуйте ещё раз.` : 'Все сборки обновлены.', fail ? 'err' : 'ok');
  toast('all-upd', fail ? 'err' : 'ok', fail ? 'Часть сборок не обновилась' : 'Все сборки обновлены', '', null, 6000);
});

// Скрипты moonloader: сверяем версии с каталогом arz-wiki.com
const SCR = { update: ['есть новее', 'upd'], ok: ['актуальна', 'ok'], noversion: ['сравните сами', 'unk'] };
async function checkScripts(manual, force = false) {
  const st = $('#scr-status');
  if (manual) { $('#scr-check').disabled = true; setStatus(st, 'Загружаю каталог скриптов arz-wiki.com и читаю папки moonloader…'); }
  try {
    const res = await invoke('check_scripts', { force });
    scriptNotify(res);
    let upd = 0, found = 0;
    $('#scr-out').innerHTML = res.map((r) => {
      const b = state.settings.builds.find((x) => sameDir(x.dir, r.dir)) || { name: r.dir };
      const on = r.scripts.filter((s) => s.status !== 'nosite'), off = r.scripts.filter((s) => s.status === 'nosite');
      const u = on.filter((s) => s.status === 'update').length;
      upd += u; found += on.length;
      return `<div class="scr-build"><div class="scr-head">${buildIc(b)}<b>${esc(b.name)}</b><span class="muted small">${r.error ? esc(r.error) : `скриптов: ${r.scripts.length} · на сайте найдено: ${on.length}${u ? ` · обновлений: ${u}` : ''}`}</span></div>
        ${r.scripts.length ? setsHtml(b, r.scripts) : ''}
        ${on.length ? `<ul class="scr-list">${on.map((s) => `<li class="${SCR[s.status][1]}${s.off ? ' is-off' : ''}" data-dir="${esc(r.dir)}" data-file="${esc(s.file)}" data-page="${esc(s.url)}">
          <span class="scr-name" data-url="${esc(s.url)}" title="${esc(s.title)}">${esc(s.file)}</span><span class="scr-ver">у вас ${esc(s.local || '—')}</span><span class="scr-ver">на сайте ${esc(s.site || '—')}</span>
          ${s.status === 'update' ? '<button class="scr-tag scr-upd" data-s-upd title="Откроется страница скрипта. Скачайте файл — лаунчер сам поставит его в сборку">Обновить</button>' : `<span class="scr-tag">${SCR[s.status][0]}</span>`}${scrSwitch(s)}</li>`).join('')}</ul>` : ''}
        ${off.length ? `<details class="scr-off"><summary>Нет в каталоге сайта: ${off.length}</summary><ul class="scr-list">${off.map((s) => `<li class="${s.off ? 'is-off' : ''}" data-dir="${esc(r.dir)}" data-file="${esc(s.file)}"><span class="scr-name">${esc(s.file)}</span>${scrSwitch(s)}</li>`).join('')}</ul></details>` : ''}</div>`;
    }).join('');
    const tip = upd ? `Скриптов с новой версией: ${upd}. Список в разделе «Скрипты»` : '';
    for (const el of [$('#builds-new'), $('#scr-new')]) { el.hidden = !upd; el.textContent = upd; el.title = tip; }
    document.querySelector('.tab[data-tab="files"]').title = tip;
    setStatus(st, upd ? `Вышли новые версии: ${upd}. Нажмите «Обновить». Выключатель справа отключает скрипт, не удаляя его.` : found ? 'Новых версий не нашлось.' : 'В сборках нет скриптов из каталога сайта.', upd ? '' : 'ok');
    const key = 'arzScrUpd', was = +localStorage.getItem(key) || 0;
    if (document.body.classList.contains('mode-mini')) { $('#scr-check').disabled = false; return; } // в маленьком окне уведомление закрывает кнопки
    if (upd && (manual || upd !== was)) toast('scr', 'info', `Обновления скриптов: ${upd}`, 'На arz-wiki.com вышли версии новее ваших.', { label: 'Показать', run: () => document.querySelector('.tab[data-tab="files"]').click() }, 10000);
    localStorage.setItem(key, upd);
  } catch (e) { if (manual) setStatus(st, String(e), 'err'); }
  $('#scr-check').disabled = false;
}
$('#scr-check').addEventListener('click', () => checkScripts(true));
// Наборы: запомнить, какие скрипты включены, и вернуть одним нажатием
function setsHtml(b, scripts) {
  if (!b.id) return '';
  const on = scripts.filter((s) => !s.off).map((s) => s.file.toLowerCase()).sort().join('|');
  const sets = b.sets || [];
  const same = (f) => scripts.filter((s) => f.some((x) => x.toLowerCase() === s.file.toLowerCase())).map((s) => s.file.toLowerCase()).sort().join('|') === on;
  return `<div class="sets" data-set-b="${esc(b.id)}"><span class="muted small">Наборы:</span>
    <button class="chip ${scripts.every((s) => !s.off) ? 'active' : ''}" data-set-all>Все включены</button>
    ${sets.map((s) => `<span class="chip ${same(s.files) ? 'active' : ''}"><button data-set-use="${esc(s.name)}" title="Включить скриптов: ${s.files.length}, остальные выключить">${esc(s.name)}</button><button data-set-del="${esc(s.name)}" title="Удалить набор. Скрипты останутся">✕</button></span>`).join('')}
    <input class="input set-name" placeholder="Название набора" maxlength="30"><button class="btn" data-set-save title="Запомнить, какие скрипты сейчас включены">Запомнить</button></div>`;
}
$('#scr-out').addEventListener('keydown', (e) => { if (e.key === 'Enter' && e.target.matches('.set-name')) e.target.parentElement.querySelector('[data-set-save]').click(); });
$('#scr-out').addEventListener('click', async (e) => {
  const box = e.target.closest('[data-set-b]'), t = e.target.closest('button');
  if (!box || !t) return;
  const id = box.dataset.setB, d = t.dataset;
  try {
    if ('setSave' in d) {
      const name = box.querySelector('.set-name').value.trim();
      const old = (state.settings.builds.find((b) => b.id === id)?.sets || []).some((s) => s.name === name);
      if (old && !await ask(`Набор «${name}» уже есть. Записать в него скрипты, включённые сейчас?`, 'Записать')) return;
      applyBuilds(await invoke('set_save', { id, name }));
      toast('set', 'ok', `Набор «${name}» сохранён`, 'Нажмите на него, чтобы включить именно эти скрипты.', null, 5000);
    } else if (d.setDel) {
      if (!await ask(`Удалить набор «${d.setDel}»? Сами скрипты останутся.`, 'Удалить')) return;
      applyBuilds(await invoke('set_delete', { id, name: d.setDel }));
    } else {
      const [on, off] = await invoke('set_apply', { id, name: d.setUse || null });
      toast('set', 'ok', d.setUse ? `Набор «${d.setUse}» включён` : 'Все скрипты включены', `Включено: ${on}, выключено: ${off}. Заработает после перезапуска игры.`, null, 6000);
    }
  } catch (err) { toast('set', 'err', 'Не получилось', String(err)); }
  checkScripts(false);
});
function scrSwitch(s) { return `<label class="switch" title="Включён. Снимите, чтобы MoonLoader не загружал скрипт"><input type="checkbox" data-s-tog ${s.off ? '' : 'checked'}><span></span></label>`; }
$('#scr-out').addEventListener('change', async (e) => {
  const t = e.target.closest('[data-s-tog]');
  if (!t) return;
  const li = t.closest('li');
  try {
    await invoke('script_toggle', { dir: li.dataset.dir, file: li.dataset.file, on: t.checked });
    li.classList.toggle('is-off', !t.checked);
    toast('scrtog', 'ok', t.checked ? 'Скрипт включён' : 'Скрипт выключен', `${li.dataset.file}. Заработает после перезапуска игры.`, null, 4000);
  } catch (err) { t.checked = !t.checked; toast('scrtog', 'err', 'Не получилось', String(err)); }
});
$('#scr-out').addEventListener('click', (e) => { const u = e.target.closest('[data-s-upd]'); if (u) scriptUpdate(u.closest('li')); });
// Сайт отдаёт файл после проверки «я не робот», поэтому скачивает игрок, а ставит лаунчер
let scrWait = null;
function scriptUpdate(li) {
  const dir = li.dataset.dir, file = li.dataset.file, since = Date.now() - 2000, end = Date.now() + 10 * 60000;
  clearInterval(scrWait);
  openUrl(li.dataset.page);
  toast('scrupd', 'info', `Скачайте новую версию ${file}`, 'Страница скрипта открылась в браузере. Нажмите там «Скачать» — лаунчер сам найдёт файл в «Загрузках» и поставит его в сборку.', { label: 'Отмена', run: () => clearInterval(scrWait) }, 0);
  scrWait = setInterval(async () => {
    if (Date.now() > end) { clearInterval(scrWait); toastHide('scrupd'); return; }
    let f = [];
    try { f = await invoke('script_downloads', { since }); } catch (e) { return; }
    if (!f.length) return;
    clearInterval(scrWait); toastHide('scrupd');
    try {
      const files = await invoke('script_package', { path: f[0].path });
      const list = files.slice(0, 12).join(', ') + (files.length > 12 ? ` и ещё ${files.length - 12}` : '');
      if (!await ask(`Установить «${f[0].name}» в сборку?\n\nВ папку moonloader попадут: ${list}\n\nСтарая версия сохранится в moonloader\\arz-wiki-backup. Настройки скрипта не тронем.`, 'Установить')) return;
      const r = await invoke('script_install', { dir, file, path: f[0].path });
      toast('scrupd', 'ok', `${file} обновлён`, `Файлов поставлено: ${r.files.length}. Старая версия лежит в moonloader\\arz-wiki-backup.`);
      checkScripts(false);
    } catch (err) { toast('scrupd', 'err', 'Скрипт не установлен', String(err), null, 0); }
  }, 2000);
}

// ---------- инструменты сайта, проверка игры, скриншоты ----------
async function loadTools() {
  let l = [];
  if (!SAVER) try { l = await invoke('get_tools'); } catch (e) {}
  if (l.length) cache.set('tools', l); else { const c = cache.get('tools'); if (c) l = c.v; }
  $('#tools-grid').innerHTML = l.length
    ? l.map((n) => `<div class="news-card" data-url="${esc(n.url)}"><div class="news-cover">${n.image ? `<img src="${esc(n.image)}" alt="" loading="lazy">` : ''}</div>
        <div class="news-body"><div class="news-title">${esc(n.title)}</div></div></div>`).join('')
    : '<div class="muted">Инструменты не загрузились. <a data-url="https://arz-wiki.com/arz-rp/cat_articles/tools/">Открыть на сайте</a></div>';
}
const DIAG = { kill: 'Закрыть игру', files: 'Проверить файлы', build: 'Указать папку', scripts: 'К скриптам', 'driver:vc': 'Установить', 'driver:dx': 'Установить' };
$('#diag-run').addEventListener('click', async () => {
  const st = $('#diag-status');
  setStatus(st, 'Проверяю…');
  try {
    const l = await invoke('diagnose');
    if (l[0] && l[0].level !== 'bad') l.push({ level: 'info', title: 'Повреждённые файлы игры', text: 'Сверка с официальным CDN найдёт битые и лишние файлы и докачает нужные.', action: 'files' });
    $('#diag-list').innerHTML = l.map((c) => `<li class="${esc(c.level)}"><i>${{ ok: '✓', warn: '!', bad: '✕', info: 'i' }[c.level] || 'i'}</i>
      <div class="grow"><b>${esc(c.title)}</b><span>${esc(c.text)}</span></div>
      ${c.action.startsWith('https://') ? `<button class="btn" data-url="${esc(c.action)}">Скачать ↗</button>` : c.action ? `<button class="btn" data-diag="${esc(c.action)}">${DIAG[c.action] || 'Открыть'}</button>` : ''}</li>`).join('');
    const bad = l.filter((c) => c.level === 'bad').length, warn = l.filter((c) => c.level === 'warn').length;
    setStatus(st, bad ? `Найдено проблем: ${bad}. Исправьте их и запустите игру.` : warn ? `Серьёзных проблем нет, замечаний: ${warn}.` : 'Проблем не нашлось. Если игра всё равно не запускается, проверьте файлы сборки.', bad ? 'err' : warn ? '' : 'ok');
  } catch (e) { setStatus(st, String(e), 'err'); }
});
$('#diag-list').addEventListener('click', (e) => {
  const a = e.target.closest('[data-diag]')?.dataset.diag;
  if (a === 'kill') killGame($('#diag-status'));
  else if (a === 'build') buildAdd();
  else if (a && a.startsWith('driver:')) invoke('run_driver', { kind: a.slice(7) }).then(() => setStatus($('#diag-status'), 'Установщик Microsoft запущен. Когда он закончит, проверьте ещё раз.')).catch((err) => setStatus($('#diag-status'), String(err), 'err'));
  else if (a) document.querySelector('.tab[data-tab="files"]').click();
});
let shots = [], shotsN = 0, galList = [];
const KIND = { f8: 'Снимки F8', camera: 'Фото камерой' };
const monthKey = (ms) => { const d = new Date(ms); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}`; };
const monthName = (k) => { const s = new Date(+k.slice(0, 4), +k.slice(5) - 1, 1).toLocaleDateString('ru', { month: 'long', year: 'numeric' }).replace(' г.', ''); return s[0].toUpperCase() + s.slice(1); };
// Фильтры собираем из того, что есть в снимках. Если выбирать не из чего, фильтр скрыт
function galFilters() {
  const count = (f) => [...shots.reduce((m, s) => { const v = f(s); if (v) m.set(v, (m.get(v) || 0) + 1); return m; }, new Map())];
  const fill = (id, all, items, min = 1) => {
    const el = $(id), was = el.value;
    el.innerHTML = `<option value="">${all}</option>` + items.map(([v, n, c]) => `<option value="${esc(v)}">${esc(n)} · ${c}</option>`).join('');
    el.value = items.some(([v]) => v === was) ? was : '';
    el.closest('.field').hidden = items.length < min;
  };
  const today = new Date().setHours(0, 0, 0, 0);
  const near = [['d1', 'Сегодня', shots.filter((s) => s.time >= today).length], ['d7', 'За 7 дней', shots.filter((s) => s.time >= today - 6 * 864e5).length]].filter((x) => x[2]);
  fill('#gal-date', 'За всё время', [...near, ...count((s) => monthKey(s.time)).sort((a, b) => (a[0] < b[0] ? 1 : -1)).map(([k, c]) => [k, monthName(k), c])]);
  fill('#gal-kind', 'Все', count((s) => s.kind).map(([k, c]) => [k, KIND[k] || k, c]), 2);
  for (const k of ['server', 'nick', 'build']) fill('#gal-' + k, 'Все', count((s) => s[k]).sort((a, b) => b[1] - a[1]).map(([v, c]) => [v, v, c]));
  $('#gal-bar').hidden = !shots.length;
}
function galShow() {
  const v = (id) => $('#gal-' + id).value, d = v('date'), today = new Date().setHours(0, 0, 0, 0);
  galList = shots.filter((s) => (!d || (d === 'd1' ? s.time >= today : d === 'd7' ? s.time >= today - 6 * 864e5 : monthKey(s.time) === d))
    && ['kind', 'server', 'nick', 'build'].every((k) => !v(k) || s[k] === v(k)));
  if (v('sort') === 'old') galList.reverse();
  shotsN = 0; $('#shots').innerHTML = '';
  moreShots();
}
function moreShots() {
  const part = galList.slice(shotsN, shotsN + 18);
  $('#shots').insertAdjacentHTML('beforeend', part.map((s) => {
    const who = [s.server, s.nick].filter(Boolean).join(' · ');
    return `<button class="shot" data-shot="${esc(s.path)}" title="${esc([s.name, s.server, s.nick, s.build && `сборка «${s.build}»`].filter(Boolean).join(', '))}. Показать в папке">
    <img src="${esc(T.core.convertFileSrc(s.path))}" alt="" loading="lazy"><span>${new Date(s.time).toLocaleDateString('ru')} ${clock(s.time)}${who ? `<em>${esc(who)}</em>` : ''}</span></button>`;
  }).join(''));
  shotsN += part.length;
  $('#shots-more').hidden = shotsN >= galList.length;
  setStatus($('#shots-status'), !shots.length ? 'Снимков пока нет. В игре нажмите F8 — снимок появится здесь.'
    : (galList.length === shots.length ? `Снимков: ${shots.length}.` : `Найдено: ${galList.length} из ${shots.length}.`) + ' Нажмите на снимок, чтобы открыть его в папке.'
      + (shots.some((s) => s.server || s.nick) ? '' : ' Сервер, ник и сборка появятся у новых снимков, если запускать игру через лаунчер.'));
}
async function loadShots() {
  try { shots = await invoke('get_shots'); } catch (e) { shots = []; }
  galFilters(); galShow();
}
['date', 'kind', 'server', 'nick', 'build', 'sort'].forEach((k) => $('#gal-' + k).addEventListener('change', galShow));
$('#shots-more').addEventListener('click', moreShots);
$('#shots').addEventListener('click', (e) => { const p = e.target.closest('[data-shot]')?.dataset.shot; if (p) invoke('show_shot', { path: p }).catch((err) => toast('shot', 'err', 'Не удалось открыть', String(err))); });
document.querySelector('.tab[data-tab="gallery"]').addEventListener('click', () => { loadShots(); });
$('#shots-reload').addEventListener('click', () => { loadShots(); });

// ---------- что нового ----------
const CHANGELOG = [
  ['0.8.0', ['Скрипт или мод ставится перетаскиванием: бросьте скачанный архив или сам файл на сборку, и лаунчер разложит всё по папкам. Понимает zip, rar, 7z, .lua, .luac, .cs, .asi и .sf.',
    'Если в архиве несколько вариантов или непонятно, куда класть файл, лаунчер спросит. Настройки скриптов не затираются, старая версия уходит в точку отката.',
    'Бросили мимо карточки: лаунчер спросит, в какую сборку ставить, или поставит сразу во все. Если сборка одна, поставит в неё без вопросов.',
    'То же без перетаскивания: кнопка «＋ Скрипт» у сборки.']],
  ['0.7.1', ['В блоке «Акции и события» больше нет строки «новый сервер»: метка из API Аризоны означает «рекомендуем новичкам», а не новый сервер.']],
  ['0.7.0', ['Уведомление Windows о новой версии скрипта. Щелчок открывает страницу скрипта на arz-wiki.com. Сам лаунчер скрипты не обновляет.',
    'Блок «Акции и события» на главной: x2 и x4 и новости об ивентах и обновлениях. Уведомления об акциях теперь приходят и по избранным серверам.',
    'Откат сборки. Перед установкой модов поверх сборки лаунчер сохраняет заменяемые файлы, кнопка «Вернуть как было» возвращает всё назад.',
    'Сравнение двух сборок: какими модами и скриптами они отличаются.',
    'Настройки игры без запуска: лимит FPS, чат, дальность прорисовки. Они в «Настройках».',
    'Очистка мусора в сборке с показом, сколько места освободится: «Сборки» → «Очистка».',
    'Статистика: сколько наиграно по дням, аккаунтам, серверам и сборкам. Вкладка «Аккаунты».',
    'Избранные серверы с онлайном в меню значка у часов и уведомление, когда избранный сервер поднялся.']],
  ['0.6.5', ['Цифра на вкладке «Сборки» теперь понятна: это число скриптов с новой версией. Она продублирована на разделе «Скрипты», а нажатие на вкладку сразу открывает этот раздел.', 'Список сборок и кнопки добавления новой сборки разнесены по отдельным карточкам.', 'Каталог сборок: появился общий список, куда сборку можно добавить без своего репозитория, карточки с превью, размером и метками.', 'Лаунчер ставит обычные zip-архивы с модами, а не только .arzbuild: кнопкой «Импорт из файла» и из каталога. Файлы клиента Аризоны из таких архивов не берёт.']],
  ['0.6.4', ['Вкладка «Сборки» стала проще: четыре раздела вместо одной длинной страницы — «Мои сборки», «Каталог», «Обновление» и «Скрипты». Формы добавления и установки открываются только когда нужны.', 'Исправлено: во время обновления игры кнопку «Обновить» можно было нажать повторно.', 'При обновлении лаунчера видно, сколько весит новая версия, сколько уже скачано, скорость и сколько осталось.']],
  ['0.6.3', ['«Поделиться» сборкой: моды сохраняются в один файл .arzbuild, друг ставит его кнопкой «Импорт из файла» — игра при этом берётся с CDN Аризоны.', 'Каталог сборок игроков во вкладке «Сборки»: установка в пару кликов. Сборки никто не проверяет, перед установкой лаунчер покажет, какие программы внутри.', 'Разбор вылетов во вкладке «Инструменты»: что упало, какой скрипт или мод виноват и что сделать. Там же журнал MoonLoader и выключатели сторонних .asi.']],
  ['0.6.2', ['Исправлено: обновление сборок не трогало core.asi, samp.dll, gta_sa.exe и файл лимитов, из-за этого после обновления игра могла вылетать или не запускаться (ошибка fastman92 про Weapon type ID). Теперь сборки обновляются так же, как официальным лаунчером, и старые файлы карты удаляются.', 'Когда выходит обновление Аризоны, вместо «Играть» появляется кнопка «Обновить»: она скачает только изменённые файлы.', 'При скачивании видны скорость и сколько осталось.', 'Если игра вылетела и висит с окном ошибки, лаунчер так и пишет и закрывает её одной кнопкой. «Играть» тоже закроет её сама.', 'Лаунчер устанавливается на компьютер: ярлык на рабочем столе и в «Пуске», удалить можно через «Установленные приложения» Windows.']],
  ['0.6.1', ['Режим «Экономия трафика» в настройках: лаунчер совсем не выходит в интернет, автообновление тоже выключается. Игра запускается как обычно.', 'Убрали неоновую вывеску со стандартного фона: она путалась с кнопкой «Играть».']],
  ['0.6.0', ['Установка игры с нуля: лаунчер скачает её с официального CDN Аризоны, обрыв связи не страшен.', 'Кнопка «Запустить без скриптов»: сразу видно, виноват ли скрипт в вылете.', 'Наборы скриптов: запомните, что включено, и переключайте одним нажатием.', 'Сборку можно привязать к аккаунту.', 'Галерея: фильтры по дате, виду, серверу, нику и сборке.', 'Трей: крестик может сворачивать лаунчер к часам, есть запуск вместе с Windows.', 'Перенос настроек на другой компьютер одним файлом, без паролей.', 'Простой вид без снега, картинок и анимации.', 'Исправлено: файлы деревьев и оружия не докачивались при обновлении игры.']],
  ['0.5.1', ['Лаунчер снова спрашивает перед удалением аккаунта или сборки, скачиванием файлов во все сборки и закрытием игры.', 'В мини-режиме можно выбрать сборку.', 'Изменили или удалили выбранный аккаунт — ник и сервер над кнопкой «Играть» меняются сразу.', 'Скриншоты из игры переехали в отдельную вкладку «Галерея».', 'Главный экран без большого баннера Telegram: чат открывается кнопкой в шапке.', 'Иконка Telegram в шапке вместо текстового символа.']],
  ['0.5.0', ['Раздел «Инструменты»: калькуляторы и таблицы arz-wiki.com, проверка «Игра не запускается?» и галерея скриншотов.', 'Форк сборки: копия папки игры одной кнопкой.', 'Скрипты: кнопка «Обновить» ставит скачанную версию сама, выключатель отключает скрипт без удаления.', 'Уведомление Windows о x2 и x4 PayDay на выбранном сервере (в настройках, изначально выключено).', 'Окно «Что нового» и история версий.']],
  ['0.4.0', ['Сборки: несколько папок с игрой и переключение над кнопкой «Играть».', 'Обновление всех сборок одной кнопкой.', 'Проверка версий скриптов по каталогу arz-wiki.com.', 'Напоминание Windows за 5 минут до PayDay.', 'Адрес ссылки в углу при наведении, блок для баннера.']],
  ['0.3.0', ['Цвета и логотип arz-wiki.com, новая иконка.', 'Логотипы серверов и отметки акций x2/x4 PayDay и доната.', 'Заметка к аккаунту на главном экране.', 'Автообновление лаунчера с проверкой подписи.']],
];
// Вопрос «да или нет» своим окном: системный confirm() в Tauri без разрешения ничего не показывает и считается согласием
let askDone = null;
function ask(text, yes = 'Да') {
  if (askDone) askDone(false);
  $('#ask-text').textContent = text; $('#ask-yes').textContent = yes; $('#ask').hidden = false; $('#ask-no').focus();
  return new Promise((r) => { askDone = (v) => { askDone = null; $('#ask').hidden = true; r(v); }; });
}
$('#ask-yes').addEventListener('click', () => askDone && askDone(true));
$('#ask-no').addEventListener('click', () => askDone && askDone(false));
$('#ask').addEventListener('click', (e) => { if (e.target.id === 'ask' && askDone) askDone(false); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && askDone) askDone(false); });
function modal(title, html) { $('#modal-title').textContent = title; $('#modal-body').innerHTML = html; $('#modal').hidden = false; }
$('#modal-x').addEventListener('click', () => { $('#modal').hidden = true; });
$('#modal').addEventListener('click', (e) => { if (e.target.id === 'modal') $('#modal').hidden = true; });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') $('#modal').hidden = true; });
function whatsNew(all, cur) {
  const l = all ? CHANGELOG : CHANGELOG.slice(0, 1);
  modal(all ? 'История версий' : `Что нового в версии ${l[0][0]}`, l.map(([v, items]) => `${all ? `<h3>Версия ${v}${v === cur ? ' <span class="news-tag new">у вас</span>' : ''}</h3>` : ''}<ul>${items.map((i) => `<li>${esc(i)}</li>`).join('')}</ul>`).join('')
    + (all ? '' : '<div class="row gap modal-foot"><button class="btn" id="modal-all">История версий</button></div>'));
  const b = $('#modal-all'); if (b) b.onclick = () => whatsNew(true, cur);
}
$('#whatsnew-open').addEventListener('click', async () => { drawer(false); whatsNew(true, await invoke('app_version')); });
// после обновления один раз показываем, что изменилось
async function autoWhatsNew() {
  const v = await invoke('app_version');
  if (localStorage.getItem('arzSeenVer') === v) return;
  localStorage.setItem('arzSeenVer', v);
  if (CHANGELOG[0][0] === v) whatsNew(false, v);
}
$('#ui-promo').addEventListener('change', (e) => {
  ui.set('promoNotify', e.target.checked);
  if (e.target.checked) toast('pdx', 'ok', 'Уведомления об акциях включены', 'Windows сообщит об x2 и x4 на выбранном и избранных серверах и о новых ивентах.', null, 5000);
});

// ---------- рекламный баннер ----------
let adI = 0;
function showAd() {
  const l = state.ads || [], a = l[adI % (l.length || 1)], el = $('#ad');
  el.hidden = !a;
  if (!a) return;
  el.dataset.ad = a.url;
  el.classList.toggle('text', !a.image);
  el.innerHTML = `${a.image ? `<img src="${esc(a.image)}" alt="">` : ''}<span class="ad-text"><b>${esc(a.title)}</b><span>${esc(a.text)}</span></span>${a.ad ? '<i class="ad-mark">реклама</i>' : ''}`;
}
async function loadBanners() {
  if (SAVER) return;
  state.ads = await invoke('get_banners');
  showAd();
}
setInterval(() => { if ((state.ads || []).length > 1) { adI++; showAd(); } }, 20000);
$('#ad').addEventListener('click', () => invoke('open_ad', { url: $('#ad').dataset.ad }).catch(() => {}));
// баннеру не хватило места по высоте — прячем, чтобы не торчал обрезок
new ResizeObserver(() => { const el = $('#ad'); el.classList.toggle('tiny', !el.hidden && el.offsetHeight < 60); }).observe($('.play'));

// ---------- файлы игры ----------
let lastScan = null;
async function runScan(onlyBase) {
  const st = $('#upd-status');
  if (needNet(st)) return;
  $('#dl-btn').disabled = true; $('#upd-list').innerHTML = '';
  setStatus(st, 'Скачиваю список файлов с CDN Аризоны…');
  try {
    lastScan = await invoke('check_files', { onlyBase });
    const r = lastScan;
    setStatus(st, `Проверено ${r.total}, в порядке ${r.ok}, отличается ${r.changed.length} (${fmtMB(r.download_bytes)}). CDN: ${r.cdn}`, r.changed.length ? '' : 'ok');
    $('#upd-list').innerHTML = r.changed.slice(0, 500).map((c) => `<li><span>${esc(c.path)}</span><span class="muted">${esc(c.reason)}</span><span>${fmtMB(c.size)}</span></li>`).join('');
    $('#dl-btn').disabled = !r.changed.length;
    $('#dl-btn').textContent = r.changed.length ? `Скачать изменённые (${r.changed.length}, ${fmtMB(r.download_bytes)})` : 'Скачать изменённые';
  } catch (e) { setStatus(st, String(e), 'err'); }
}
$('#chk-base').addEventListener('click', () => runScan(true));
$('#chk-all').addEventListener('click', () => runScan(false));
$('#dl-btn').addEventListener('click', async () => {
  if (!lastScan) return;
  const st = $('#upd-status');
  $('#dl-btn').disabled = true;
  try {
    const n = await invoke('download_files', { paths: lastScan.changed.map((c) => c.path) });
    setStatus(st, `Скачано и проверено файлов: ${n}`, 'ok');
    $('#upd-list').innerHTML = '';
  } catch (e) { setStatus(st, 'Ошибка докачки: ' + e, 'err'); $('#dl-btn').disabled = false; }
});
// Скорость загрузки: среднее за последние 10 секунд, отдельно для каждой сборки
const speeds = {};
function speedOf(key, done, total) {
  const now = Date.now(), l = (speeds[key] = speeds[key] || []);
  if (l.length && done < l[l.length - 1][1]) l.length = 0; // началась новая загрузка
  l.push([now, done]);
  while (l.length > 2 && now - l[0][0] > 10000) l.shift();
  const [t0, d0] = l[0], v = now - t0 > 1500 ? Math.max(0, (done - d0) / (now - t0) * 1000) : 0;
  if (!v || done >= total) return '';
  const left = (total - done) / v;
  return ` · ${fmtMB(v)}/с · осталось ${left < 60 ? 'меньше минуты' : `${Math.ceil(left / 60)} мин`}`;
}
if (T) T.event.listen('upd-progress', ({ payload: p }) => {
  const pct = p.total ? Math.round((p.done / p.total) * 100) : 0;
  if (p.tag) { allRow(p.tag, p.stage === 'download' ? `скачиваю ${fmtMB(p.done)} из ${fmtMB(p.total)}${speedOf(p.tag, p.done, p.total)}` : `проверяю ${p.done} из ${p.total}`, '', pct); return; }
  $('#upd-bar').style.width = pct + '%';
  $('#dock-line').style.width = pct + '%';
  if (p.stage === 'download') {
    const sp = speedOf('', p.done, p.total);
    setStatus($('#upd-status'), `Скачиваю ${p.file} — ${fmtMB(p.done)} из ${fmtMB(p.total)}${sp}`);
    if (state.gameUpdating) setStatus($('#play-status'), `Обновляю игру: ${fmtMB(p.done)} из ${fmtMB(p.total)}${sp}`);
  }
  else if (p.file) setStatus($('#upd-status'), `Проверяю ${p.done} из ${p.total}: ${p.file}`);
});

// ---------- лента arz-wiki ----------
async function loadFeed() {
  let f = SAVER ? { news: [], scripts: [], posts: [] } : await invoke('get_feed');
  if (f.news.length || f.scripts.length) cache.set('feed', f);
  else {
    const c = cache.get('feed');
    if (c) f = c.v;
    else if (!SAVER) toast('wiki', 'err', 'Статьи arz-wiki.com не загрузились', 'Проверьте интернет или VPN.', { label: 'Повторить', run: () => loadFeed().catch(() => {}) });
  }
  if (!f.news.length) f.news = f.posts;
  state.feed = f;
  renderEvents(); if (f.news.length && !SAVER) eventNotify(f.news);
  const date = (d) => (d ? new Date(d).toLocaleDateString('ru') : '');
  $('#news-grid').innerHTML = f.news.length
    ? f.news.slice(0, 12).map((n) => `<div class="news-card" data-url="${esc(n.url)}">
        <div class="news-cover">${n.image ? `<img src="${esc(n.image)}" alt="" loading="lazy">` : ''}</div>
        <div class="news-body"><div class="news-title">${esc(n.title)}</div>
        <div class="news-meta">${n.tag ? `<span class="news-tag">${esc(n.tag)}</span>` : ''}<span>${date(n.date)}</span></div></div></div>`).join('')
    : '<div class="muted">Статьи не загрузились. Их можно читать на <a data-url="https://arz-wiki.com/articles/">arz-wiki.com</a>.</div>';
  // Главная: две свежие новости карточками
  $('#home-news').innerHTML = f.news.some((n) => n.image)
    ? f.news.filter((n) => n.image).slice(0, 3).map((n) => `<div class="slide" data-url="${esc(n.url)}">
        ${n.image ? `<img src="${esc(n.image)}" alt="" loading="lazy">` : ''}<span>${esc(n.title)}</span></div>`).join('')
    : f.posts.length
      ? f.posts.slice(0, 3).map((n) => `<div class="slide text" data-url="${esc(n.url)}"><span>${esc(n.title)}</span><em>${date(n.date)}</em></div>`).join('')
      : ['Скрипты и моды|https://arz-wiki.com/scripts/|каталог с описаниями', 'Гайды для новичков|https://arz-wiki.com/articles/|заработок, работы, семьи', 'Чат в Telegram|https://t.me/arizona_wiki_chat|вопросы и общение']
          .map((x) => x.split('|')).map(([t, u, d]) => `<div class="slide text" data-url="${u}"><span>${t}</span><em>${d}</em></div>`).join('');
  // Свой фон с нашего сервера (если задан в ленте) важнее арта обновления
  if (f.background) { state.ownBg = f.background; setPhoto(); }
  setSeason(f.theme);
  const seen = state.settings.seen_scripts || {};
  let fresh = 0;
  $('#feed-scripts').innerHTML = f.scripts.length
    ? f.scripts.slice(0, 8).map((p) => {
        const isNew = seen[p.id] !== p.version;
        if (isNew) fresh++;
        return `<div class="news-card" data-url="${esc(p.url)}"><div class="news-cover">${p.image ? `<img src="${esc(p.image)}" alt="" loading="lazy">` : ''}</div>
          <div class="news-body"><div class="news-title">${esc(p.title)}</div><div class="news-meta">${isNew ? '<span class="news-tag new">новое</span>' : ''}${p.version ? `<span>v${esc(p.version)}</span>` : ''}<span>${date(p.date)}</span></div></div></div>`;
      }).join('')
    : '<div class="muted">Скрипты не загрузились. <a data-url="https://arz-wiki.com/arz-rp/scripts/">Открыть на сайте</a></div>';
  $('#scripts-new').hidden = !fresh;
  $('#scripts-new').textContent = fresh;
  // Отмечаем увиденными при клике по ленте скриптов
  $('#feed-scripts').onclick = () => {
    f.scripts.forEach((p) => { seen[p.id] = p.version; });
    state.settings.seen_scripts = seen; saveSettings();
    $('#scripts-new').hidden = true;
    $$('#feed-scripts .new').forEach((x) => x.remove());
  };
}

// ---------- окно: своя рамка, мини-режим ----------
document.addEventListener('click', async (e) => {
  const w = e.target.closest('[data-win]'), m = e.target.closest('[data-mode]');
  if (w) {
    if (w.dataset.win === 'close' && state.settings && state.settings.opts.tray_close && !localStorage.getItem('arzTrayHint')) {
      localStorage.setItem('arzTrayHint', '1');
      invoke('win_notify', { title: 'Лаунчер свёрнут в трей', body: 'Он у часов. Закрыть совсем: правая кнопка по значку, «Выход».' }).catch(() => {});
    }
    invoke('win_action', { action: w.dataset.win });
  }
  if (m) {
    const mode = m.dataset.mode;
    document.body.classList.toggle('mode-mini', mode === 'mini');
    state.settings.ui_mode = mode;
    await invoke('set_mode', { mode });
    if (mode === 'mini') { refreshKill(); toastHide('scr'); }
  }
});
if (T) {
  const cw = T.window.getCurrentWindow();
  const syncMax = async () => document.body.classList.toggle('maximized', await cw.isMaximized());
  cw.onResized(syncMax);
}

function renderMini() {
  const total = state.servers.reduce((a, s) => a + s.online, 0);
  $('#mini-online').textContent = total ? total.toLocaleString('ru') : '—';
  const x = state.selected;
  $('#mini-srv-name').textContent = x ? x.name : 'выберите';
  $('#mini-srv-num').textContent = x ? String(x.number).padStart(2, '0') : '';
  $('#mini-srv-online').textContent = x ? x.online : '';
  $('#mini-list').innerHTML = state.servers.map((s) => `<li data-mini-n="${s.number}" class="${x && x.number === s.number ? 'on' : ''}">
    <span>${s.number}</span><b>${esc(s.name)}</b><em>${s.online}</em></li>`).join('');
}
$('#mini-srv-btn').addEventListener('click', () => { $('#mini-list').hidden = !$('#mini-list').hidden; $('#mini-builds').hidden = true; });
$('#mini-build-btn').addEventListener('click', () => { $('#mini-builds').hidden = !$('#mini-builds').hidden; $('#mini-list').hidden = true; });
$('#mini-builds').addEventListener('click', async (e) => {
  const li = e.target.closest('[data-mini-b]');
  if (!li) return;
  $('#mini-builds').hidden = true;
  if (!li.dataset.miniB) { $('#mini [data-mode="full"]').click(); document.querySelector('.tab[data-tab="files"]').click(); return; }
  try { applyBuilds(await invoke('build_use', { id: li.dataset.miniB })); setStatus($('#mini-status'), `Выбрана сборка «${activeBuild()?.name || ''}»`); }
  catch (err) { setStatus($('#mini-status'), String(err), 'err'); }
});
$('#mini-list').addEventListener('click', (e) => {
  const li = e.target.closest('[data-mini-n]');
  if (!li) return;
  state.selected = state.servers.find((s) => s.number === +li.dataset.miniN);
  state.settings.last_server = state.selected.number; saveSettings();
  $('#mini-list').hidden = true;
  renderMini(); renderServers(); renderSelected();
});
document.addEventListener('click', (e) => { if (!e.target.closest('#mini-select')) $('#mini-list').hidden = true; if (!e.target.closest('#mini-bsel')) $('#mini-builds').hidden = true; });
$('#mini-nick').addEventListener('input', (e) => { $('#nick').value = e.target.value; state.settings.nick = e.target.value.trim(); saveSettings(); });

$('#mini-start').addEventListener('click', async () => {
  const b = $('#mini-start');
  b.disabled = true; b.querySelector('.spinner').hidden = false;
  const ok = await doLaunch($('#mini-status'));
  setTimeout(() => { b.disabled = false; b.querySelector('.spinner').hidden = true; refreshKill(); }, ok ? 4000 : 0);
});
let crashSeen = '';
async function refreshKill() {
  const g = await invoke('game_state'), n = g.count, dead = g.crashed.length;
  $('#kill-badge').hidden = !n;
  $('#kill-badge').textContent = n;
  $('#running').hidden = !n;
  $('#running').classList.toggle('is-crashed', !!dead);
  // игра упала, но висит с окном ошибки — это не «запущена»
  $('#running-text').textContent = dead ? (dead === n ? 'Игра вылетела' : 'Вылетела копия игры') : n > 1 ? `Игра запущена · окон: ${n}` : 'Игра запущена';
  $('#running').title = dead ? `Окно ошибки: ${g.crashed[0] || 'без названия'}. Нажмите, чтобы закрыть игру. «Играть» тоже закроет вылетевшую копию сама.` : 'Принудительно закрыть игру (все окна gta_sa.exe)';
  const key = g.crashed.join('|');
  if (dead && key !== crashSeen) toast('crash', 'err', 'Игра вылетела', `Окно ошибки: «${g.crashed[0] || 'без названия'}». Закрыть её — кнопка «Игра вылетела» под «Играть». «Разобрать» покажет, что виновато.`, { label: 'Разобрать', run: () => { document.querySelector('.tab[data-tab="tools"]').click(); runTroubles(true); } }, 0);
  if (!dead) toastHide('crash');
  crashSeen = key;
  return n;
}
async function killGame(st) {
  const cnt = await invoke('game_count');
  if (!cnt) { setStatus(st, 'Игра не запущена'); return; }
  const crashedOnly = $('#running').classList.contains('is-crashed') && cnt === 1;
  if (!crashedOnly && !await ask(cnt > 1 ? `Запущено копий игры: ${cnt}. Закрыть все?` : 'Принудительно закрыть игру? Несохранённое в игре пропадёт.', 'Закрыть игру')) return;
  const n = await invoke('game_kill');
  setStatus(st, n ? `Закрыто процессов gta_sa.exe: ${n}` : 'Игра не запущена');
  setTimeout(refreshKill, 800);
}
$('#running').addEventListener('click', () => killGame($('#play-status')));
$('#mini-kill').addEventListener('click', () => killGame($('#mini-status')));
setInterval(() => { if (document.body.classList.contains('mode-mini')) refreshKill(); }, 3000);

// ---------- автообновление лаунчера ----------
// auto — при запуске: ставим сами, если игра не запущена. Одну версию сами пробуем только раз, чтобы не зациклиться.
async function checkUpdate(auto = false, manual = false) {
  if (SAVER) { if (manual) needNet(); return; }
  const r = await invoke('check_update');
  $('#ver-line').textContent = `версия ${r.current}`;
  $('#foot-ver').textContent = 'v' + r.current;
  if (!r.available) {
    if (manual) r.error ? toast('upd', 'err', 'Не удалось проверить обновления', 'Проверьте интернет или VPN.') : toast('upd', 'ok', 'У вас последняя версия', `arz-wiki launcher ${r.current}`, null, 5000);
    return;
  }
  const v = r.available.version;
  $('#update-text').textContent = `Вышла версия ${v} (у вас ${r.current})${r.available.size ? `, скачать ${fmtMB(r.available.size)}` : ''}.${r.available.notes ? ' ' + r.available.notes : ''}`;
  $('#update-bar').hidden = false;
  setStatus($('#mini-status'), `Доступна версия ${v} — откройте полное окно и нажмите «Обновить»`);
  if (manual) toast('upd', 'info', `Вышла версия ${v}`, r.available.notes || 'Нажмите «Обновить» — лаунчер перезапустится сам.', { label: 'Обновить', run: () => $('#update-btn').click() }, 0);
  if (auto && ui.get('autoupd', true) && localStorage.getItem('arzUpdTried') !== v && !(await invoke('game_count'))) {
    localStorage.setItem('arzUpdTried', v);
    toast('upd', 'info', `Ставлю обновление ${v}`, 'Лаунчер перезапустится сам.', null, 0);
    $('#update-btn').click();
  }
}
$('#upd-check').addEventListener('click', () => checkUpdate(false, true).catch(() => {}));
$('#ui-autoupd').addEventListener('change', (e) => { ui.set('autoupd', e.target.checked); drawFoot(); });
// Полоска внизу: включено ли автообновление, и кнопка на случай, если лаунчер перестал работать
function drawFoot() {
  const on = ui.get('autoupd', true) && !SAVER;
  $('#ui-autoupd').checked = on;
  $('#ui-autoupd').disabled = SAVER;
  $('.foot').hidden = on; // пока автообновление включено, полоска не нужна
  $('.foot').classList.toggle('is-saver', SAVER);
  if (SAVER) {
    $('#foot-upd').classList.add('off');
    $('#foot-upd-text').textContent = 'Экономия трафика: лаунчер не выходит в интернет, автообновление выключено';
    $('#foot-toggle').textContent = 'выключить экономию';
    $('#foot-toggle').title = 'Лаунчер снова будет загружать новости, серверы и обновления';
    return;
  }
  $('#foot-upd').classList.toggle('off', !on);
  $('#foot-upd-text').textContent = on ? 'Автообновление включено' : 'Автообновление выключено';
  $('#foot-toggle').textContent = on ? 'выключить' : 'включить';
  $('#foot-toggle').title = on ? 'Лаунчер перестанет обновляться сам. Новые версии — только по кнопке «Проверить обновления»' : 'Лаунчер снова будет обновляться сам при запуске';
}
$('#foot-toggle').addEventListener('click', () => {
  if (SAVER) { setSaver(false); return; }
  const on = !ui.get('autoupd', true);
  ui.set('autoupd', on); drawFoot();
  toast('autoupd', on ? 'ok' : 'info', on ? 'Автообновление включено' : 'Автообновление выключено', on ? 'Новые версии лаунчер поставит сам при запуске.' : 'Теперь проверяйте обновления кнопкой внизу окна.', null, 5000);
});
$('#foot-check').addEventListener('click', () => checkUpdate(false, true).catch(() => {}));
$('#ui-saver').addEventListener('change', (e) => setSaver(e.target.checked));
{
  const t = sessionStorage.getItem('arzSaverToast');
  sessionStorage.removeItem('arzSaverToast');
  if (t === '1') toast('saver', 'ok', 'Экономия трафика включена', 'Лаунчер больше не выходит в интернет: новости, серверы, пинг и автообновление выключены. Игра запускается как обычно.', null, 9000);
  else if (t === '0') toast('saver', 'ok', 'Экономия трафика выключена', 'Лаунчер снова загружает новости, серверы и обновления.', null, 5000);
}
$('#ui-payday').addEventListener('change', async (e) => {
  const on = e.target.checked;
  try { await invoke('payday_notify_set', { on }); state.settings.payday_notify = on; const tr = state.settings.opts.tray_close; if (on) toast('pd', 'ok', 'Напоминание о PayDay включено', 'Сейчас Windows покажет пробное уведомление.' + (tr ? '' : ' Чтобы напоминания приходили и после закрытия окна, включите трей.'), tr ? null : { label: 'Включить трей', run: () => setTray(true) }, 12000); }
  catch (err) { e.target.checked = !on; toast('pd', 'err', 'Не удалось включить напоминание', String(err)); }
});
$('#update-btn').addEventListener('click', async () => {
  $('#update-btn').disabled = true;
  $('#update-text').textContent = 'Скачиваю обновление…';
  try { await invoke('install_update'); } catch (e) { console.warn(e); toastHide('upd'); toast('upd', 'err', 'Обновление не установилось', 'Осталась прежняя версия. Попробуйте ещё раз чуть позже.'); $('#update-text').textContent = 'Обновление не установилось: ' + e; $('#update-btn').disabled = false; }
});

// Обновление лаунчера маленькое и качается секунды, поэтому скорость считаем с самого начала загрузки
let selfT0 = 0;
function selfSpeed(done) {
  if (!selfT0 || !done) { selfT0 = Date.now(); return ''; }
  const ms = Date.now() - selfT0;
  return ms > 300 ? ` · ${fmtMB(done / ms * 1000)}/с` : '';
}
if (T) T.event.listen('self-update-progress', ({ payload: [done, total] }) => {
  const t = done >= total ? 'Скачано ' + fmtMB(total) + ', проверяю подпись…' : `Скачиваю обновление: ${fmtMB(done)} из ${fmtMB(total)} (${Math.floor(done / Math.max(total, 1) * 100)}%)${selfSpeed(done)}`;
  $('#update-text').textContent = t;
  setStatus($('#mini-status'), t);
});

window.addEventListener('error', (e) => { const el = $('#play-status'); if (el) setStatus(el, 'Ошибка интерфейса: ' + e.message, 'err'); });
window.addEventListener('unhandledrejection', (e) => { const el = $('#play-status'); if (el) setStatus(el, 'Ошибка: ' + (e.reason && e.reason.message || e.reason), 'err'); });

// ---------- сцена «Неон-Аризона» ----------
(function scene() {
  const stars = $('#stars');
  if (stars) {
    let h = '';
    for (let i = 0; i < 140; i++) {
      const x = Math.random() * 1600, y = Math.random() * 470, r = Math.random() < 0.12 ? 1.8 : 0.9 + Math.random() * 0.6;
      h += `<circle cx="${x.toFixed(0)}" cy="${y.toFixed(0)}" r="${r.toFixed(1)}" fill="#fff" opacity="${(0.35 + Math.random() * 0.6).toFixed(2)}"${Math.random() < 0.25 ? ' class="tw" style="animation-delay:' + (Math.random() * 4).toFixed(1) + 's"' : ''}/>`;
    }
    stars.innerHTML = h;
  }
  // та же сцена в мини-режиме
  const svg = document.querySelector('#bg .scene');
  if (svg) $('#mini-bg').appendChild(svg.cloneNode(true));
  const mi = document.createElement('img'); mi.id = 'mini-bg-img'; mi.alt = ''; $('#mini-bg').appendChild(mi);
  // параллакс от мыши
  let tx = 0, ty = 0, cx = 0, cy = 0;
  document.addEventListener('mousemove', (e) => { tx = e.clientX / innerWidth - 0.5; ty = e.clientY / innerHeight - 0.5; });
  const layers = $$('.scene .layer');
  const photo = $('#bg-img');
  (function tick() {
    if (document.body.classList.contains('simple')) { setTimeout(tick, 1000); return; }
    cx += (tx - cx) * 0.06; cy += (ty - cy) * 0.06;
    photo.style.transform = `translate(${(-cx * 22).toFixed(2)}px, ${(-cy * 14).toFixed(2)}px)`;
    for (const l of layers) { const d = +l.dataset.depth; l.setAttribute('transform', `translate(${(-cx * d).toFixed(2)} ${(-cy * d * 0.5).toFixed(2)})`); }
    requestAnimationFrame(tick);
  })();
})();

// Сезон: снег зимой (декабрь–февраль) или по команде с сайта (theme: "snow" / "none").
let snowOn = false;
function setSeason(theme) {
  const m = new Date().getMonth();
  state.theme = theme || state.theme || 'auto';
  const th = state.theme;
  const want = !ui.get('simple', false) && ui.get('snow', true) && (th === 'snow' || (th === 'auto' && (m === 11 || m <= 1)));
  $('#snow').hidden = !want;
  if (want && !snowOn) startSnow();
  if (!want) snowOn = false;
}
function startSnow() {
  snowOn = true;
  const c = $('#snow'), g = c.getContext('2d');
  let flakes = [];
  const fit = () => { c.width = innerWidth; c.height = innerHeight; flakes = Array.from({ length: Math.round(innerWidth / 14) }, () => ({ x: Math.random() * c.width, y: Math.random() * c.height, r: 1 + Math.random() * 2.2, v: 0.4 + Math.random() * 1.0, w: Math.random() * 6.28 })); };
  fit(); addEventListener('resize', fit);
  (function fall() {
    g.clearRect(0, 0, c.width, c.height);
    if (!snowOn) return;
    g.fillStyle = 'rgba(255,255,255,.8)';
    for (const f of flakes) {
      f.y += f.v; f.w += 0.01; f.x += Math.sin(f.w) * 0.3;
      if (f.y > c.height) { f.y = -4; f.x = Math.random() * c.width; }
      g.beginPath(); g.arc(f.x, f.y, f.r, 0, 6.28); g.fill();
    }
    requestAnimationFrame(fall);
  })();
}
setSeason('auto');

// Счётчик онлайна «перелистывается» к новому значению
function countUp(el, to) {
  const from = +(el.dataset.v || 0); el.dataset.v = to;
  const t0 = performance.now(), dur = from ? 700 : 1200;
  (function step(t) {
    const k = Math.min(1, (t - t0) / dur), e = 1 - Math.pow(1 - k, 3);
    el.textContent = Math.round(from + (to - from) * e).toLocaleString('ru');
    if (k < 1) requestAnimationFrame(step);
  })(t0);
}

// График общего онлайна за сутки — по почасовым точкам из API Аризоны
function drawHistory(servers) {
  const by = {};
  servers.forEach((s) => (s.plot || []).forEach(([tm, on]) => { const h = Math.round(tm / 3600); (by[h] = by[h] || [0, 0]); by[h][0] += on; by[h][1]++; }));
  // берём только часы, где отметились почти все серверы
  const pts = Object.entries(by).filter(([, v]) => v[1] >= servers.length * 0.8).map(([h, v]) => [+h, v[0]]).sort((a, b) => a[0] - b[0]);
  $('#spark').toggleAttribute('hidden', pts.length < 3); // у SVG нет свойства hidden
  if (pts.length < 3) { $('#spark-cap').textContent = ''; return; }
  const ys = pts.map((p) => p[1]), min = Math.min(...ys), max = Math.max(...ys), t0 = pts[0][0], span = pts[pts.length - 1][0] - t0;
  $('#spark-line').setAttribute('points', pts.map(([h, y]) => `${((h - t0) / span * 160).toFixed(1)},${(37 - (y - min) / Math.max(1, max - min) * 33).toFixed(1)}`).join(' '));
  const pk = pts.find((p) => p[1] === max);
  $('#spark-cap').textContent = `пик за сутки ${max.toLocaleString('ru')} в ${clock(pk[0] * 3600000)}`;
}

// ---------- старт ----------
(async () => {
  try { await loadSettings(); } catch (e) { setStatus($('#play-status'), 'Настройки: ' + e, 'err'); return; }
  loadServers(true);
  lastGameDir = state.settings.game_dir;
  setTimeout(() => checkGameUpdate(), 3000);
  loadFeed().catch(() => {});
  loadOfficial().catch(() => {});
  invoke('app_version').then((v) => { $('#ver-line').textContent = 'версия ' + v; $('#foot-ver').textContent = 'v' + v; });
  loadBanners().catch(() => {});
  loadTools().catch(() => {});
  setTimeout(() => checkScripts(false), 4000);
  checkUpdate(true).catch(() => {});
  setInterval(() => checkUpdate().catch(() => {}), 3 * 3600000);
  const tab = await invoke('start_tab');
  initInstall().catch(() => {});
  invoke('autostart_get').then((v) => { $('#ui-autostart').checked = v; }).catch(() => {});
  invoke('just_installed').then((v) => { if (v) toast('installed', 'ok', 'Лаунчер установлен на компьютер', 'Ярлык «arz-wiki launcher» теперь на рабочем столе и в меню «Пуск». Файл из «Загрузок» можно удалить.', null, 12000); }).catch(() => {});
  if (!tab && needSetup()) { localStorage.setItem('arzSeenVer', await invoke('app_version')); openSetup(); }
  else if (!tab) autoWhatsNew().catch(() => {});
  if (tab === 'settings') drawer(true);
  else if (tab === 'whatsnew') whatsNew(false, '0.5.0');
  else if (tab === 'fork') { document.querySelector('.tab[data-tab="files"]').click(); document.querySelector('[data-b-fork]')?.click(); }
  else if (tab === 'diag') { document.querySelector('.tab[data-tab="tools"]').click(); $('#diag-run').click(); setTimeout(() => $('#diag-status').scrollIntoView({ block: 'end' }), 2500); }
  else if (tab === 'minibuild') $('#mini-build-btn').click();
  else if (tab === 'accpop') $('#acc-open').click();
  else if (tab === 'buildpop') $('#build-open').click();
  else if (tab === 'hover') setTimeout(() => document.querySelector('#home-news [data-url]')?.dispatchEvent(new MouseEvent('mouseover', { bubbles: true })), 5000);
  else if (tab === 'paydaytest') $('#ui-payday').click();
  else if (tab === 'allcheck') { document.querySelector('.tab[data-tab="files"]').click(); buildPane('upd'); $('#all-check').click(); }
  else if (tab === 'scripts') { document.querySelector('.tab[data-tab="files"]').click(); await checkScripts(true); $('.content').scrollTop = $('#scr-out').offsetTop - 160; }
  else if (tab) { const b = document.querySelector(`.tab[data-tab="${tab === 'play' ? 'home' : tab}"]`); if (b) b.click(); }
  refreshKill().catch(() => {});
  setInterval(() => loadServers(false), 60000);
  setInterval(() => loadOfficial().catch(() => {}), 30 * 60000);
})();

// ---------- официальные новости Arizona RP и фон-обновление ----------
function setPhoto() {
  const src = ui.get('simple', false) ? '' : state.ownBg || (!SAVER && ui.get('photo', true) && state.official && state.official.news[0] ? state.official.news[0].image : '');
  const bg = $('#bg'), mbg = $('#mini-bg');
  if (!src) { bg.classList.remove('photo'); mbg.classList.remove('photo'); return; }
  for (const [im, box] of [[$('#bg-img'), bg], [$('#mini-bg-img'), mbg]]) {
    if (!im) continue;
    if (im.dataset.src === src) { box.classList.add('photo'); continue; }
    im.dataset.src = src;
    im.onload = () => box.classList.add('photo');
    im.onerror = () => box.classList.remove('photo');
    im.src = src;
  }
}
async function loadOfficial() {
  const o = SAVER ? { news: [] } : await invoke('get_official');
  if (o.news.length) cache.set('official', o);
  else if (state.official) return; // сеть моргнула — оставляем то, что уже показано
  else { const c = cache.get('official'); if (c) Object.assign(o, c.v); }
  state.official = o;
  const top = o.news[0];
  if (top) {
    $('#hero-kick').textContent = 'СЕЙЧАС В ИГРЕ';
    $('#hero-date').textContent = top.date;
    $('#hero-title').textContent = top.title;
    $('#hero-desc').textContent = top.description;
  }
  if (state.servers.length) { renderPromos(); renderEvents(); }
  $('#off-grid').innerHTML = o.news.length
    ? o.news.map((n, i) => `<div class="off" data-url="${esc(n.url)}" title="Открыть новость на arizona-rp.com">
        ${n.image ? `<img src="${esc(n.image)}" alt="" loading="lazy">` : ''}
        ${i === 0 ? '<span class="off-now">ТЕКУЩЕЕ ОБНОВЛЕНИЕ</span>' : ''}
        <div class="off-body"><div class="off-date">${esc(n.date)}</div><div class="off-title">${esc(n.title)}</div><div class="off-desc">${esc(n.description)}</div></div></div>`).join('')
    : `<div class="muted">Не удалось загрузить новости. Проверьте интернет или откройте <a data-url="https://arizona-rp.com/">arizona-rp.com</a>.</div>`;
  setPhoto();
}
$('#ui-photo').addEventListener('change', (e) => { ui.set('photo', e.target.checked); setPhoto(); });
$('#ui-snow').addEventListener('change', (e) => { ui.set('snow', e.target.checked); setSeason(); });

// ---------- поиск по arz-wiki.com ----------
$('#wiki-search').addEventListener('keydown', (e) => {
  const q = e.target.value.trim();
  if (e.key !== 'Enter' || !q) return;
  openUrl('https://arz-wiki.com/?s=' + encodeURIComponent(q));
  e.target.select();
});
document.addEventListener('keydown', (e) => {
  if (e.ctrlKey && (e.key === 'k' || e.key === 'f' || e.key === 'л' || e.key === 'а')) { e.preventDefault(); $('#wiki-search').focus(); }
});

// ---------- PayDay: в начале каждого часа ----------
function tickPayday() {
  const d = new Date(), left = 3600 - (d.getMinutes() * 60 + d.getSeconds());
  const el = $('#payday');
  el.textContent = `${String(Math.floor(left / 60)).padStart(2, '0')}:${String(left % 60).padStart(2, '0')}`;
  el.classList.toggle('soon', left <= 300);
}
tickPayday(); setInterval(tickPayday, 1000);

const dayKey = (d = new Date()) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
// Плашка «Игра запущена» на главной
setInterval(() => { if (!document.hidden) refreshKill().catch(() => {}); }, 30000);

// ---------- установка игры с нуля ----------
const fmtGB = (b) => (b / 1073741824).toLocaleString('ru', { maximumFractionDigits: 1 }) + ' ГБ';
let insOn = false, insSpeed = [];
function insView() {
  const un = !insOn && !!state.settings.installing;
  if (insOn || un) $('#ins-card').hidden = false;
  $('#ins-close').hidden = insOn || un;
  $('#ins-start').hidden = insOn; $('#ins-stop').hidden = !insOn; $('#ins-forget').hidden = !un; $('#ins-prog').hidden = !insOn;
  $('#ins-start').textContent = un ? 'Продолжить установку' : 'Установить';
  ['#ins-dir', '#ins-pick', '#ins-name'].forEach((s) => { $(s).disabled = insOn; });
}
async function insInfo() {
  const st = $('#ins-status');
  if (insOn) return null;
  try {
    const i = await invoke('install_info', { dir: $('#ins-dir').value });
    const low = i.free != null && !i.started && i.free < i.bytes + 1073741824;
    setStatus(st, `Игра занимает ${fmtGB(i.bytes)}, на диске свободно ${i.free == null ? 'неизвестно сколько' : fmtGB(i.free)}.${low ? ' Места не хватит, выберите другой диск.' : i.started ? ' Часть файлов уже скачана, установка продолжится.' : ''}`, low ? 'err' : '');
    return low ? null : i;
  } catch (e) { setStatus(st, String(e), 'err'); return null; }
}
$('#ins-dir').addEventListener('change', insInfo);
$('#ins-pick').addEventListener('click', async () => {
  const dir = await T.dialog.open({ directory: true, title: 'Где создать папку с игрой' });
  if (!dir) return;
  // пустую папку берём как есть, иначе создаём внутри новую
  let ok = true;
  try { await invoke('install_info', { dir }); } catch (e) { ok = false; }
  $('#ins-dir').value = ok ? dir : dir.replace(/[\\/]+$/, '') + '\\Arizona RP';
  insInfo();
});
$('#ins-start').addEventListener('click', async () => {
  if (insOn || needNet($('#ins-status'))) return;
  const st = $('#ins-status'), dir = $('#ins-dir').value, name = $('#ins-name').value;
  $('#ins-start').disabled = true;
  const info = await insInfo();
  $('#ins-start').disabled = false;
  if (!info) return;
  insOn = true; insSpeed = []; insView();
  $('#ins-bar').style.width = '0';
  setStatus(st, info.started ? 'Смотрю, что уже скачано…' : 'Начинаю загрузку с CDN Аризоны…');
  let err = '';
  try { applyBuilds(await invoke('install_start', { dir, name })); } catch (e) { err = String(e); }
  insOn = false;
  if (err) {
    state.settings.installing = (await invoke('get_settings')).installing;
    const stop = err === 'Загрузка остановлена';
    setStatus(st, stop ? 'Установка остановлена. Скачанное сохранено, нажмите «Продолжить установку».' : `${err}. Скачанное сохранено, можно продолжить.`, stop ? '' : 'err');
    if (!stop) toast('ins', 'err', 'Установка прервалась', 'Скачанное сохранено. Продолжите во вкладке «Сборки».', { label: 'Открыть', run: insOpen }, 0);
  } else {
    setStatus(st, 'Игра установлена и добавлена в сборки. Выберите сервер и нажмите «Играть».', 'ok');
    toast('ins', 'ok', 'Игра установлена', 'Проверяю, всё ли готово к запуску.', null, 10000);
    document.querySelector('.tab[data-tab="tools"]').click(); $('#diag-run').click();
  }
  $('#dock-line').style.width = ''; insView();
  setStatus($('#play-status'), err ? 'Установка игры не закончена' : 'Готово к запуску игры');
});
$('#ins-stop').addEventListener('click', () => { invoke('install_stop'); setStatus($('#ins-status'), 'Останавливаю…'); });
$('#ins-forget').addEventListener('click', async () => {
  if (!await ask(`Не продолжать установку? Скачанные файлы останутся в папке ${state.settings.installing}, удалить её можно самому.`, 'Не продолжать')) return;
  await invoke('install_forget'); state.settings.installing = ''; insView(); setStatus($('#ins-status'), '');
});
if (T) T.event.listen('install-progress', ({ payload: p }) => {
  if (!insOn) return;
  const pct = p.total ? p.done / p.total * 100 : 0, now = Date.now();
  insSpeed.push([now, p.done]);
  while (insSpeed.length > 2 && now - insSpeed[0][0] > 15000) insSpeed.shift();
  const [t0, d0] = insSpeed[0], v = now - t0 > 2000 ? Math.max(0, (p.done - d0) / (now - t0) * 1000) : 0, left = v ? (p.total - p.done) / v : 0;
  $('#ins-bar').style.width = pct.toFixed(1) + '%'; $('#dock-line').style.width = pct.toFixed(1) + '%';
  const s = `${fmtGB(p.done)} из ${fmtGB(p.total)}`;
  setStatus($('#ins-status'), `Скачано ${s}${v ? ` · ${fmtMB(v)}/с · осталось ${left < 90 ? 'около минуты' : `${Math.ceil(left / 60)} мин`}` : ''}`);
  setStatus($('#play-status'), `Устанавливаю игру: ${s}`);
});
function insOpen() {
  document.querySelector('.tab[data-tab="files"]').click();
  showCard('#ins-card');
}
$('#ins-open').addEventListener('click', insOpen);
$('#ins-close').addEventListener('click', () => { $('#ins-card').hidden = true; });
async function initInstall() {
  $('#ins-dir').value = state.settings.installing || await invoke('install_default_dir');
  insView();
  if (state.settings.installing) {
    setStatus($('#ins-status'), 'Установка не закончена. Продолжится с того же места.');
    toast('ins', 'info', 'Установка игры не закончена', 'Скачанное сохранилось.', { label: 'Продолжить', run: () => { insOpen(); $('#ins-start').click(); } }, 0);
  }
}
document.querySelector('.tab[data-tab="files"]').addEventListener('click', () => { if (!state.settings.installing && !insOn && !$('#ins-status').classList.contains('ok')) insInfo(); });

// ---------- первый запуск ----------
function needSetup() { const s = state.settings; return !s.nick && !s.accounts.length && !localStorage.getItem('arzSetup'); }
function openSetup() {
  $('#su-dir').value = state.settings.game_dir || '';
  $('#su-simple').checked = ui.get('simple', false);
  setStatus($('#su-status'), state.settings.game_dir ? 'Игру нашёл сам. Осталось вписать ник и выбрать сервер.' : 'Укажите папку с игрой. Если игры ещё нет, лаунчер её установит.');
  $('#setup').hidden = false; $('#su-nick').focus();
}
async function closeSetup(save, install) {
  const st = $('#su-status'), nick = $('#su-nick').value.trim(), dir = $('#su-dir').value.trim();
  if (save) {
    if (nick && !/^[A-Za-z0-9_\[\]\.\$@=()]{3,24}$/.test(nick)) { setStatus(st, 'Ник: 3–24 латинских символа, например Nick_Name', 'err'); return; }
    if (dir && !install && !sameDir(dir, state.settings.game_dir)) {
      try { applyBuilds(await invoke('build_save', { build: { id: '', name: 'Основная', dir, note: '', parent: '' } })); } catch (e) { setStatus(st, String(e), 'err'); return; }
    }
    if (nick) { $('#nick').value = nick; $('#mini-nick').value = nick; state.settings.nick = nick; }
    const srv = state.servers.find((x) => x.number === +$('#su-server').value);
    if (srv) { state.selected = srv; state.settings.last_server = srv.number; }
    ui.set('simple', $('#su-simple').checked); applySimple(); saveSettings();
    renderServers(); renderSelected(); renderMini(); syncAccount();
  }
  localStorage.setItem('arzSetup', '1');
  $('#setup').hidden = true;
  if (install) insOpen();
}
$('#su-ok').addEventListener('click', () => closeSetup(true, false));
$('#su-install').addEventListener('click', () => closeSetup(true, true));
$('#su-skip').addEventListener('click', () => closeSetup(false, false));
$('#su-pick').addEventListener('click', async () => { const d = await T.dialog.open({ directory: true, title: 'Папка с gta_sa.exe' }); if (d) $('#su-dir').value = d; });

// ---------- простой вид, трей, перенос настроек ----------
function applySimple() {
  const on = ui.get('simple', false);
  document.body.classList.toggle('simple', on);
  $('#ui-simple').checked = on;
  setPhoto(); setSeason();
}
$('#ui-simple').addEventListener('change', (e) => { ui.set('simple', e.target.checked); applySimple(); });
function setTray(on) { state.settings.opts.tray_close = on; $('#ui-tray').checked = on; saveSettings(); }
$('#ui-tray').addEventListener('change', (e) => setTray(e.target.checked));
$('#ui-autostart').addEventListener('change', async (e) => {
  const on = e.target.checked;
  try { await invoke('autostart_set', { on }); } catch (err) { e.target.checked = !on; toast('auto', 'err', 'Не получилось', String(err)); }
});
const UI_KEYS = ['simple', 'photo', 'snow', 'autoupd', 'promoNotify'];
$('#set-export').addEventListener('click', async () => {
  const path = await T.dialog.save({ title: 'Сохранить настройки', defaultPath: 'arz-wiki-launcher.json', filters: [{ name: 'Настройки', extensions: ['json'] }] });
  if (path) exportSettings(path);
});
async function exportSettings(path) {
  const st = $('#set-status'), view = {};
  UI_KEYS.forEach((k) => { const v = localStorage.getItem('arzUi.' + k); if (v != null) view[k] = v === '1'; });
  try { await invoke('settings_export', { path, ui: view }); setStatus(st, 'Настройки сохранены. Пароли в файл не записаны.', 'ok'); } catch (e) { setStatus(st, String(e), 'err'); }
}
$('#set-import').addEventListener('click', async () => {
  const path = await T.dialog.open({ title: 'Файл настроек', filters: [{ name: 'Настройки', extensions: ['json'] }] });
  if (path) importSettings(path);
});
async function importSettings(path) {
  try {
    const r = await invoke('settings_import', { path });
    UI_KEYS.forEach((k) => { if (k in r.ui) ui.set(k, r.ui[k]); });
    await loadSettings();
    if (state.settings.last_server && !state.selected) state.selected = state.servers.find((s) => s.number === state.settings.last_server) || null;
    renderServers(); renderSelected(); renderMini();
    const p = r.report;
    toast('import', 'ok', 'Настройки загружены', `Аккаунтов добавлено: ${p.accounts}, сборок: ${p.builds}.${p.skipped.length ? ` Нет на этом ПК: ${p.skipped.join(', ')}.` : ''} Пароли введите заново.`, null, 12000);
  } catch (e) { toast('import', 'err', 'Настройки не загрузились', String(e)); }
}

// ---------- вылеты и ошибки скриптов ----------
const fmtSize = (b) => (b >= 1073741824 ? fmtGB(b) : b > 0 && b < 104858 ? Math.max(1, Math.round(b / 1024)) + ' КБ' : fmtMB(b));
const when = (ms) => (ms ? `${new Date(ms).toLocaleDateString('ru')} ${clock(ms)}` : '');
let trLast = null;
async function runTroubles(scroll = false) {
  const st = $('#tr-status');
  setStatus(st, 'Читаю журналы…');
  let r;
  try { r = await invoke('troubles', { dir: null }); } catch (e) { setStatus(st, String(e), 'err'); return; }
  trLast = r;
  const c = r.crash, ml = r.ml, act = { files: 'Проверить файлы сборки', safe: 'Запустить без скриптов', mods: 'К модам ниже' };
  let h = '';
  h += `<div class="tr-sec"><h4>Последний вылет игры</h4>`;
  if (!c.found) h += '<div class="muted small">Журнала вылетов нет — игра не падала или в сборке нет crashes.asi.</div>';
  else {
    const fr = c.frames.slice(0, 4).map((f) => `${f.module}${f.func ? '::' + f.func : ''}`).join('\n');
    h += `<ul class="diag-list"><li class="${c.suspects.length ? 'bad' : 'warn'}"><i>!</i><div class="grow"><b>${esc(when(c.time_ms))}${c.reason ? ' · ' + esc(c.reason) : ''}</b><span>${esc(c.hint)}</span></div>
      <button class="btn" data-tr-act="${esc(c.action)}">${act[c.action] || 'Открыть'}</button></li></ul>
      <details><summary>Где упало</summary><pre>${esc(fr || 'стек вызовов не записан')}\n\nфайл: crashlog\\${esc(c.file)}</pre></details>`;
  }
  h += '</div>';
  h += `<div class="tr-sec"><h4>Ошибки скриптов${ml.time_ms ? ` · последний запуск ${esc(when(ml.time_ms))}` : ''}</h4>`;
  if (!ml.found) h += '<div class="muted small">Журнала MoonLoader нет: в этой сборке MoonLoader не установлен или игра с ним не запускалась.</div>';
  else if (!ml.scripts.length) h += `<div class="muted small">Ошибок нет. Загружено скриптов: ${ml.loaded}.</div>`;
  else h += `<ul class="diag-list">${ml.scripts.map((s) => `<li class="${s.died ? 'bad' : 'warn'}"><i>${s.died ? '✕' : '!'}</i>
      <div class="grow"><b>${esc(s.name)}${s.file && s.file !== s.name ? ` <span class="muted small">${esc(s.file)}</span>` : ''}</b><span>${s.died ? 'Скрипт упал и выключился' : `Ошибок: ${s.errors}`}${s.died && s.errors ? `, ошибок: ${s.errors}` : ''}</span>
      ${s.first ? `<details><summary>Текст ошибки</summary><pre>${esc(s.first)}</pre></details>` : ''}</div>
      ${s.file ? `<button class="btn" data-tr-off="${esc(s.file)}" title="Переименует скрипт в .off — MoonLoader перестанет его загружать. Включить обратно можно во вкладке «Сборки»">Отключить</button>` : ''}</li>`).join('')}</ul>`;
  h += '</div>';
  h += `<div class="tr-sec" id="tr-mods"><h4>Сторонние моды в папке игры (.asi)</h4>`;
  h += r.mods.length ? `<div class="muted small">Их нет в официальных файлах Аризоны. Если игра вылетает, отключайте по одному: файл получит окончание .arzoff, вернуть можно здесь же.</div>
    <ul class="scr-list">${r.mods.map((m) => `<li class="${m.on ? '' : 'is-off'}"><span class="scr-name">${esc(m.file)}</span><span class="scr-ver">${fmtSize(m.size)}</span>
      <label class="switch" title="${m.on ? 'Выключить' : 'Включить'}"><input type="checkbox" data-tr-mod="${esc(m.file)}" ${m.on ? 'checked' : ''}><span></span></label></li>`).join('')}</ul>`
    : '<div class="muted small">Сторонних .asi нет.</div>';
  h += '</div>';
  $('#tr-out').innerHTML = h;
  const bad = (c.found ? 1 : 0) + ml.scripts.filter((s) => s.died).length;
  setStatus(st, bad ? 'Ниже — что нашлось и что с этим делать.' : 'Серьёзных проблем в журналах нет.', bad ? '' : 'ok');
  if ($('#tr-logview').hidden === false) drawMlLog();
  if (scroll) $('#tr-card').scrollIntoView({ block: 'start' });
}
function drawMlLog() {
  const l = (trLast && trLast.ml.tail) || [];
  $('#tr-logview').innerHTML = l.length ? l.map((x) => (/\((error|exception)\)/.test(x) ? `<span class="e">${esc(x)}</span>` : esc(x))).join('\n') : 'Журнал MoonLoader пуст или его нет.';
  $('#tr-logview').scrollTop = 1e9;
}
$('#tr-run').addEventListener('click', () => runTroubles());
$('#tr-log').addEventListener('click', async () => {
  const v = $('#tr-logview');
  v.hidden = !v.hidden;
  $('#tr-log').textContent = v.hidden ? 'Журнал MoonLoader' : 'Скрыть журнал';
  if (!v.hidden) { if (!trLast) await runTroubles(); drawMlLog(); }
});
$('#tr-out').addEventListener('click', async (e) => {
  const a = e.target.closest('[data-tr-act]')?.dataset.trAct, off = e.target.closest('[data-tr-off]')?.dataset.trOff;
  if (a === 'files') { document.querySelector('.tab[data-tab="files"]').click(); buildPane('upd'); runScan(false); }
  else if (a === 'safe') { document.querySelector('.tab[data-tab="home"]').click(); $('#play-safe').click(); }
  else if (a === 'mods') $('#tr-mods').scrollIntoView({ block: 'center' });
  else if (off) {
    if (!await ask(`Отключить скрипт ${off}? Файл получит окончание .off, включить обратно можно во вкладке «Сборки».`, 'Отключить')) return;
    try { await invoke('script_toggle', { dir: state.settings.game_dir, file: off, on: false }); toast('tr', 'ok', 'Скрипт отключён', off, null, 4000); runTroubles(); }
    catch (err) { toast('tr', 'err', 'Не получилось', String(err)); }
  }
});
$('#tr-out').addEventListener('change', async (e) => {
  const f = e.target.dataset.trMod;
  if (!f) return;
  try { await invoke('mod_toggle', { dir: null, file: f, on: e.target.checked }); toast('tr', 'ok', e.target.checked ? 'Мод включён' : 'Мод отключён', f, null, 3000); runTroubles(); }
  catch (err) { e.target.checked = !e.target.checked; toast('tr', 'err', 'Не получилось', String(err)); }
});

// ---------- сборка одним файлом ----------
let xferOn = false;
if (T) T.event.listen('xfer-progress', ({ payload: [stage, done, total] }) => {
  const st = $('#xfer-status');
  if (!st) return;
  const pct = total ? Math.round(done / total * 100) : 0;
  const what = { scan: 'Сверяю сборку с файлами Аризоны', pack: 'Упаковываю', copy: 'Копирую сборку-основу', unpack: 'Распаковываю моды', download: 'Скачиваю с GitHub' }[stage] || stage;
  const amount = stage === 'scan' ? `${done} из ${total} файлов` : `${fmtSize(done)} из ${fmtSize(total)}${speedOf('x' + stage, done, total)}`;
  setStatus(st, `${what}: ${amount}`);
  $('#xfer-bar') && ($('#xfer-bar').style.width = pct + '%');
});
const xferProg = '<div class="progress"><div class="progress-bar" id="xfer-bar"></div></div><div class="status" id="xfer-status"></div>';

async function exportDialog(id) {
  const b = state.settings.builds.find((x) => x.id === id);
  if (!b || needNet()) return;
  modal(`Поделиться сборкой «${b.name}»`, `<div class="xfer">
    <p class="muted small">Лаунчер соберёт в один файл .arzbuild только моды: скрипты, .asi, изменённые файлы игры. Саму игру друг поставит с официального CDN Аризоны. Файл можно отправить в Telegram или выложить в каталог сборок.</p>
    <label class="field"><span>Автор (покажется у друга)</span><input id="xf-author" class="input" maxlength="40" value="${esc(currentNick())}"></label>
    <label class="opt"><span class="switch"><input type="checkbox" id="xf-changed" checked><span></span></span><span class="opt-label">Изменённые файлы игры<div class="opt-key">моды, которые заменяют файлы Аризоны. Сначала обновите сборку, иначе сюда попадут и устаревшие файлы игры</div></span></label>
    <label class="opt"><span class="switch"><input type="checkbox" id="xf-config"><span></span></span><span class="opt-label">Настройки скриптов (moonloader/config)<div class="opt-key">там бывают пароли от автологина — включайте, только если уверены</div></span></label>
    <div class="row gap"><button class="btn btn-accent" id="xf-go">Сохранить файл…</button><button class="btn" id="xf-stop" hidden>Остановить</button></div>
    ${xferProg}</div>`);
  const plan = async () => {
    setStatus($('#xfer-status'), 'Считаю, что войдёт в файл…');
    try {
      const p = await invoke('build_export_plan', { id, withConfig: $('#xf-config').checked, withChanged: $('#xf-changed').checked });
      setStatus($('#xfer-status'), p.files ? `В файл войдёт: файлов ${p.files}, ${fmtSize(p.bytes)}${p.changed ? `, из них изменённых файлов игры ${p.changed}` : ''}, скриптов ${p.scripts}. Если в скриптах прописаны ваши пароли, сначала уберите их.` : 'В сборке нет модов: она совпадает с чистой игрой.', p.files ? '' : 'err');
      $('#xf-go').disabled = !p.files;
    } catch (e) { setStatus($('#xfer-status'), String(e), 'err'); }
  };
  $('#xf-changed').onchange = plan; $('#xf-config').onchange = plan;
  $('#xf-stop').onclick = () => invoke('build_copy_cancel');
  $('#xf-go').onclick = async () => {
    const path = await T.dialog.save({ title: 'Сохранить сборку', defaultPath: `${b.name}.arzbuild`, filters: [{ name: 'Сборка arz-wiki launcher', extensions: ['arzbuild'] }] });
    if (!path) return;
    $('#xf-go').disabled = true; $('#xf-stop').hidden = false; xferOn = true;
    try {
      const n = await invoke('build_export', { id, path, withConfig: $('#xf-config').checked, withChanged: $('#xf-changed').checked, author: $('#xf-author').value });
      setStatus($('#xfer-status'), `Готово: ${fmtSize(n)}. Файл: ${path}`, 'ok');
      $('#xfer-bar').style.width = '100%';
      toast('xfer', 'ok', 'Сборка сохранена в файл', 'Отправьте его другу: он нажмёт «Импорт из файла» во вкладке «Сборки».', null, 10000);
    } catch (e) { setStatus($('#xfer-status'), String(e), 'err'); $('#xf-go').disabled = false; }
    $('#xf-stop').hidden = true; xferOn = false;
  };
  plan();
}

async function importDialog(path, from = '', cat = null) {
  let i;
  try { i = await invoke('build_import_info', { path }); } catch (e) { toast('xfer', 'err', 'Файл сборки не открылся', String(e)); return; }
  const bl = state.settings.builds || [], act = activeBuild();
  if (!bl.length) { toast('xfer', 'err', 'Сначала нужна игра', 'Добавьте сборку с чистой игрой или установите игру с нуля — моды ставятся поверх неё.'); return; }
  const opts = bl.map((b) => `<option value="${esc(b.id)}" ${act && act.id === b.id ? 'selected' : ''}>${esc(b.name)}</option>`).join('');
  const m = i.meta;
  if (cat && i.plain) { m.name = cat.name; m.author = cat.owner || ''; m.note = cat.description || ''; }
  modal(`Сборка «${m.name}»`, `<div class="xfer">
    <p class="small">${m.author ? `Автор: <b>${esc(m.author)}</b> · ` : ''}${from ? `${esc(from)} · ` : ''}файлов: ${i.files}, ${fmtSize(i.bytes)}, скриптов: ${i.scripts}${m.created ? ` · ${esc(m.created)}` : ''}${m.new_textures ? ' · новые текстуры' : ''}</p>
    ${m.note ? `<p class="muted small">${esc(m.note)}</p>` : ''}
    ${i.plain ? `<p class="muted small">Это обычный архив с модами. Файлы клиента Аризоны, логи и кеш из него не ставлю${i.skipped ? ` (пропущу файлов: ${i.skipped})` : ''}.</p>` : ''}
    ${i.programs.length ? `<div class="warn-box"><b>В сборке есть программы (${i.programs.length}):</b> .asi, .dll и подобные. Они запускаются вместе с игрой и могут украсть аккаунт, если автор недобросовестный. Ставьте, только если доверяете автору.<div class="xfer-progs">${i.programs.map(esc).join('<br>')}</div></div>` : ''}
    <label class="opt"><input type="radio" name="xf-mode" value="new" checked> <span class="opt-label">Новая сборка — копия выбранной, моды кладутся в копию</span></label>
    <label class="opt"><input type="radio" name="xf-mode" value="into"> <span class="opt-label">Поверх выбранной сборки (её файлы заменятся)</span></label>
    <div class="row gap"><label class="field grow"><span>Основа</span><select id="xf-base" class="input">${opts}</select></label>
      <label class="field grow"><span>Название новой сборки</span><input id="xf-name" class="input" maxlength="40" value="${esc(m.name)}"></label></div>
    <div class="row gap"><button class="btn btn-accent" id="xf-imp">Установить</button><button class="btn" id="xf-stop" hidden>Остановить</button></div>
    ${xferProg}</div>`);
  $$('input[name="xf-mode"]').forEach((r) => (r.onchange = () => { $('#xf-name').disabled = $('input[name="xf-mode"]:checked').value === 'into'; }));
  $('#xf-stop').onclick = () => invoke('build_copy_cancel');
  $('#xf-imp').onclick = async () => {
    const into = $('input[name="xf-mode"]:checked').value === 'into';
    const base = $('#xf-base').value;
    if (into && !await ask(`Поставить моды поверх сборки «${bl.find((b) => b.id === base)?.name}»? Совпадающие файлы заменятся. Старые файлы лаунчер сохранит: установку можно будет откатить кнопкой «Вернуть как было».`, 'Поставить')) return;
    $('#xf-imp').disabled = true; $('#xf-stop').hidden = false; xferOn = true;
    try {
      const s = await invoke('build_import', { path, base, name: $('#xf-name').value, into: into ? base : null });
      state.settings.builds = s.builds; renderBuilds();
      setStatus($('#xfer-status'), into ? 'Моды поставлены. Если что-то сломалось, в списке сборок есть кнопка «Вернуть как было».' : 'Готово: новая сборка появилась в списке. Выберите её, чтобы играть.', 'ok');
      $('#xfer-bar').style.width = '100%';
      toast('xfer', 'ok', `Сборка «${m.name}» установлена`, into ? 'Моды поставлены поверх сборки.' : 'Она в списке «Мои сборки».', null, 8000);
    } catch (e) { setStatus($('#xfer-status'), String(e), 'err'); $('#xf-imp').disabled = false; }
    $('#xf-stop').hidden = true; xferOn = false;
  };
}
$('#build-import').addEventListener('click', async () => {
  const p = await T.dialog.open({ title: 'Файл сборки', filters: [{ name: 'Сборка (.arzbuild) или архив с модами (.zip)', extensions: ['arzbuild', 'zip'] }] });
  if (p) importDialog(p);
});
$('#build-list').addEventListener('click', (e) => { const id = e.target.closest('[data-b-exp]')?.dataset.bExp; if (id) exportDialog(id); });

// ---------- каталог сборок игроков (GitHub, метка arz-wiki-build) ----------
let catLoaded = false;
async function loadCatalog(force = false) {
  const g = $('#cat-grid');
  if (SAVER) { g.innerHTML = '<div class="muted">Каталог недоступен: включена экономия трафика.</div>'; return; }
  g.innerHTML = '<div class="muted">Загрузка…</div>';
  let l;
  try { l = await invoke('catalog_list', { force }); catLoaded = true; } catch (e) { g.innerHTML = `<div class="muted">Каталог не загрузился: ${esc(e)}</div>`; return; }
  catItems = l;
  g.innerHTML = l.length ? l.map((x) => {
    const d = x.updated ? new Date(x.updated) : null;
    const meta = [x.owner && `<span>${esc(x.owner)}</span>`, x.stars ? `<span>★ ${x.stars}</span>` : '', x.size ? `<span>${fmtSize(x.size)}</span>` : '', d && !isNaN(d) ? `<span>${esc(d.toLocaleDateString('ru'))}</span>` : ''].filter(Boolean).join('');
    return `<div class="news-card cat-card">
      <div class="news-cover${x.image ? '' : ' no-img'}">${x.image ? `<img src="${esc(x.image)}" alt="" loading="lazy">` : ''}${(x.tags || []).length ? `<div class="cat-tags">${x.tags.map((t) => `<span class="news-tag">${esc(t)}</span>`).join('')}</div>` : ''}</div>
      <div class="news-body"><div class="news-title">${esc(x.name)}</div>
        <div class="cat-meta">${x.avatar ? `<img src="${esc(x.avatar)}" alt="">` : ''}${meta}</div>
        ${x.description ? `<div class="cat-desc">${esc(x.description)}</div>` : ''}
        <div class="cat-btns"><button class="btn btn-accent" data-cat="${esc(x.id)}">Установить</button>${x.url ? `<button class="btn" data-url="${esc(x.url)}">Подробнее ↗</button>` : ''}</div></div></div>`;
  }).join('')
    : '<div class="muted">В каталоге пока пусто. Чтобы добавить сборку, пришлите ссылку на архив с модами — как это сделать, написано ниже.</div>';
}
let catItems = [];
// Картинка не загрузилась — показываем заглушку, а не пустую рамку
$('#cat-grid').addEventListener('error', (e) => { if (e.target.tagName === 'IMG' && e.target.closest('.news-cover')) { e.target.closest('.news-cover').classList.add('no-img'); e.target.remove(); } }, true);
$('#cat-refresh').addEventListener('click', () => loadCatalog(true));
$('#cat-grid').addEventListener('click', async (e) => {
  const btn = e.target.closest('[data-cat]');
  if (!btn || xferOn) return;
  const x = catItems.find((c) => c.id === btn.dataset.cat);
  if (!x) return;
  btn.disabled = true;
  modal(`Сборка «${x.name}»`, `<div class="xfer"><div class="warn-box"><b>Сборку выложил игрок, мы её не проверяли.</b> Сначала скачаю файл и покажу, что внутри, — ставить или нет, решите сами.</div>${xferProg}</div>`);
  try { const p = await invoke('catalog_fetch', { id: x.id }); importDialog(p, x.repo ? `github.com/${x.repo}` : 'каталог arz-wiki', x); }
  catch (err) { setStatus($('#xfer-status'), String(err), 'err'); }
  btn.disabled = false;
});

// ====================== 0.7.0: уведомления, события, откат, сравнение, очистка, настройки игры, статистика ======================
// Уведомление Windows. С url — щелчок открывает страницу arz-wiki.com, с tab — раздел лаунчера.
function winNote(title, body, url = '', tab = '') {
  const ok = url.startsWith('https://arz-wiki.com/');
  return invoke('notify_open', { title: String(title).slice(0, 120), body: String(body).slice(0, 240), url: ok ? url : '', tab: ok ? '' : tab }).catch((e) => console.warn('notify', e));
}
// Игрок не смотрит в лаунчер: окно свёрнуто, в трее или за другим окном
function away() { return document.hidden || !document.hasFocus(); }
const readJson = (k, d) => { try { return JSON.parse(localStorage.getItem(k)) ?? d; } catch { return d; } };

// ---------- новая версия скрипта ----------
function scriptNotify(res) {
  if (SAVER) return;
  const seen = readJson('arzScrNoted', {}), now = {}, fresh = [];
  res.forEach((r) => r.scripts.filter((s) => s.status === 'update' && s.url).forEach((s) => {
    now[s.url] = s.site;
    if (seen[s.url] !== s.site && !fresh.some((x) => x.url === s.url)) fresh.push(s);
  }));
  localStorage.setItem('arzScrNoted', JSON.stringify(now));
  if (!fresh.length || !ui.get('scriptNotify', true) || !away()) return; // когда окно на виду, хватает уведомления внутри лаунчера
  const nm = (s) => s.title || s.name || s.file;
  if (fresh.length === 1) winNote(`Новая версия скрипта: ${nm(fresh[0])} ${fresh[0].site}`, `У вас ${fresh[0].local || 'старая версия'}. Нажмите, чтобы открыть страницу скрипта на arz-wiki.com.`, fresh[0].url, 'scripts');
  else winNote(`Новые версии скриптов: ${fresh.length}`, fresh.slice(0, 4).map(nm).join(', ') + '. Нажмите, чтобы открыть список.', '', 'scripts');
}

// ---------- акции на выбранном и избранных серверах ----------
function promoNotify() {
  if (SAVER || !ui.get('promoNotify', true)) return;
  const watch = new Set(state.settings.favorites);
  if (state.selected) watch.add(state.selected.number);
  const cur = {};
  state.servers.filter((s) => watch.has(s.number)).forEach((s) => promosOf(s).forEach((p) => { (cur[p.t] = cur[p.t] || []).push([`${p.k}:${s.number}`, s.name]); }));
  let was = readJson('arzPromoDay', {});
  if (was.day !== dayKey()) was = { day: dayKey(), k: [] };
  const fresh = Object.entries(cur).map(([t, l]) => [t, l.filter(([k]) => !was.k.includes(k))]).filter((x) => x[1].length);
  if (!fresh.length) return;
  fresh.forEach(([, l]) => l.forEach(([k]) => was.k.push(k)));
  localStorage.setItem('arzPromoDay', JSON.stringify(was));
  const text = fresh.map(([t, l]) => `${t}: ${l.slice(0, 3).map((x) => x[1]).join(', ')}${l.length > 3 ? ` и ещё ${l.length - 3}` : ''}`).join(' · ');
  winNote('Акция на ваших серверах', `${text}. Нажмите, чтобы открыть список серверов.`, '', 'servers');
}

// ---------- события: акции, новые серверы и новости сайта одним списком ----------
const isEvent = (n) => /ивент|обновлен|акци/i.test(n.tag || '') && n.url;
function renderEvents() {
  const rows = [];
  if (!SAVER) {
    (state.promoList || []).forEach((p) => rows.push(`<li><span class="promo-tag ${p.cls}">${esc(p.t)}</span><span class="ev-t">${esc(p.where)}</span><button class="btn" data-promo>Серверы</button></li>`));
  }
  ((state.feed && state.feed.news) || []).filter(isEvent).slice(0, 3).forEach((n) => rows.push(`<li data-url="${esc(n.url)}"><span class="news-tag">${esc(n.tag)}</span><span class="ev-t">${esc(n.title)}</span><span class="muted small">${n.date ? new Date(n.date).toLocaleDateString('ru') : ''}</span><button class="btn">Читать ↗</button></li>`));
  $('#home-events').hidden = !rows.length;
  $('#ev-list').innerHTML = rows.slice(0, 6).join('');
}
function pickServer(n) {
  const s = state.servers.find((x) => x.number === n);
  if (!s) return false;
  state.selected = s; state.settings.last_server = n; saveSettings();
  renderServers(); renderSelected(); renderMini();
  return true;
}
$('#ev-list').addEventListener('click', (e) => { const b = e.target.closest('[data-ev-srv]'); if (b && pickServer(+b.dataset.evSrv)) toast('ev', 'ok', `Выбран сервер ${state.selected.name}`, '', null, 4000); });
// Новый ивент или обновление на сайте: один раз на новость
function eventNotify(news) {
  const ev = news.filter(isEvent), id = (n) => n.id || n.url;
  const raw = localStorage.getItem('arzEvSeen'), seen = raw ? readJson('arzEvSeen', []) : null;
  localStorage.setItem('arzEvSeen', JSON.stringify([...new Set([...(seen || []), ...ev.map(id)])].slice(-200)));
  if (!seen || !ui.get('promoNotify', true)) return; // первый запуск: только запоминаем, что уже было
  const n = ev.find((x) => !seen.includes(id(x)));
  if (!n) return;
  if (away()) winNote(`${n.tag}: ${n.title}`, 'Нажмите, чтобы прочитать на arz-wiki.com.', n.url, 'news');
  else toast('event', 'promo', `${n.tag}: ${n.title}`, 'Новость на arz-wiki.com', { label: 'Читать', run: () => openUrl(n.url) }, 12000);
}

// ---------- избранные серверы: меню у часов и «сервер поднялся» ----------
const srvZero = new Map();
let trayKey = null;
function srvWatch() {
  if (SAVER) return;
  const fav = new Set(state.settings.favorites), mine = state.servers.filter((s) => fav.has(s.number));
  const up = [];
  mine.forEach((s) => {
    if (s.online > 0) { if ((srvZero.get(s.number) || 0) >= 2) up.push(s); srvZero.delete(s.number); }
    else srvZero.set(s.number, (srvZero.get(s.number) || 0) + 1); // два опроса подряд без игроков — сервер лежит
  });
  if (up.length && ui.get('srvUpNotify', true)) {
    winNote(up.length === 1 ? `Сервер ${up[0].name} снова работает` : `Серверы снова работают: ${up.map((s) => s.name).join(', ')}`,
      up.length === 1 ? `Онлайн ${up[0].online}. Можно заходить.` : 'Можно заходить.', '', 'servers');
  }
  const items = mine.slice(0, 10).map((s) => [s.number, `${s.name}  ·  ${s.online > 0 ? s.online.toLocaleString('ru') + ' онлайн' : 'не отвечает'}`]);
  const key = JSON.stringify(items);
  if (key === trayKey) return;
  trayKey = key;
  invoke('tray_set', { items, tip: mine.length ? 'arz-wiki launcher\n' + mine.slice(0, 3).map((s) => `${s.name}: ${s.online}`).join('\n') : '' }).catch(() => {});
}
if (T) {
  T.event.listen('tray-server', ({ payload: n }) => { if (pickServer(n)) document.querySelector('.tab[data-tab="home"]').click(); });
  T.event.listen('notify-tab', ({ payload: t }) => {
    if (t === 'scripts') { document.querySelector('.tab[data-tab="files"]').click(); buildPane('scr'); }
    else { const b = t && document.querySelector(`.tab[data-tab="${t}"]`); if (b) b.click(); }
  });
}
$('#ui-scrnotify').addEventListener('change', (e) => ui.set('scriptNotify', e.target.checked));
$('#ui-srvup').addEventListener('change', (e) => ui.set('srvUpNotify', e.target.checked));

// ---------- точки отката ----------
async function loadSnaps() {
  for (const b of state.settings.builds || []) {
    let l = [];
    try { l = await invoke('build_snaps', { id: b.id }); } catch { /* папки нет на диске */ }
    const li = [...document.querySelectorAll('#build-list [data-b-row]')].find((x) => x.dataset.bRow === b.id);
    if (!li) continue;
    li.querySelector('.snap-row')?.remove();
    if (!l.length) continue;
    const s = l[0];
    li.insertAdjacentHTML('beforeend', `<div class="snap-row"><span><b>Точка отката:</b> ${esc(s.title)} · ${when(s.time)} · заменено файлов ${s.replaced}, добавлено ${s.added} · ${fmtSize(s.size)}${l.length > 1 ? ` · более старых точек: ${l.length - 1}` : ''}</span>
      <button class="btn" data-b-undo="${esc(b.id)}" data-snap="${esc(s.id)}" title="Убрать файлы, которые добавила эта установка, и вернуть заменённые">Вернуть как было</button></div>`);
  }
}
$('#build-list').addEventListener('click', async (e) => {
  const u = e.target.closest('[data-b-undo]');
  if (!u) return;
  if (!await ask('Вернуть сборку к виду до этой установки? Файлы, которые она добавила, удалятся, а заменённые вернутся на место.', 'Вернуть')) return;
  u.disabled = true;
  try {
    const [back, gone] = await invoke('build_restore', { id: u.dataset.bUndo, snap: u.dataset.snap });
    toast('undo', 'ok', 'Сборка возвращена как была', `Вернул файлов: ${back}, убрал добавленных: ${gone}.`, null, 8000);
    checkScripts(false);
  } catch (err) { toast('undo', 'err', 'Откат не получился', String(err)); }
  loadSnaps();
});

// ---------- сравнение двух сборок ----------
function compareDialog() {
  const bl = state.settings.builds || [], act = activeBuild();
  const a0 = (act || bl[0]).id, b0 = (bl.find((x) => x.id !== a0) || bl[0]).id;
  const opts = (sel) => bl.map((b) => `<option value="${esc(b.id)}" ${b.id === sel ? 'selected' : ''}>${esc(b.name)}</option>`).join('');
  modal('Сравнение сборок', `<div class="xfer">
    <div class="row gap"><label class="field grow"><span>Первая</span><select id="cmp-a" class="input">${opts(a0)}</select></label>
      <label class="field grow"><span>Вторая</span><select id="cmp-b" class="input">${opts(b0)}</select></label></div>
    <div id="cmp-out"></div><div class="status" id="cmp-status"></div></div>`);
  const cell = (has, size, ver) => (!has ? '<span class="scr-ver cmp-no">нет</span>' : `<span class="scr-ver">${ver ? 'версия ' + esc(ver) : fmtSize(size)}</span>`);
  const run = async () => {
    const a = $('#cmp-a').value, b = $('#cmp-b').value, st = $('#cmp-status');
    if (a === b) { $('#cmp-out').innerHTML = ''; setStatus(st, 'Выберите две разные сборки.'); return; }
    setStatus(st, 'Читаю папки сборок…');
    try {
      const d = await invoke('build_compare', { a, b });
      if (!$('#cmp-a') || $('#cmp-a').value !== a || $('#cmp-b').value !== b) return;
      const name = (id) => esc(bl.find((x) => x.id === id).name);
      $('#cmp-out').innerHTML = d.rows.length ? `<ul class="scr-list cmp-list"><li class="cmp-head"><span class="scr-name">Мод или скрипт</span><span class="scr-ver">${name(a)}</span><span class="scr-ver">${name(b)}</span></li>
        ${d.rows.map((r) => `<li class="cmp-${r.kind}"><span class="scr-name" title="${esc(r.rel)}">${esc(r.rel)}</span>${cell(r.kind !== 'b', r.size_a, r.ver_a)}${cell(r.kind !== 'a', r.size_b, r.ver_b)}</li>`).join('')}</ul>` : '';
      setStatus(st, `${d.rows.length ? `Отличий: ${d.rows.length}` : 'Отличий нет'}, одинаковых модов и скриптов: ${d.same}. Сравниваю .asi в папке игры, CLEO, Lua-скрипты moonloader, SAMPFUNCS и папки modloader.`, d.rows.length ? '' : 'ok');
    } catch (e) { setStatus(st, String(e), 'err'); }
  };
  $('#cmp-a').onchange = run; $('#cmp-b').onchange = run;
  run();
}
$('#build-cmp').addEventListener('click', compareDialog);

// ---------- очистка мусора ----------
function junkInit() {
  const bl = state.settings.builds || [], act = activeBuild(), sel = $('#junk-build'), was = sel.value;
  sel.innerHTML = bl.map((b) => `<option value="${esc(b.id)}">${esc(b.name)}</option>`).join('');
  sel.value = bl.some((b) => b.id === was) ? was : (act || bl[0] || {}).id || '';
  $('#junk-scan').disabled = !bl.length;
  if (!bl.length) setStatus($('#junk-status'), 'Сначала добавьте сборку.');
}
function junkTotal() {
  const on = $$('#junk-list [data-junk]:checked'), sum = on.reduce((a, c) => a + +c.dataset.size, 0);
  $('#junk-clean').disabled = !on.length;
  $('#junk-clean').textContent = on.length ? `Очистить выбранное — ${fmtSize(sum)}` : 'Очистить выбранное';
}
async function junkScan() {
  const id = $('#junk-build').value, st = $('#junk-status');
  if (!id) return;
  setStatus(st, 'Считаю…'); $('#junk-scan').disabled = true;
  try {
    const l = await invoke('junk_scan', { id });
    $('#junk-list').innerHTML = l.map((j) => `<label class="opt${j.size ? '' : ' is-empty'}"><span class="switch"><input type="checkbox" data-junk="${esc(j.key)}" data-size="${j.size}" ${j.on && j.size ? 'checked' : ''} ${j.size ? '' : 'disabled'}><span></span></span>
      <span class="opt-label">${esc(j.title)} — <b>${j.size ? fmtSize(j.size) : 'пусто'}</b>${j.files ? ` <span class="muted small">файлов: ${j.files}</span>` : ''}<div class="opt-key">${esc(j.hint)}</div></span></label>`).join('');
    const all = l.reduce((a, j) => a + j.size, 0);
    setStatus(st, all ? `Всего можно освободить ${fmtSize(all)}. Моды, скрипты, настройки и скриншоты лаунчер не трогает.` : 'Мусора не нашлось.', all ? '' : 'ok');
    junkTotal();
  } catch (e) { setStatus(st, String(e), 'err'); }
  $('#junk-scan').disabled = false;
}
$('#junk-scan').addEventListener('click', junkScan);
$('#junk-build').addEventListener('change', () => { $('#junk-list').innerHTML = ''; junkTotal(); junkScan(); });
$('#junk-list').addEventListener('change', junkTotal);
$('#junk-clean').addEventListener('click', async () => {
  const keys = $$('#junk-list [data-junk]:checked').map((c) => c.dataset.junk);
  if (keys.includes('backup') && !await ask('Удалить точки отката? После этого вернуть сборку «как было» не получится.', 'Удалить')) return;
  $('#junk-clean').disabled = true;
  try {
    const [n, b] = await invoke('junk_clean', { id: $('#junk-build').value, keys });
    toast('junk', 'ok', `Освобождено ${fmtSize(b)}`, `Удалено файлов: ${n}.`, null, 8000);
    await junkScan(); loadSnaps();
  } catch (e) { setStatus($('#junk-status'), String(e), 'err'); junkTotal(); }
});

// ---------- настройки игры без запуска ----------
let gcWas = null;
const GC_SEL = { fpslimit: '#gc-fps', pagesize: '#gc-page', fontsize: '#gc-font' }, GC_SW = { timestamp: '#gc-time', disableheadmove: '#gc-head', multicore: '#gc-multi' };
function gcShow(c) {
  gcWas = c;
  for (const [k, sel] of Object.entries(GC_SEL)) {
    const el = $(sel), v = c.values[k];
    el.querySelectorAll('[data-own]').forEach((o) => o.remove());
    if (v != null && ![...el.options].some((o) => o.value === String(v))) el.insertAdjacentHTML('beforeend', `<option value="${v}" data-own>${v}</option>`);
    el.value = v == null ? '' : String(v);
    el.disabled = !c.found;
  }
  for (const [k, sel] of Object.entries(GC_SW)) { $(sel).checked = !!c.values[k]; $(sel).disabled = !c.found; }
  const dr = $('#gc-draw');
  dr.disabled = c.draw == null; dr.value = c.draw ?? 0;
  $('#gc-draw-v').textContent = c.draw == null ? 'меняется в меню игры' : c.draw + '%';
  $('#gc-save').disabled = !c.found && c.draw == null;
  if (!c.found) setStatus($('#gc-status'), 'Файл настроек появится после первого запуска игры: запустите её один раз и закройте.');
}
async function loadGameCfg() {
  try { gcShow(await invoke('game_cfg_get')); if (gcWas.found) setStatus($('#gc-status'), ''); } catch (e) { setStatus($('#gc-status'), String(e), 'err'); }
}
$('#gc-draw').addEventListener('input', (e) => { $('#gc-draw-v').textContent = e.target.value + '%'; });
$('#gc-save').addEventListener('click', async () => {
  if (!gcWas) return;
  const values = {};
  for (const [k, sel] of Object.entries(GC_SEL)) { const v = $(sel).value; if (v !== '' && +v !== gcWas.values[k]) values[k] = +v; }
  for (const [k, sel] of Object.entries(GC_SW)) { const v = $(sel).checked ? 1 : 0; if (v !== (gcWas.values[k] || 0)) values[k] = v; }
  const d = +$('#gc-draw').value, draw = gcWas.draw != null && d !== gcWas.draw ? d : null;
  if (!Object.keys(values).length && draw == null) { setStatus($('#gc-status'), 'Ничего не изменилось.'); return; }
  try { gcShow(await invoke('game_cfg_set', { values, draw })); setStatus($('#gc-status'), 'Записано. Настройки подхватятся при следующем запуске игры.', 'ok'); }
  catch (e) { setStatus($('#gc-status'), String(e), 'err'); }
});

// ---------- статистика игры ----------
const fmtDur = (ms) => { const m = Math.round(ms / 60000), h = Math.floor(m / 60); return h ? `${h} ч ${m % 60} мин` : `${m} мин`; };
let statDays = 7;
async function drawStats() {
  let all = [];
  try { all = await invoke('get_sessions'); } catch { /* нет журнала */ }
  const day0 = (t) => { const d = new Date(t); d.setHours(0, 0, 0, 0); return d.getTime(); };
  const today = day0(Date.now()), from = statDays ? today - (statDays - 1) * 86400000 : 0;
  const byDay = {}, by = { nick: {}, server: {}, build: {} };
  let total = 0, runs = 0;
  all.forEach((s) => {
    const a = Math.max(s.start, from), b = Math.min(s.end, s.start + 86400000);
    if (b <= a) return;
    total += b - a; runs++;
    for (const k of ['nick', 'server', 'build']) { const n = s[k] || 'не указано'; by[k][n] = (by[k][n] || 0) + (b - a); }
    for (let t = a; t < b;) { const d = day0(t), nx = new Date(d); nx.setDate(nx.getDate() + 1); const e = Math.min(b, nx.getTime()); byDay[d] = (byDay[d] || 0) + (e - t); t = e; }
  });
  const out = $('#stat-out');
  if (!runs) { out.innerHTML = '<div class="muted">За это время запусков не было. Статистика копится с того дня, когда вы начали запускать игру через этот лаунчер.</div>'; return; }
  const n = statDays || 30, days = [];
  for (let i = n - 1; i >= 0; i--) { const d = new Date(today); d.setDate(d.getDate() - i); days.push(d.getTime()); }
  const max = Math.max(1, ...days.map((d) => byDay[d] || 0));
  const top = (o) => Object.entries(o).sort((x, y) => y[1] - x[1]).slice(0, 6).map(([k, v]) => `<li><span class="scr-name">${esc(k)}</span><span class="scr-ver">${fmtDur(v)}</span></li>`).join('');
  const played = Object.keys(byDay).length;
  out.innerHTML = `<div class="stat-top"><div><b>${fmtDur(total)}</b><span>всего в игре</span></div><div><b>${runs}</b><span>запусков</span></div><div><b>${fmtDur(total / Math.max(1, played))}</b><span>в среднем за игровой день</span></div></div>
    <div class="stat-bars">${days.map((d) => `<i class="${byDay[d] ? '' : 'zero'}" style="height:${Math.max(2, Math.round((byDay[d] || 0) / max * 100))}%" title="${new Date(d).toLocaleDateString('ru', { day: 'numeric', month: 'long' })}: ${byDay[d] ? fmtDur(byDay[d]) : 'не играли'}"></i>`).join('')}</div>
    <div class="stat-days">${days.map((d, i) => `<span>${n <= 7 || i % 5 === 0 || i === n - 1 ? new Date(d).getDate() : ''}</span>`).join('')}</div>
    ${statDays ? '' : '<div class="muted small">На графике последние 30 дней, числа выше — за всё время.</div>'}
    <div class="stat-cols"><div><h4>Аккаунты</h4><ul class="scr-list">${top(by.nick)}</ul></div><div><h4>Серверы</h4><ul class="scr-list">${top(by.server)}</ul></div><div><h4>Сборки</h4><ul class="scr-list">${top(by.build)}</ul></div></div>`;
}
$('#stat-period').addEventListener('click', (e) => {
  const c = e.target.closest('[data-sp]');
  if (!c) return;
  statDays = +c.dataset.sp;
  $$('#stat-period .chip').forEach((x) => x.classList.toggle('active', x === c));
  drawStats();
});
document.querySelector('.tab[data-tab="accounts"]').addEventListener('click', () => drawStats());
setInterval(() => checkScripts(false, true), 6 * 3600000);
setInterval(() => { if (!SAVER) loadFeed().catch(() => {}); }, 3600000);

// ---------- файл или архив, брошенный на сборку ----------
const DROP_EXT = ['zip', 'rar', '7z', 'lua', 'luac', 'cs', 'cleo', 'asi', 'sf'];
const JUA_URL = 'https://arz-wiki.com/importantjua-luac/';
const buildById = (id) => (state.settings.builds || []).find((b) => b.id === id);
const dropBase = (p) => p.split('/').pop();
const dropVer = (r) => (r.state === 'replace' && (r.old || r.new) ? `${r.old || 'без версии'} → ${r.new || 'без версии'}` : r.new);
let dropRun = 0, dropOn = false;

// sure — сборка уже ясна (бросили на карточку или она одна), переспрашивать её не нужно
async function dropFiles(paths, id, sure) {
  if (dropOn || !paths.length) return;
  if (paths.some((p) => /\.arzbuild$/i.test(p))) {
    if (paths.length === 1) importDialog(paths[0]);
    else toast('drop', 'info', 'Файлы сборок ставятся по одному', 'Бросьте один файл .arzbuild.');
    return;
  }
  const b = buildById(id) || activeBuild() || (state.settings.builds || [])[0];
  if (!b) { toast('drop', 'err', 'Сначала добавьте сборку', 'Скрипт ставится в папку с игрой: укажите её или скачайте игру с нуля.', { label: 'Добавить', run: buildAdd }); return; }
  const run = ++dropRun;
  await invoke('drop_clean').catch(() => {});
  toast('drop', 'info', 'Смотрю, что внутри…', '', null, 0);
  let plan;
  try { plan = await invoke('drop_plan', { id: b.id, paths, answers: {} }); } catch (e) { toast('drop', 'err', 'Файл не установлен', String(e)); return; }
  if (run !== dropRun) return;
  toastHide('drop');
  const bad = plan.packs.filter((p) => p.error);
  if (bad.length === plan.packs.length) { toast('drop', 'err', bad.length > 1 ? 'Файлы не установлены' : `«${bad[0].name}» не установлен`, bad.map((p) => (bad.length > 1 ? `${p.name}: ` : '') + p.error).join(' '), null, 15000); return; }
  if (sure && buildById(id) && !plan.ask && !bad.length) dropInstall(paths, [b.id], {});
  else dropDialog(paths, b.id, {}, plan);
}

function dropPackHtml(p) {
  if (p.error) return `<div class="warn-box"><b>${esc(p.name)}</b><br>${esc(p.error)}</div>`;
  const by = {};
  p.rows.filter((r) => !r.service).forEach((r) => { const d = r.dest.includes('/') ? r.dest.split('/')[0] : 'папка игры'; (by[d] = by[d] || []).push(r); });
  const mark = (r) => (r.state === 'same' ? 'уже стоит' : r.state === 'keep' ? 'настройки не трону' : r.down ? 'старее вашей' : r.game && r.state === 'replace' ? 'заменит файл игры' : r.state === 'replace' ? 'заменит старый' : 'новый');
  const main = (r) => r.name || r.new || r.state !== 'new' || r.dest.split('/').length < 3;
  const rows = Object.entries(by).map(([d, l]) => {
    const show = l.filter(main).slice(0, 8), rest = l.length - show.length;
    return show.map((r) => `<li class="${r.down ? 'upd' : ''}"><span class="scr-name" title="${esc(r.dest)}">${esc(d)} › ${esc(dropBase(r.dest))}</span><span class="scr-ver">${esc(dropVer(r))}</span><span class="scr-ver">${mark(r)}</span></li>`).join('')
      + (rest ? `<li><span class="scr-name">${esc(d)} › ${show.length ? 'ещё ' : ''}файлов: ${rest}</span></li>` : '');
  }).join('');
  const jua = p.rows.filter((r) => r.service && r.state !== 'same');
  return `<h3>${esc(p.name)}</h3>
    ${p.choices.map((c) => `<p class="small"><b>${esc(c.title)}</b><br><span class="muted">${esc(c.hint)}</span></p>
      ${c.options.map((o) => `<label class="opt"><input type="radio" name="${esc(c.id)}" value="${esc(o.id)}" ${c.pick === o.id ? 'checked' : ''}> <span class="opt-label">${esc(o.label)}${o.hint ? `<br><span class="opt-key">${esc(o.hint)}</span>` : ''}</span></label>`).join('')}`).join('')}
    ${rows ? `<ul class="scr-list">${rows}</ul>` : ''}
    ${jua.length ? `<p class="muted small">Вместе со скриптом встанет ${jua.map((r) => esc(dropBase(r.dest))).join(', ')}: его кладёт в архивы сайт. <a href="#" data-url="${JUA_URL}">Что он отправляет</a></p>` : ''}
    ${p.notes.length ? `<details class="scr-off"><summary>Не ставлю файлов: ${p.notes.length}</summary><ul class="scr-list">${p.notes.slice(0, 40).map((n) => `<li><span class="scr-name" title="${esc(n.file)}">${esc(dropBase(n.file))}</span><span class="scr-ver">${esc(n.why)}</span></li>`).join('')}</ul></details>` : ''}`;
}

function dropDialog(paths, id, answers, plan) {
  const l = state.settings.builds || [];
  const draw = () => {
    const top = $('#modal-body').scrollTop, was = !$('#modal').hidden;
    modal('Установка в сборку', `<div class="xfer" id="drop-dlg">
      <label class="field" ${l.length < 2 ? 'hidden' : ''}><span>В какую сборку ставить</span><select id="drop-to" class="input">${l.map((b) => `<option value="${esc(b.id)}" ${b.id === id ? 'selected' : ''}>${esc(b.name)}</option>`).join('')}</select></label>
      ${plan.packs.map(dropPackHtml).join('')}
      <div class="row gap modal-foot"><button class="btn btn-accent" id="drop-go">Установить</button>${l.length > 1 ? '<button class="btn" id="drop-all">Во все сборки</button>' : ''}<button class="btn" id="drop-no">Отмена</button></div></div>`);
    if (was) $('#modal-body').scrollTop = top;
    const ready = plan.packs.some((p) => p.rows.some((r) => !r.service)) && !plan.packs.some((p) => p.choices.some((c) => !c.pick));
    $$('#drop-go, #drop-all').forEach((x) => { x.disabled = !ready; });
    $('#drop-to').onchange = (e) => { id = e.target.value; answers = {}; again(); };
    $$('#drop-dlg input[type="radio"]').forEach((r) => { r.onchange = () => { answers = { ...answers, [r.name]: r.value }; again(); }; });
    $('#drop-no').onclick = () => { $('#modal').hidden = true; invoke('drop_clean').catch(() => {}); };
    const go = (ids) => {
      // отвечено всё, что видно в окне: совет лаунчера тоже считается выбором игрока
      const all = { ...answers };
      plan.packs.forEach((p) => p.choices.forEach((c) => { all[c.id] = c.pick; }));
      $('#modal').hidden = true;
      dropInstall(paths, ids, all);
    };
    $('#drop-go').onclick = () => go([id]);
    if ($('#drop-all')) $('#drop-all').onclick = () => go([id, ...l.map((b) => b.id).filter((x) => x !== id)]);
  };
  const again = async () => {
    const run = ++dropRun;
    $$('#drop-go, #drop-all').forEach((x) => { x.disabled = true; });
    try { const p = await invoke('drop_plan', { id, paths, answers }); if (run !== dropRun || $('#modal').hidden || !$('#drop-dlg')) return; plan = p; } catch (e) { toast('drop', 'err', 'Не получилось', String(e)); }
    draw();
  };
  draw();
}

// ids[0] — сборка, которую игрок видел в окне. В остальных сначала смотрим план: если там есть о чём спросить
// (стоит версия новее, заменится файл игры, свой вопрос по архиву), молча не ставим, а говорим об этом
async function dropInstall(paths, ids, answers) {
  if (dropOn) return;
  dropOn = true;
  const many = ids.length > 1, ok = [], same = [], ask = [], errs = [];
  for (const id of ids) {
    const b = buildById(id);
    toast('drop', 'info', `Ставлю в «${b.name}»…`, '', null, 0);
    try {
      if (id !== ids[0] && (await invoke('drop_plan', { id, paths, answers })).ask) { ask.push(b); continue; }
      const r = await invoke('drop_install', { id, paths, answers });
      const rows = r.packs.flatMap((p) => p.rows), own = rows.filter((x) => !x.service);
      const done = own.filter((x) => x.state === 'new' || x.state === 'replace');
      (done.length ? ok : same).push({ b, r, rows, own, done });
    } catch (e) { errs.push({ b, e: String(e) }); }
  }
  dropOn = false;
  const names = (l) => l.map((x) => `«${(x.b || x).name}»`).join(', ');
  const first = ok[0] || same[0];
  const left = (ask.length ? ` Не поставлено в ${names(ask)}: там нужно ваше решение.` : '') + errs.map((x) => ` «${x.b.name}»: ${x.e}`).join('');
  const act = ask.length ? { label: 'Решить', run: () => dropFiles(paths, ask[0].id, false) }
    : errs.length ? { label: 'Повторить', run: () => (many ? dropFiles(paths, errs[0].b.id, false) : dropInstall(paths, ids, answers)) }
      : { label: 'Открыть папку', run: () => invoke('build_open_dir', { id: first.b.id, sub: first.r.folder }).catch((e) => toast('ml', 'err', 'Папка не открылась', String(e))) };
  if (!first) {
    const one = new Set(errs.map((x) => x.e)).size === 1;
    toast('drop', 'err', 'Скрипт не установлен', one && !ask.length ? errs[0].e : left.trim(), act, 0);
  } else if (!ok.length) toast('drop', left ? 'err' : 'info', 'Уже установлено', `В ${names(same)} стоят такие же файлы, менять нечего.${left}`, act, left ? 0 : 10000);
  else {
    const { r, rows, own, done } = ok[0];
    const head = done.filter((x) => x.name || x.new || x.dest.split('/').length < 3);
    const show = (head.length ? head : done).slice(0, 3);
    const ver = (x) => (many ? x.new : dropVer(x));
    const lua = done.filter((x) => /^(moonloader|cleo)\/[^/]+\.(lua|luac|cs)$/i.test(x.dest)).length;
    const text = `В ${names(ok)}: ` + show.map((x) => `${dropBase(x.dest)}${ver(x) ? ` (${ver(x)})` : ''} → ${x.dest.includes('/') ? x.dest.split('/')[0] : 'папка игры'}`).join('; ')
      + (done.length > show.length ? ` и ещё файлов: ${done.length - show.length}` : '') + '.'
      + (same.length ? ` В ${names(same)} уже стоит такой же.` : '')
      + (own.some((x) => x.state === 'keep') ? ' Ваши настройки не тронуты.' : '')
      + (rows.some((x) => x.service && x.state !== 'same') ? ' В архиве был importantjua.luac от arz-wiki, он тоже установлен.' : '')
      + r.packs.filter((p) => p.error).map((p) => ` ${p.name}: ${p.error}`).join('') + left;
    toast('drop', 'ok', lua > 1 ? 'Скрипты успешно установлены' : lua ? 'Скрипт успешно установлен' : 'Мод успешно установлен', text, act, left ? 0 : 15000);
  }
  renderBuilds();
  checkScripts(false);
}

$('#build-list').addEventListener('click', async (e) => {
  const id = e.target.closest('[data-b-drop]')?.dataset.bDrop;
  if (!id) return;
  const p = await T.dialog.open({ multiple: true, title: `Что поставить в «${buildById(id).name}»`, filters: [{ name: 'Архив, скрипт или плагин', extensions: DROP_EXT }] });
  if (p) dropFiles([].concat(p), id, true);
});

// Перетаскивание из проводника: пути к файлам знает только окно Windows, поэтому событие приходит от Tauri
let dropBack = null, dropOver = '';
function dropAt(pos) {
  const k = window.devicePixelRatio || 1, x = pos.x / k, y = pos.y / k, c = $('.content');
  const box = c.getBoundingClientRect();
  if (y > box.bottom - 50) c.scrollTop += 14; else if (y < box.top + 50) c.scrollTop -= 14;
  return document.elementFromPoint(x, y)?.closest('#build-list [data-b-row]') || null;
}
function dropMark(li) {
  const id = li ? li.dataset.bRow : '-';
  if (id === dropOver) return;
  dropOver = id;
  $$('#build-list .drop-on').forEach((x) => x.classList.remove('drop-on'));
  if (li) li.classList.add('drop-on');
  const l = state.settings.builds || [], b = li ? buildById(id) : l.length === 1 ? l[0] : null;
  if (b) toast('drop', 'info', `Отпустите: поставлю в «${b.name}»`, '', null, 0);
  else if (l.length) toast('drop', 'info', 'Отпустите файл здесь', 'Спрошу, в какую сборку поставить. Или бросьте сразу на нужную.', null, 0);
  else toast('drop', 'info', 'Сборок пока нет', 'Сначала добавьте папку с игрой.', null, 0);
}
function dropEnd(back) {
  $$('#build-list .drop-on').forEach((x) => x.classList.remove('drop-on'));
  dropOver = '';
  if (back && dropBack) { document.querySelector(`.tab[data-tab="${dropBack.tab}"]`)?.click(); if (dropBack.pane) buildPane(dropBack.pane); }
  dropBack = null;
}
const dropBlocked = () => dropOn || xferOn || !state.settings || !$('#setup').hidden || !$('#ask').hidden;
if (T) {
  invoke('drop_clean').catch(() => {});
  T.event.listen('tauri://drag-enter', ({ payload }) => {
    if (dropBlocked() || !(payload.paths || []).length) return;
    $('#modal').hidden = true;
    if (!document.body.classList.contains('mode-mini')) {
      drawer(false);
      dropBack = { tab: document.querySelector('.tab.active')?.dataset.tab || 'home', pane: document.querySelector('#bp-tabs .chip.active')?.dataset.bp };
      if (dropBack.tab !== 'files') document.querySelector('.tab[data-tab="files"]').click();
      if (dropBack.tab !== 'files' || dropBack.pane !== 'mine') buildPane('mine');
    }
    dropMark(dropAt(payload.position));
  });
  T.event.listen('tauri://drag-over', ({ payload }) => { if (dropOver) dropMark(dropAt(payload.position)); });
  T.event.listen('tauri://drag-leave', () => { if (!dropOver) return; toastHide('drop'); dropEnd(true); });
  T.event.listen('tauri://drag-drop', ({ payload }) => {
    if (dropBlocked()) { toast('drop', 'info', 'Сейчас файл не принять', 'Дождитесь конца установки или закройте открытое окно лаунчера.'); return; }
    const li = dropAt(payload.position), l = state.settings.builds || [], id = li ? li.dataset.bRow : (l.length === 1 ? l[0] : activeBuild() || {}).id;
    toastHide('drop'); dropEnd(false);
    dropFiles(payload.paths || [], id, !!li || l.length === 1);
  });
}
