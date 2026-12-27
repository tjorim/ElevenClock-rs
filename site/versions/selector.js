// Turns the plain version link into a menu, and keeps the query and fragment on the way
// to another version. Added to every page by scripts/build-versions.mjs.
for (const box of document.querySelectorAll('.versions')) {
  const menu = box.querySelector('details');
  const summary = menu.querySelector('summary');
  box.querySelector('.versions-plain').hidden = true;
  menu.hidden = false;
  box.addEventListener('keydown', event => {
    if (event.key !== 'Escape' || !menu.open) return;
    menu.open = false;
    summary.focus();
  });
  box.addEventListener('focusout', event => {
    if (event.relatedTarget && !box.contains(event.relatedTarget)) menu.open = false;
  });
  document.addEventListener('click', event => {
    if (!box.contains(event.target)) menu.open = false;
  });
}

// The address changes while a page is used (tabs, anchors), so the link is completed
// when it is about to be followed. The same page keeps everything; a home page keeps
// only a template link, which it can still open.
for (const link of document.querySelectorAll('a[data-carry]')) {
  const page = link.getAttribute('href');
  const carry = () => {
    const same = link.dataset.carry === 'same';
    const template = location.hash.startsWith('#template=');
    link.setAttribute('href', page + (same ? location.search + location.hash : template ? location.hash : ''));
  };
  for (const event of ['pointerdown', 'focus', 'click', 'contextmenu']) link.addEventListener(event, carry);
}
