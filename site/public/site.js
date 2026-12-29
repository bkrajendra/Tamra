(() => {
  'use strict';
  const RELEASE = 'https://api.github.com/repos/bkrajendra/Tamra/releases/latest';
  const FILES = 'https://github.com/bkrajendra/Tamra/releases/download/';
  const $ = (id) => document.getElementById(id);
  const all = (selector, act) => document.querySelectorAll(selector).forEach(act);
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  document.documentElement.classList.add('js');

  // Everything about a release comes from GitHub. The page itself names no version:
  // without an answer, its links lead to the newest release's page.
  const megabytes = (bytes) => `${(bytes / 1e6).toFixed(1)} MB`;

  function showRelease(release) {
    const version = /^v(\d+\.\d+\.\d+)$/.exec(release?.tag_name)?.[1];
    if (!version || !Array.isArray(release.assets)) return;
    const found = new Map(release.assets.map((asset) => [asset.name, asset]));
    all('[data-asset]', (link) => {
      const asset = found.get(`tamra-v${version}-${link.dataset.asset}`);
      if (!asset?.browser_download_url?.startsWith(FILES)) return;
      link.href = asset.browser_download_url;
      const size = link.querySelector('[data-size]');
      if (size) size.textContent = megabytes(asset.size);
    });
    $('release-name').textContent = `Version ${version} is out`;
    const date = new Date(release.published_at);
    const day = Number.isNaN(date.getTime()) ? ''
      : `, ${date.toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' })}`;
    $('release-line').textContent = `Version ${version}${day}. `;
    offerDownload();
  }

  // GitHub answers 60 requests an hour from one address, so an answer is kept for ten minutes,
  // and an older one is better than none.
  function kept() {
    try { return JSON.parse(localStorage.getItem('release')); } catch { return null; }
  }
  function keep(release) {
    const { tag_name, published_at, assets } = release;
    const files = assets.map(({ name, size, browser_download_url }) => ({ name, size, browser_download_url }));
    try {
      localStorage.setItem('release', JSON.stringify({ at: Date.now(), release: { tag_name, published_at, assets: files } }));
    } catch { /* private window */ }
  }
  async function loadRelease() {
    const last = kept();
    if (last) showRelease(last.release);
    const age = Date.now() - last?.at;
    if (age >= 0 && age < 600000) return;
    try {
      const answer = await fetch(RELEASE, { headers: { Accept: 'application/vnd.github+json' } });
      if (!answer.ok) return;
      const release = await answer.json();
      showRelease(release);
      keep(release);
    } catch { /* the links work without it */ }
  }

  function system() {
    const agent = navigator.userAgent;
    if (/Android|iPhone|iPad|CrOS/.test(agent) || (/Mac/.test(agent) && navigator.maxTouchPoints > 1)) return null;
    if (/Windows/.test(agent)) return 'windows';
    if (/Mac/.test(agent)) return 'macos';
    return /Linux/.test(agent) ? 'linux' : null;
  }
  const yours = system();

  function offerDownload() {
    if (!yours) return;
    const card = document.querySelector(`[data-os="${yours}"]`);
    const name = card.querySelector('h3').textContent;
    const link = card.querySelector('.btn[data-asset]');
    $('main-download').querySelector('span').textContent = link ? `Download for ${name}` : `Install on ${name}`;
    if (link) $('main-download').href = link.href;
  }
  if (yours) {
    const card = document.querySelector(`[data-os="${yours}"]`);
    card.classList.add('is-yours');
    const label = document.createElement('span');
    label.className = 'os__yours';
    label.textContent = 'Your system';
    card.append(label);
    offerDownload();
  }
  loadRelease();

  // Views of the board
  const tabs = [...document.querySelectorAll('[data-shot]')];
  const shot = $('shot-img');
  function show(tab) {
    tabs.forEach((other) => {
      other.setAttribute('aria-selected', String(other === tab));
      other.tabIndex = other === tab ? 0 : -1;
    });
    const name = tab.dataset.shot;
    shot.classList.add('is-loading');
    shot.srcset = `/img/${name}-1100.webp 1100w, /img/${name}.webp 2200w`;
    shot.src = `/img/${name}.webp`;
    shot.alt = tab.dataset.alt;
    $('shot').setAttribute('aria-labelledby', tab.id);
  }
  ['load', 'error'].forEach((event) => shot.addEventListener(event, () => shot.classList.remove('is-loading')));
  tabs.forEach((tab, i) => {
    tab.addEventListener('click', () => show(tab));
    tab.addEventListener('keydown', (event) => {
      const to = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[event.key];
      if (to === undefined) return;
      event.preventDefault();
      const next = tabs[(to + tabs.length) % tabs.length];
      show(next);
      next.focus();
    });
  });

  // Install command
  const copy = $('copy');
  let back;
  copy.addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText($('cmd').textContent);
      copy.textContent = 'Copied';
    } catch {
      getSelection().selectAllChildren($('cmd'));
      copy.textContent = 'Selected, now copy it';
    }
    clearTimeout(back);
    back = setTimeout(() => { copy.textContent = 'Copy install command'; }, 2500);
  });

  // Scrolling
  const stage = $('stage');
  let waiting = false;
  function scrolled() {
    waiting = false;
    $('nav').classList.toggle('is-scrolled', scrollY > 8);
    if (still) return;
    const far = Math.max(0, Math.min(1, (stage.getBoundingClientRect().top - innerHeight * 0.18) / (innerHeight * 0.62)));
    $('window').style.setProperty('--tilt', `${(8 * far).toFixed(2)}deg`);
    $('window').style.setProperty('--sc', (1 - 0.05 * far).toFixed(4));
  }
  const queue = () => { if (!waiting) { waiting = true; requestAnimationFrame(scrolled); } };
  addEventListener('scroll', queue, { passive: true });
  addEventListener('resize', queue);
  scrolled();

  if (still || !('IntersectionObserver' in window)) all('.reveal', (el) => el.classList.add('is-in'));
  else {
    const seen = new IntersectionObserver((entries) => entries.forEach((entry) => {
      if (entry.isIntersecting) { entry.target.classList.add('is-in'); seen.unobserve(entry.target); }
    }), { threshold: 0.1 });
    all('.reveal', (el) => seen.observe(el));
  }
})();
