// The phone menu: open and close it, and close it when a link in it is chosen.
const btn = document.querySelector('.menu-btn');
const menu = document.getElementById('menu');

function setOpen(open) {
  menu.classList.toggle('is-open', open);
  btn.setAttribute('aria-expanded', String(open));
  btn.setAttribute('aria-label', open ? 'Close the menu' : 'Open the menu');
  document.body.style.overflow = open ? 'hidden' : '';
}

btn?.addEventListener('click', () => setOpen(!menu.classList.contains('is-open')));
menu?.addEventListener('click', (e) => { if (e.target.closest('a')) setOpen(false); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') setOpen(false); });
