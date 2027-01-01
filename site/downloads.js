// Marks the download for this computer and fills in the latest version number and file sizes.
// The links work without this: they point at releases/latest/download/livtvee-<platform>.<ext>,
// fixed-name copies every release carries, so GitHub always serves the newest files.
const REPO = 'habitual69/livTvee';
const cards = [...document.querySelectorAll('.dl-row[data-asset]')];

function mine() {
  const ua = navigator.userAgent;
  const plat = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || '';
  if (/Win/i.test(plat) || /Windows/i.test(ua)) return /ARM|aarch64/i.test(ua) ? 'windows-arm' : 'windows';
  if (/Mac/i.test(plat) || /Mac OS X/i.test(ua)) return /iPhone|iPad/i.test(ua) ? null : 'mac';
  if (/Linux/i.test(plat) && !/Android/i.test(ua)) return 'linux';
  return null;
}

const os = mine();
for (const card of cards) {
  if (card.dataset.os === os) {
    card.classList.add('is-mine');
    card.querySelector('.dl-badge')?.removeAttribute('hidden');
  }
}

const mb = (bytes) => `${(bytes / 1048576).toFixed(1)} MB`;

try {
  const res = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, { headers: { Accept: 'application/vnd.github+json' } });
  if (res.ok) {
    const rel = await res.json();
    const version = String(rel.tag_name || '').replace(/^v/, '');
    for (const el of document.querySelectorAll('[data-version]')) if (version) el.textContent = version;
    for (const card of cards) {
      const asset = (rel.assets || []).find((a) => a.name.endsWith(`-${card.dataset.asset}`));
      if (!asset) continue;
      card.href = asset.browser_download_url;
      const size = card.querySelector('[data-size]');
      if (size) size.textContent = mb(asset.size);
    }
    const link = document.querySelector('[data-release-link]');
    if (link && rel.html_url) link.href = rel.html_url;
  }
} catch { /* the latest-release links still work */ }
